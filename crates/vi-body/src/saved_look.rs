//! Keeps a saved outfit of Jason or Lucia as it was saved, also without a top or a bottom.
//!
//! `0x0277_2240` puts a stored outfit on a ped: when a save is loaded, after respawning and after
//! switching character. Before that it calls "add default clothes" (`0x0277_2770`) with the id of
//! the STORED outfit, so a look saved without a shirt gets one, and the saved outfit itself is
//! changed with it. Only that one call is redirected here; the game's other callers stay.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use crate::{detour, rva, state};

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
    if matches!(owner, LUCIA | JASON) && LOGS.fetch_add(1, Ordering::Relaxed) < 64 {
        let who = if owner == LUCIA { "Lucia" } else { "Jason" };
        tracing::info!(
            "vi_body [saved look]: {who} outfit {slot:08x}, {count} items: {}",
            if kept { "kept as saved" } else { "the game may add clothes" }
        );
    }
    kept as u32
}

pub(crate) fn install(base: usize) {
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
}
