//! Living next to Leonida Outfitters (formerly Wardrobe Studio), which lets the player wear the clothes of NPCs.
//!
//! That mod takes a character's torso or legs off while a costume with a body of its own is worn, so that no skin
//! shows through, and puts them back when the costume comes off. It names what is off in `WardrobeStudio_body.txt`
//! before it goes. Those parts are missing on purpose: the persistence code must not put them back meanwhile.
//! It also takes hats, bags and the like off outside the wardrobe, which the accessory guard would refuse.
//!
//! Only that file is read. Nothing is written, and none of the other mod's code or data is used. Without
//! `WardrobeStudio.asi` in the process everything here does nothing.

use std::path::PathBuf;
use std::sync::Mutex;

use body_core::CharacterSlot;
use windows_sys::Win32::Foundation::HMODULE;
use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleA};

use crate::body_details::{SLOT_BODYLOWERS, SLOT_BODYUPPERS};
use crate::wardrobe_naked::{Step, WornPiece};

const REREAD_MS: u64 = 200;
/// How far up the stack a caller is looked for. A native call through a loader is a few small frames.
const STACK_BYTES: usize = 0x4000;
const CALLERS: [&[u8]; 2] = [b"WardrobeStudio.asi\0", b"WorldOutfits.asi\0"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hidden {
    who: u32,
    slot: u32,
}

#[derive(Default)]
struct Cache {
    read_at: Option<u64>,
    rows: Vec<Hidden>,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache { read_at: None, rows: Vec::new() });

fn character_hash(slot: CharacterSlot) -> Option<u32> {
    match slot {
        CharacterSlot::Lucia => Some(0xD058_819F),
        CharacterSlot::Jason => Some(0x072B_3FF4),
        CharacterSlot::Mandy | CharacterSlot::Vicky => None,
    }
}

/// One line a part: character, part (0 torso, 1 legs, others smaller), item, then the item's key.
/// Damaged lines are skipped.
fn parse(text: &str, slot_of: impl Fn(u32) -> Option<u32>) -> Vec<Hidden> {
    text.lines()
        .take(64)
        .filter_map(|line| {
            let mut f = line.split_whitespace();
            let who = u32::from_str_radix(f.next()?, 16).ok()?;
            let part: u32 = f.next()?.parse().ok()?;
            let item = u32::from_str_radix(f.next()?, 16).ok()?;
            let key = u64::from_str_radix(f.next()?, 16).ok()?;
            u32::from_str_radix(f.next()?, 16).ok()?;
            if who == 0 || item == 0 || key as u32 != item || f.next().is_some() {
                return None;
            }
            let slot = match part {
                0 => SLOT_BODYUPPERS,
                1 => SLOT_BODYLOWERS,
                _ => slot_of(item)?,
            };
            Some(Hidden { who, slot })
        })
        .collect()
}

fn module(name: &[u8]) -> HMODULE {
    debug_assert_eq!(name.last(), Some(&0));
    unsafe { GetModuleHandleA(name.as_ptr()) }
}

fn list_path() -> Option<PathBuf> {
    let m = module(CALLERS[0]);
    if m.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(m, buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    Some(PathBuf::from(String::from_utf16_lossy(&buf[..n])).with_file_name("WardrobeStudio_body.txt"))
}

fn hidden_slots(slot: CharacterSlot) -> Vec<u32> {
    let Some(who) = character_hash(slot) else { return Vec::new() };
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let now = crate::now_ms();
    if cache.read_at.is_none_or(|t| now.saturating_sub(t) >= REREAD_MS) {
        cache.read_at = Some(now);
        cache.rows = list_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| parse(&t, crate::hair_makeup::item_def_slot_pub))
            .unwrap_or_default();
    }
    cache.rows.iter().filter(|h| h.who == who).map(|h| h.slot).collect()
}

/// Slots of `slot`'s body that are off on purpose just now. A slot that is worn again counts as visible.
fn missing_on_purpose(slot: CharacterSlot, worn: &[WornPiece]) -> Vec<u32> {
    let mut slots = hidden_slots(slot);
    slots.retain(|s| !worn.iter().any(|w| w.item != 0 && w.slot == *s));
    slots
}

/// Drops the pieces that would fill a slot which is off on purpose.
pub(crate) fn keep_hidden(slot: CharacterSlot, worn: &[WornPiece], pieces: &mut Vec<(u32, u32, u32)>) {
    let off = missing_on_purpose(slot, worn);
    pieces.retain(|&(_, _, s)| !off.contains(&s));
}

/// The same for composer steps. Removals always stay.
pub(crate) fn keep_hidden_steps(slot: CharacterSlot, worn: &[WornPiece], steps: &mut Vec<Step>) {
    let off = missing_on_purpose(slot, worn);
    if !off.is_empty() {
        steps.retain(|s| {
            !s.add || crate::hair_makeup::item_def_slot_pub(s.item).is_none_or(|x| !off.contains(&x))
        });
    }
}

fn image_range(m: HMODULE) -> Option<(usize, usize)> {
    let base = m as usize;
    let pe = unsafe { crate::rva::rd::<u32>(base + 0x3C) }? as usize;
    let size = unsafe { crate::rva::rd::<u32>(base + pe + 0x50) }? as usize;
    Some((base, base + size))
}

/// Whether the current call comes from Outfitters. A native runs inside the game's code, so the return address
/// is always the game's, and the game's frames may have no unwind data: look for a return address further up.
/// A stale match only means that one removal is let through.
#[inline(never)]
pub(crate) fn is_calling() -> bool {
    let ranges = CALLERS.map(|n| {
        let m = module(n);
        if m.is_null() { None } else { image_range(m) }
    });
    if ranges.iter().all(Option::is_none) {
        return false;
    }
    let (sp, top): (usize, usize);
    unsafe {
        std::arch::asm!("mov {}, rsp", out(reg) sp, options(nomem, nostack, preserves_flags));
        // The base of the stack in use, also on a fiber.
        std::arch::asm!("mov {}, qword ptr gs:[0x08]", out(reg) top, options(nostack, readonly, preserves_flags));
    }
    if sp == 0 || top <= sp {
        return false;
    }
    let end = top.min(sp + STACK_BYTES);
    (sp..end - 7).step_by(8).any(|at| {
        let v = unsafe { (at as *const usize).read_volatile() };
        ranges.iter().flatten().any(|&(lo, hi)| (lo..hi).contains(&v))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LUCIA: u32 = 0xD058_819F;

    #[test]
    fn reads_the_list_and_skips_damaged_lines() {
        let text = "D058819F 0 11111111 44E21C9011111111 FF0F0401\n\
                    D058819F 1 22222222 44E21C9022222222 FF0F0401\r\n\
                    072B3FF4 8 33333333 44E21C9033333333 FF0F0401\n\
                    D058819F 9 44444444 44E21C9044444444 FF0F0401\n\
                    D058819F 0 11111111 44E21C90999\n\
                    D058819F 0 11111111 44E21C9022222222 FF0F0401\n\
                    garbage\n";
        let rows = parse(text, |i| (i == 0x3333_3333).then_some(7));
        assert_eq!(rows, [
            Hidden { who: LUCIA, slot: SLOT_BODYUPPERS },
            Hidden { who: LUCIA, slot: SLOT_BODYLOWERS },
            Hidden { who: 0x072B_3FF4, slot: 7 },
        ]);
        assert!(parse("", |_| None).is_empty());
    }

    #[test]
    fn hidden_parts_stay_off_until_worn_again() {
        *CACHE.lock().unwrap() = Cache {
            read_at: Some(u64::MAX),
            rows: vec![Hidden { who: LUCIA, slot: SLOT_BODYUPPERS }],
        };
        let all = vec![(1, 0, SLOT_BODYUPPERS), (2, 0, SLOT_BODYLOWERS)];
        let mut lucia = all.clone();
        keep_hidden(CharacterSlot::Lucia, &[], &mut lucia);
        assert_eq!(lucia, [(2, 0, SLOT_BODYLOWERS)]);
        let mut jason = all.clone();
        keep_hidden(CharacterSlot::Jason, &[], &mut jason);
        assert_eq!(jason, all);
        let worn = [WornPiece { item: 9, variant: 0, slot: SLOT_BODYUPPERS }];
        let mut back = all.clone();
        keep_hidden(CharacterSlot::Lucia, &worn, &mut back);
        assert_eq!(back, all);
        *CACHE.lock().unwrap() = Cache::default();

        // Without the other mod in the process nothing is hidden and nobody is let through.
        let mut none = all.clone();
        keep_hidden(CharacterSlot::Lucia, &[], &mut none);
        assert_eq!(none, all);
        assert!(!is_calling());
    }
}
