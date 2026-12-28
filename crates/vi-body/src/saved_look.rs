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

use crate::live_preview::{SERVICE, locked, script_site, without_new_clothes};
use crate::{detour, rva, state, wardrobe_naked};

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
