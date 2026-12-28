//! Keeps a saved outfit of Jason or Lucia as it was saved, also without a top or a bottom.
//!
//! `0x0277_2240` puts a stored outfit on a ped: when a save is loaded, after respawning and after
//! switching character. Before that it calls "add default clothes" (`0x0277_2770`) with the id of
//! the STORED outfit, so a look saved without a shirt gets one, and the saved outfit itself is
//! changed with it. That call is redirected here, and the one that does the same to the request built
//! from it. The game's other callers stay.

use std::cell::Cell;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use body_core::CharacterSlot;

use crate::live_preview::{SERVICE, clothes_in_request, locked, script_site, without_new_clothes};
use crate::wardrobe_naked::WornPiece;
use crate::{detour, rva, state, wardrobe_naked, wardrobe_studio};

const FILL: usize = 0x0277_2770;
const FILL_CALL: usize = 0x0277_23f1;
/// Look of a stored outfit: `+4` is the number of its items. The game itself uses it for "is empty".
const LOOK_OF: usize = 0x0114_3140;
const LUCIA: u32 = 0xd058_819f;
const JASON: u32 = 0x072b_3ff4;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static LOGS: AtomicU32 = AtomicU32::new(0);

// At the call the game holds the owner in ebp and the outfit slot in r15d. Everyone but the two
// leads goes straight on, with the game's own return address (Outfitters reads it).
unsafe extern "C" {
    fn vi_saved_look_shim();
}
std::arch::global_asm!(
    ".p2align 4",
    ".globl vi_saved_look_shim",
    "vi_saved_look_shim:",
    "push rcx",
    "push rdx",
    "push r8",
    "push r9",
    "sub rsp, 0x28",
    "mov r8d, ecx",
    "mov ecx, ebp",
    "mov edx, r15d",
    "call {keep}",
    "add rsp, 0x28",
    "pop r9",
    "pop r8",
    "pop rdx",
    "pop rcx",
    "test eax, eax",
    "jnz 2f",
    "jmp qword ptr [rip + {original}]",
    "2:",
    "ret",
    keep = sym keep,
    original = sym ORIGINAL,
);

fn keeps(enabled: bool, owner: u32, items: impl FnOnce() -> u32) -> bool {
    // An empty look (a new game) still gets the game's clothes.
    enabled && matches!(owner, LUCIA | JASON) && items() != 0
}

extern "win64" fn keep(owner: u32, slot: u32, id: u32) -> u32 {
    let mut count = 0;
    let kept = keeps(state::is_enabled(), owner, || {
        let look_of: extern "win64" fn(u32) -> usize =
            unsafe { std::mem::transmute(rva::base() + LOOK_OF) };
        let look = look_of(id);
        if rva::is_valid_ptr(look) {
            count = unsafe { *((look + 4) as *const u32) };
        }
        count
    });
    if kept {
        KEPT.set(Some(Instant::now()));
    }
    if matches!(owner, LUCIA | JASON) && LOGS.fetch_add(1, Ordering::Relaxed) < 64 {
        let who = if owner == LUCIA { "Lucia" } else { "Jason" };
        tracing::info!(
            "vi_body [saved look]: {who} outfit {slot:08x}, {count} items: {}",
            if kept { "kept as saved" } else { "the game may add clothes" }
        );
    }
    kept as u32
}

/// Fills the look once more while the ped's request is built. Outfitters stops that too, but only
/// after it has seen what the player goes without, which is too late for the first look of a save.
const REQUEST_FILL: usize = 0x0277_4310;
const REQUEST_FILL_CALL: usize = 0x0277_3caf;
static REQUEST_ORIGINAL: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Set when `keep` left a saved look as it was; the same thread builds its request right after.
    static KEPT: Cell<Option<Instant>> = const { Cell::new(None) };
}

extern "win64" fn fill_request(id: u32, owner: u32) {
    let original: extern "win64" fn(u32, u32) =
        unsafe { std::mem::transmute(REQUEST_ORIGINAL.load(Ordering::Acquire)) };
    if KEPT.take().is_none_or(|t| t.elapsed() > Duration::from_millis(100)) {
        return original(id, owner);
    }
    let taken = without_new_clothes(rva::base(), id, || original(id, owner));
    tracing::info!("vi_body [saved look]: the game added {taken:08x?} to the saved outfit, taken out again");
}

/// Other places that copy what the player wears, change one small thing (headphones, a vest, an
/// item in the hand) and then ask for default clothes, and the one scripts use for that alone.
const FILL_CALLS: [usize; 5] = [0x01cf_4885, 0x0384_fc53, 0x0385_01db, 0x04ae_c9f6, 0x03eb_39c2];
static FILL_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static FILL_LOGS: AtomicU32 = AtomicU32::new(0);

// `fill` answers 0 to go on with the game's code, which then sees its own return address
// (Outfitters reads it), or 0x100 plus the game's answer when it has called that itself.
unsafe extern "C" {
    fn vi_fill_shim();
}
std::arch::global_asm!(
    ".p2align 4",
    ".globl vi_fill_shim",
    "vi_fill_shim:",
    "push rcx",
    "push rdx",
    "push r8",
    "push r9",
    "sub rsp, 0x38",
    "lea rax, [rsp + 0x58]",
    "mov [rsp + 0x20], rax",
    "call {fill}",
    "add rsp, 0x38",
    "pop r9",
    "pop r8",
    "pop rdx",
    "pop rcx",
    "test eax, eax",
    "jnz 2f",
    "jmp qword ptr [rip + {original}]",
    "2:",
    "movzx eax, al",
    "ret",
    fill = sym fill,
    original = sym FILL_ORIGINAL,
);

type Fill = extern "win64" fn(u32, usize, usize, usize, usize, usize) -> u8;

/// `entry` is the stack at the call: return address, 4 shadow slots, arguments 5 and 6.
extern "win64" fn fill(id: u32, ped: usize, a: usize, b: usize, entry: *const usize) -> u32 {
    if !state::is_enabled()
        || wardrobe_studio::in_wardrobe()
        || rva::local_player_ped() != Some(ped)
        || !matches!(rva::identify_ped(ped), Some(CharacterSlot::Lucia | CharacterSlot::Jason))
    {
        return 0;
    }
    let base = rva::base();
    let Some(asked) = clothes_in_request(base, id) else { return 0 };
    if !keeps_all_clothes(&wardrobe_naked::worn_pieces(ped), &asked) {
        return 0;
    }
    let (ret, e, f) = unsafe { (*entry, *entry.add(5), *entry.add(6)) };
    let original: Fill = unsafe { std::mem::transmute(FILL_ORIGINAL.load(Ordering::Acquire)) };
    let mut answer = 0;
    let taken = without_new_clothes(base, id, || answer = original(id, ped, a, b, e, f));
    if taken.as_ref().is_none_or(|t| !t.is_empty()) && FILL_LOGS.fetch_add(1, Ordering::Relaxed) < 64 {
        let from = ret.wrapping_sub(base);
        tracing::info!("vi_body [saved look]: {from:#x} added {taken:08x?} to what the player wears, taken out again");
    }
    0x100 | u32::from(answer)
}

/// Nothing the player wears is taken off by this request, so there is no gap to fill. When the game
/// takes something off (a disguise, a diving suit), its default clothes are right.
fn keeps_all_clothes(worn: &[WornPiece], asked: &[u32]) -> bool {
    !worn.is_empty()
        && worn
            .iter()
            .filter(|p| p.item != 0 && wardrobe_naked::FULL_NAKED_STRIP.contains(&p.slot))
            .all(|p| asked.contains(&p.item))
}

/// Lists the items of an outfit for the game's scripts; false when it holds none.
const LIST: usize = 0x03eb_2840;
/// Where the wardrobe service asks that about the outfit the player is about to wear.
const LIST_SITE: u32 = 0x2a_c8f5;
static LIST_ORIGINAL: AtomicUsize = AtomicUsize::new(0);

type List = extern "win64" fn(u32, usize, u32) -> u32;

/// The service takes an outfit without a single item for "no outfit" and leaves the clothes that are
/// on her, so the last piece could not be taken off. The game never gets there by itself: it always
/// has its underwear in the outfit. Here such an outfit counts as one with an item, a body part that
/// is on her anyway. Only this answer changes, the outfit stays empty.
extern "win64" fn list(id: u32, out: usize, flags: u32) -> u32 {
    let original: List = unsafe { std::mem::transmute(LIST_ORIGINAL.load(Ordering::Acquire)) };
    let result = original(id, out, flags);
    if result as u8 != 0
        || id as u16 == u16::MAX
        || !state::is_enabled()
        || script_site() != Some((SERVICE, LIST_SITE))
    {
        return result;
    }
    let part = rva::local_player_ped()
        .filter(|&p| matches!(rva::identify_ped(p), Some(CharacterSlot::Lucia | CharacterSlot::Jason)))
        .and_then(|p| {
            wardrobe_naked::worn_pieces(p).into_iter().find(|w| w.item != 0 && wardrobe_naked::is_body_slot(w.slot))
        });
    let Some(part) = part else { return result };
    let base = rva::base();
    let result = locked(base, || {
        let look_of: extern "win64" fn(u32) -> usize = unsafe { std::mem::transmute(base + LOOK_OF) };
        let look = look_of(id);
        if !rva::is_valid_ptr(look) {
            return result;
        }
        let pair = [part.item, part.variant];
        unsafe { with_one_item(look, &pair, || original(id, out, flags)) }
    });
    tracing::info!("vi_body [saved look]: the last piece comes off, answered={}", result as u8 != 0);
    result
}

/// Runs `f` while the empty look at `look` (`+4` count, `+8` items) shows `item`.
///
/// # Safety
/// `look` must be a look of the game, and its lock must be held.
unsafe fn with_one_item<T>(look: usize, item: &[u32; 2], f: impl FnOnce() -> T) -> T {
    let (count, items) = ((look + 4) as *mut u32, (look + 8) as *mut usize);
    unsafe {
        if count.read_volatile() != 0 {
            return f();
        }
        let old = items.read_volatile();
        items.write_volatile(item.as_ptr() as usize);
        count.write_volatile(1);
        let result = f();
        count.write_volatile(0);
        items.write_volatile(old);
        result
    }
}

pub(crate) fn install(base: usize) {
    // push r15, push r14, push r13
    let result = unsafe {
        detour::detour_or_chain(
            base + LIST,
            &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55],
            &[],
            list as *const () as usize,
            &LIST_ORIGINAL,
        )
    };
    match result {
        Ok(kind) => tracing::info!("vi_body [saved look]: the last piece of clothing can come off ({kind})"),
        Err(e) => tracing::warn!("vi_body [saved look]: the last piece stays on: {e}"),
    }
    let result = unsafe {
        detour::redirect_call(
            base + FILL_CALL,
            base + FILL,
            vi_saved_look_shim as *const () as usize,
            &ORIGINAL,
        )
    };
    match result {
        Ok(()) => tracing::info!("vi_body [saved look]: saved outfits stay without the game's default clothes"),
        Err(e) => tracing::warn!("vi_body [saved look]: unavailable: {e}"),
    }
    let result = unsafe {
        detour::redirect_call(
            base + REQUEST_FILL_CALL,
            base + REQUEST_FILL,
            fill_request as *const () as usize,
            &REQUEST_ORIGINAL,
        )
    };
    for at in FILL_CALLS {
        let result = unsafe {
            detour::redirect_call(base + at, base + FILL, vi_fill_shim as *const () as usize, &FILL_ORIGINAL)
        };
        if let Err(e) = result {
            tracing::warn!("vi_body [saved look]: default clothes from {at:#x} stay possible: {e}");
        }
    }
    if let Err(e) = result {
        tracing::warn!("vi_body [saved look]: default clothes may show for a moment after loading: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_leads_saved_look_with_items_is_kept() {
        assert!(keeps(true, LUCIA, || 1));
        assert!(keeps(true, JASON, || 36));
        assert!(!keeps(true, LUCIA, || 0));
        assert!(!keeps(false, LUCIA, || 36));
        assert!(!keeps(true, 0x1234_5678, || panic!("others are not looked up")));
    }

    #[test]
    fn everyone_else_reaches_the_games_code_with_all_arguments() {
        extern "win64" fn fill(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64) -> u64 {
            a + 10 * b + 100 * c + 1_000 * d + 10_000 * e + 100_000 * f
        }
        ORIGINAL.store(fill as *const () as usize, Ordering::Release);
        let shim: extern "win64" fn(u64, u64, u64, u64, u64, u64) -> u64 =
            unsafe { std::mem::transmute(vi_saved_look_shim as *const ()) };
        // Whatever ebp holds here, it is not one of the two leads.
        assert_eq!(shim(1, 2, 3, 4, 5, 6), 654_321);
        ORIGINAL.store(0, Ordering::Release);
    }

    #[test]
    fn a_fill_without_the_player_goes_on_with_all_arguments() {
        extern "win64" fn game(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64) -> u64 {
            a + 10 * b + 100 * c + 1_000 * d + 10_000 * e + 100_000 * f
        }
        FILL_ORIGINAL.store(game as *const () as usize, Ordering::Release);
        let shim: extern "win64" fn(u64, u64, u64, u64, u64, u64) -> u64 =
            unsafe { std::mem::transmute(vi_fill_shim as *const ()) };
        assert_eq!(shim(1, 2, 3, 4, 5, 6), 654_321);
        FILL_ORIGINAL.store(0, Ordering::Release);
    }

    #[test]
    fn default_clothes_are_only_refused_when_nothing_comes_off() {
        let piece = |item, slot| WornPiece { item, variant: 1, slot };
        let (hair, hoodie) = (piece(1, 0x864B_03AE), piece(2, 0x70D4_BE6A));
        assert!(keeps_all_clothes(&[hair], &[]), "bare, and stays so");
        assert!(keeps_all_clothes(&[hair, hoodie], &[2, 5]));
        assert!(!keeps_all_clothes(&[hair, hoodie], &[5]), "the hoodie comes off");
        assert!(!keeps_all_clothes(&[], &[]), "the ped can't be read");
    }

    #[test]
    fn an_empty_look_shows_one_item_only_meanwhile() {
        #[repr(C)]
        struct Look {
            room: u32,
            count: u32,
            items: usize,
        }
        let mut look = Look { room: 0, count: 0, items: 0x1234 };
        let at = &raw mut look as usize;
        let read = || unsafe { ((at + 4) as *const u32).read_volatile() };
        let first = || unsafe { *(((at + 8) as *const usize).read_volatile() as *const [u32; 2]) };
        assert_eq!(unsafe { with_one_item(at, &[7, 8], || (read(), first())) }, (1, [7, 8]));
        assert_eq!((look.room, look.count, look.items), (0, 0, 0x1234));
    }
}
