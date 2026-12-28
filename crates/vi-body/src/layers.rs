//! Clothes worn together that the game would not leave together.
//!
//! Every place on the body has a list of the places it clears: a one-piece clears tops and trousers. The game goes
//! through the clothes it is about to build, the last one first, and drops what a later one clears (`0x0279_1BB0` for
//! the look, `0x027A_7630` for what is built from it). Both ask `0x0277_8000` to add a place's list to the cleared
//! places, and those two calls are redirected here. For two pieces that the player has layered in the outfit menu, the
//! place of the one stays out of the list of the other. Everyone and everything else goes on as before.
//!
//! The pairs are found when a look is put together ([`learn`]) and are kept in `outfits.json`, so that they are known
//! before a save is loaded.

use std::sync::RwLock;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use body_core::outfits::{Layered, Look, Piece};

use crate::hair_makeup::item_def_slot_pub;
use crate::{detour, rva};

/// `(place, &set)`: adds the places that `place` clears to the set.
const CLEAR: usize = 0x0277_8000;
/// The calls, with the game's list of what is worn in rsi: `+0x2d8` into it in the first, at it in the second.
const LOOK_CALL: usize = 0x0279_1dbb;
const BUILD_CALL: usize = 0x027a_7795;
/// `(place)`: `+4` how many places it clears, `+8` which.
const CLEARED_BY: usize = 0x03e4_9510;
const CLEARED_BY_ENTRY: [u8; 8] = [0x56, 0x0F, 0xB7, 0x05, 0xE8, 0xD2, 0xD0, 0x06];
/// `(&out, 0, item, variant)`: the place an item counts as here, where that is not its slot.
const COUNTS_AS: usize = 0x03e4_9490;
const COUNTS_AS_ENTRY: [u8; 8] = [0x48, 0x83, 0xEC, 0x28, 0xC7, 0x44, 0x24, 0x20];
const MOST: usize = 512;

static LOOK_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static BUILD_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static PAIRS: RwLock<Vec<Layered>> = RwLock::new(Vec::new());
static LOGS: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" {
    fn vi_layers_look_shim();
    fn vi_layers_build_shim();
}
std::arch::global_asm!(
    ".p2align 4",
    ".globl vi_layers_look_shim",
    "vi_layers_look_shim:",
    "lea r8, [rsi + 0x2d8]",
    "jmp {clear}",
    ".globl vi_layers_build_shim",
    "vi_layers_build_shim:",
    "mov r8, rsi",
    "jmp {clear}",
    clear = sym clear,
);

/// The game's set of numbers: open addressing, 0 is free.
#[repr(C)]
struct Set {
    room: u32,
    count: u32,
    at: *mut u32,
}

impl Set {
    /// `false`: too full, or not a set as expected.
    ///
    /// # Safety
    /// `at` must have `room` numbers.
    unsafe fn insert(&mut self, x: u32) -> bool {
        if x == 0 {
            return true;
        }
        if !self.room.is_power_of_two() || self.count >= self.room / 2 {
            return false;
        }
        let mut i = x & (self.room - 1);
        loop {
            let at = unsafe { self.at.add(i as usize) };
            match unsafe { at.read() } {
                0 => {
                    unsafe { at.write(x) };
                    self.count += 1;
                    return true;
                }
                is if is == x => return true,
                _ => i = (i + 1) & (self.room - 1),
            }
        }
    }
}

/// The items in the game's list: blocks of 16 entries of 8 bytes, kind at `+0` (4: an item), taken out at `+2`, item at `+4`.
unsafe fn items_of(list: usize) -> Vec<u32> {
    let count = unsafe { *(list as *const u32) };
    if count > 1_024 {
        return Vec::new();
    }
    (0..count as usize)
        .filter_map(|i| unsafe {
            let entry = *((list + 8 + (i >> 4) * 8) as *const usize) + (i & 15) * 8;
            (*(entry as *const u8) == 4 && *((entry + 2) as *const u8) & 1 == 0).then(|| *((entry + 4) as *const u32))
        })
        .collect()
}

/// The places that stay although `place` clears them, for someone who wears `items`.
fn stay(pairs: &[Layered], place: u32, items: impl FnOnce() -> Vec<u32>) -> Vec<u32> {
    let mut some = pairs.iter().filter(|p| p.over_place == place).peekable();
    if some.peek().is_none() {
        return Vec::new();
    }
    let items = items();
    some.filter(|p| items.contains(&p.over) && items.contains(&p.under)).map(|p| p.under_place).collect()
}

/// On whatever thread builds the look.
extern "win64" fn clear(place: u32, set: *mut Set, list: usize) {
    let stay = PAIRS.read().map_or_else(|_| Vec::new(), |pairs| stay(&pairs, place, || unsafe { items_of(list) }));
    if !stay.is_empty() {
        let set = unsafe { &mut *set };
        let base = rva::base();
        if cleared_by(base, place).iter().filter(|p| !stay.contains(p)).all(|&p| unsafe { set.insert(p) }) {
            if LOGS.fetch_add(1, Ordering::Relaxed) < 24 {
                tracing::info!("vi_body [layers]: {place:08x} leaves {stay:08x?} on");
            }
            return;
        }
    }
    let original: extern "win64" fn(u32, *mut Set) = unsafe { std::mem::transmute(rva::base() + CLEAR) };
    original(place, set);
}

fn cleared_by(base: usize, place: u32) -> &'static [u32] {
    let find: extern "win64" fn(u32) -> usize = unsafe { std::mem::transmute(base + CLEARED_BY) };
    let list = find(place);
    if !rva::is_valid_ptr(list) {
        return &[];
    }
    let (count, at) = unsafe { (*((list + 4) as *const u32), *((list + 8) as *const usize)) };
    if count == 0 || count > 512 || !rva::is_valid_ptr(at) {
        return &[];
    }
    unsafe { std::slice::from_raw_parts(at as *const u32, count as usize) }
}

/// Whether the game's code is what this module expects; the menu does without otherwise.
fn is_known(base: usize) -> bool {
    base != 0
        && unsafe {
            rva::rd::<[u8; 8]>(base + CLEARED_BY) == Some(CLEARED_BY_ENTRY)
                && rva::rd::<[u8; 8]>(base + COUNTS_AS) == Some(COUNTS_AS_ENTRY)
        }
}

fn place_of(base: usize, p: Piece) -> Option<u32> {
    let counts_as: extern "win64" fn(*mut u32, u8, u32, u32) = unsafe { std::mem::transmute(base + COUNTS_AS) };
    let slot = item_def_slot_pub(p.item)?;
    let mut place = [0u32; 2];
    counts_as(place.as_mut_ptr(), 0, p.item, p.variant);
    Some(if place[0] == 0 { slot } else { place[0] }).filter(|&p| p != 0)
}

/// `Some` if the game takes `under` off for `over`. Script thread.
#[cfg(not(test))]
fn pair(over: Piece, under: Piece) -> Option<Layered> {
    let base = rva::base();
    if !is_known(base) {
        return None;
    }
    let (over_place, under_place) = (place_of(base, over)?, place_of(base, under)?);
    let clears = cleared_by(base, over_place).contains(&under_place);
    clears.then_some(Layered { over: over.item, under: under.item, over_place, under_place })
}

#[cfg(test)]
pub(crate) static CLASHES: std::sync::Mutex<Vec<(u32, u32)>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
fn pair(over: Piece, under: Piece) -> Option<Layered> {
    let _ = (is_known(0), place_of as fn(usize, Piece) -> Option<u32>);
    let known = CLASHES.lock().unwrap_or_else(|e| e.into_inner());
    let clears = known.contains(&(over.item, under.item));
    clears.then_some(Layered { over: over.item, under: under.item, over_place: over.item, under_place: under.item })
}

/// Whether putting on `new` takes `old` off, as the game has it.
pub(crate) fn takes_off(new: Piece, old: Piece) -> bool {
    new.item != old.item && pair(new, old).is_some()
}

/// The pairs in a look of which the game would drop one.
pub(crate) fn pairs_in(look: &Look) -> Vec<Layered> {
    let all = look.0.iter().flat_map(|&a| look.0.iter().map(move |&b| (a, b)));
    all.filter(|(a, b)| a.item != b.item).filter_map(|(a, b)| pair(a, b)).collect()
}

/// From now on these stay together.
pub(crate) fn keep(new: &[Layered]) {
    let mut pairs = PAIRS.write().unwrap_or_else(|e| e.into_inner());
    for p in new {
        if !pairs.contains(p) {
            if pairs.len() >= MOST {
                pairs.remove(0);
            }
            pairs.push(*p);
        }
    }
}

/// The player has put this look together, so all of it stays on.
pub(crate) fn learn(look: &Look) {
    let new = pairs_in(look);
    if !new.is_empty() {
        keep(&new);
    }
}

/// Whether the two have been layered.
pub(crate) fn are_layered(a: u32, b: u32) -> bool {
    PAIRS.read().is_ok_and(|all| all.iter().any(|p| (p.over, p.under) == (a, b) || (p.over, p.under) == (b, a)))
}

pub(crate) fn install(base: usize) {
    for (name, at, shim, original) in [
        ("look", LOOK_CALL, vi_layers_look_shim as *const () as usize, &LOOK_ORIGINAL),
        ("build", BUILD_CALL, vi_layers_build_shim as *const () as usize, &BUILD_ORIGINAL),
    ] {
        match unsafe { detour::redirect_call(base + at, base + CLEAR, shim, original) } {
            Ok(()) => tracing::info!("vi_body [layers]: layered clothes stay in the {name}"),
            Err(e) => tracing::warn!("vi_body [layers]: the {name} may drop layered clothes: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layered(over: u32, under: u32) -> Layered {
        Layered { over, under, over_place: over * 10, under_place: under * 10 }
    }

    #[test]
    fn only_a_layered_pair_that_is_worn_stays() {
        let pairs = [layered(1, 2), layered(1, 3), layered(2, 1)];
        assert_eq!(stay(&pairs, 10, || vec![2, 1, 9]), [20]);
        assert_eq!(stay(&pairs, 20, || vec![1, 2, 3]), [10]);
        assert_eq!(stay(&pairs, 10, || vec![2, 3]), [0u32; 0], "the one over it is not worn");
        assert_eq!(stay(&pairs, 40, || panic!("nobody has to look")), [0u32; 0]);
    }

    #[test]
    fn the_games_list_and_set_are_read_and_written() {
        let entry = |kind: u8, out: u8, item: u32| u64::from(kind) | u64::from(out) << 16 | u64::from(item) << 32;
        let mut first = [entry(4, 0, 7); 16];
        first[1] = entry(2, 0, 8);
        first[2] = entry(4, 1, 9);
        let second = [entry(4, 0, 77); 16];
        let list = [17u64, first.as_ptr() as u64, second.as_ptr() as u64];
        let items = unsafe { items_of(list.as_ptr() as usize) };
        assert_eq!((items.len(), items[0], *items.last().unwrap()), (15, 7, 77));
        assert!(!items.contains(&8) && !items.contains(&9));

        let mut at = [0u32; 16];
        let mut set = Set { room: 16, count: 0, at: at.as_mut_ptr() };
        for x in [3, 19, 35, 19, 0, 15, 31] {
            assert!(unsafe { set.insert(x) });
        }
        assert_eq!((set.count, set.at), (5, at.as_mut_ptr()));
        assert_eq!((at[3], at[4], at[5], at[15], at[0]), (3, 19, 35, 15, 31), "as the game looks for them");
        for x in [100, 101, 102] {
            assert!(unsafe { set.insert(x) });
        }
        assert!(!unsafe { set.insert(103) }, "the game does the rest when it gets full");
    }

    #[test]
    fn the_shims_hand_over_the_list() {
        // What the game has at the calls: the place in ecx, the set in rdx, its own data in rsi. With no pair for the
        // place everything goes to the game's own code, so only the arguments are looked at here.
        let code = |f: unsafe extern "C" fn()| unsafe { std::slice::from_raw_parts(f as *const u8, 7) };
        assert_eq!(code(vi_layers_look_shim), [0x4C, 0x8D, 0x86, 0xD8, 0x02, 0, 0]);
        assert_eq!(code(vi_layers_build_shim)[..3], [0x49, 0x89, 0xF0]);
    }

    #[test]
    fn a_look_is_learned() {
        CLASHES.lock().unwrap().extend([(0xE1, 0xE2), (0xE2, 0xE3)]);
        let look = |items: &[u32]| Look(items.iter().map(|&item| Piece { item, variant: 0 }).collect());
        assert!(takes_off(look(&[0xE1]).0[0], look(&[0xE2]).0[0]) && !takes_off(look(&[0xE2]).0[0], look(&[0xE1]).0[0]));
        learn(&look(&[0xE2, 0xE1]));
        assert!(are_layered(0xE2, 0xE1) && !are_layered(0xE2, 0xE3));
    }
}
