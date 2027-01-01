//! Whether a top goes straight from one breast to the other, or follows the skin in between.
//!
//! ogc-cloth shapes the cloth. It decides by one rule for every garment, and the player can choose otherwise for each top
//! in the outfit menu (`breast_support.json`, `"bridge"`). The two sides ask each other by the address of a drawable, the
//! only thing that both know a garment by: ogc-cloth calls [`vi_body_bridge`] for the choice, the menu calls
//! `ogc_cloth_bridge` for what the rule says ([`rule_of`]).
//!
//! Which item a drawable belongs to is in the game's list of what a ped shows: one record for each piece, with the item
//! and the places of its three drawables in the game's store (offsets: Modmee Character Editor, GPL-3).

use std::collections::BTreeMap;
use std::sync::Mutex;

use crate::breast_support;
use crate::cloth_marks::pointer;
use crate::face_mesh::read_words;
use crate::rva;
use crate::wardrobe_naked::WornPiece;
use crate::wardrobe_studio::read_safe;

/// One record of the list: the item, and where its middle, near and far drawables are in the store.
const RECORD: usize = 0x110;
const RECORD_ITEM: usize = 0x10;
const RECORD_PLACES: usize = 0x28;
const MOST_RECORDS: u32 = 128;
const RVA_STORE: usize = 0xA92_E700;
/// The place of a drawable that is not there.
const NOWHERE: u32 = 0x3F_FFFF;
const LOOK_MS: u64 = 200;

#[derive(Default)]
struct State {
    looked: u64,
    /// By drawable. Of the player and of the wardrobe's figure.
    items: BTreeMap<usize, u32>,
    /// What the rule said last, by item. A garment that is being loaded again has no answer for a moment.
    rule: BTreeMap<u32, bool>,
    /// Tops that were not in the list, to tell each once.
    missing: Vec<u32>,
}

static STATE: Mutex<State> = Mutex::new(State { looked: 0, items: BTreeMap::new(), rule: BTreeMap::new(), missing: Vec::new() });

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The drawable at this place of the game's store, if it is loaded.
fn drawable(store: usize, place: u32) -> Option<usize> {
    let n = (place & NOWHERE) as usize;
    let stride = read_safe::<u32>(store + 64).filter(|s| (8..=4096).contains(s))? as usize;
    let used = read_safe::<u8>(pointer(store + 96)? + n / 8)? & (1 << (n % 8)) != 0;
    if n == NOWHERE as usize || !used {
        return None;
    }
    pointer(pointer(pointer(pointer(store + 56)? + n * stride)? + 48)?)
}

/// Every drawable that the ped shows, and its item.
fn shown(store: usize, ped: usize) -> Option<Vec<(usize, u32)>> {
    let look = pointer(pointer(ped + rva::ENT_DRAW_HANDLER_OFF)? + rva::DRAW_HANDLER_VAR_COMP_OFF)?;
    let count = read_safe::<u32>(look + 0x1C).filter(|n| (1..=MOST_RECORDS).contains(n))? as usize;
    let words = read_words(pointer(look + 0x20)?, count * RECORD / 8)?;
    let mut out = Vec::new();
    for record in words.chunks_exact(RECORD / 8) {
        let half = |at: usize| (record[at / 8] >> (at % 8 * 8)) as u32;
        let places = [0, 4, 8].map(|k| half(RECORD_PLACES + k));
        out.extend(places.iter().filter_map(|&p| Some((drawable(store, p)?, half(RECORD_ITEM)))));
    }
    Some(out)
}

/// `people`: the player and the wardrobe's figure, with what they wear.
pub(crate) fn tick<'a>(now: u64, people: impl Iterator<Item = (usize, &'a [WornPiece])>) {
    if with_state(|s| now.saturating_sub(s.looked) < LOOK_MS) || rva::base() == 0 {
        return;
    }
    look(rva::base() + RVA_STORE, now, people);
}

fn look<'a>(store: usize, now: u64, people: impl Iterator<Item = (usize, &'a [WornPiece])>) {
    let mut items = BTreeMap::new();
    let mut missing = Vec::new();
    for (ped, worn) in people {
        // Between two outfits there is no list for a moment.
        let Some(shown) = shown(store, ped) else { continue };
        let tops = worn.iter().filter(|p| breast_support::is_over_chest(p.slot, p.item));
        missing.extend(tops.map(|p| p.item).filter(|i| !shown.iter().any(|s| s.1 == *i)));
        items.extend(shown);
    }
    with_state(|s| {
        s.looked = now;
        s.items = items;
        for item in missing {
            if !s.missing.contains(&item) {
                s.missing.push(item);
                tracing::info!("vi_body [bridge]: top {item:08x} is worn, but none of its meshes is in the list of what is shown (yet)");
            }
        }
    });
}

type Ask = unsafe extern "system" fn(u64) -> i32;

/// ogc-cloth may be loaded later than this, or not at all.
#[cfg(not(test))]
fn cloth_mod() -> Option<Ask> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};

    static ASK: std::sync::OnceLock<Ask> = std::sync::OnceLock::new();
    if let Some(ask) = ASK.get() {
        return Some(*ask);
    }
    let ask = unsafe {
        let host = GetModuleHandleA(c"ogc-cloth.asi".as_ptr().cast());
        if host.is_null() {
            return None;
        }
        std::mem::transmute::<unsafe extern "system" fn() -> isize, Ask>(GetProcAddress(host, c"ogc_cloth_bridge".as_ptr().cast())?)
    };
    Some(*ASK.get_or_init(|| ask))
}

#[cfg(test)]
use tests::cloth_mod;

/// What the rule says for the item, whatever the player chose. `None` for a garment that cannot have it, or while
/// nobody knows.
pub(crate) fn rule_of(item: u32) -> Option<bool> {
    let ask = cloth_mod()?;
    let drawables: Vec<usize> = with_state(|s| s.items.iter().filter(|(_, i)| **i == item).map(|(d, _)| *d).collect());
    // Not under the lock: the other side may be asking for the choice.
    let says = drawables.into_iter().map(|d| unsafe { ask(d as u64) }).find(|a| *a >= 0).map(|a| a != 0);
    with_state(|s| match says {
        Some(is) => {
            s.rule.insert(item, is);
            Some(is)
        }
        None => s.rule.get(&item).copied(),
    })
}

/// For ogc-cloth, from any thread: what the player chose for the garment with this drawable. 1 straight, 0 along the
/// skin, -1 nothing, so that the rule decides.
#[unsafe(no_mangle)]
pub extern "system" fn vi_body_bridge(drawable: u64) -> i32 {
    let item = with_state(|s| s.items.get(&(drawable as usize)).copied());
    item.and_then(breast_support::bridge_of).map_or(-1, i32::from)
}

/// The item that this drawable is of, if she shows it.
pub(crate) fn item_of(drawable: usize) -> Option<u32> {
    with_state(|s| s.items.get(&drawable).copied())
}

/// Whether the list has been read at all.
pub(crate) fn knows() -> bool {
    with_state(|s| !s.items.is_empty())
}

/// For ogc-cloth, from any thread: the size set for the garment with this drawable, 1 as made.
#[unsafe(no_mangle)]
pub extern "C" fn vi_body_top_size(drawable: u64) -> f32 {
    let item = with_state(|s| s.items.get(&(drawable as usize)).copied());
    item.map_or(1.0, breast_support::size_of)
}

/// For ogc-cloth, from any thread: what is set for the garment with this drawable on how it gets smaller
/// ([`crate::top_press::fit::Tune::pack`]).
#[unsafe(no_mangle)]
pub extern "C" fn vi_body_top_fit2(drawable: u64) -> u64 {
    tune_of_drawable(drawable as usize).pack()
}

pub(crate) fn tune_of_drawable(drawable: usize) -> crate::top_press::fit::Tune {
    item_of(drawable).map_or_else(Default::default, breast_support::tune_of)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// What the cloth mod's rule says here, by drawable.
    static RULE: Mutex<BTreeMap<u64, i32>> = Mutex::new(BTreeMap::new());
    static ONE: Mutex<()> = Mutex::new(());

    pub(crate) fn only_one() -> std::sync::MutexGuard<'static, ()> {
        ONE.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Which item each drawable is of.
    pub(crate) fn say(items: &[(usize, u32)]) {
        with_state(|s| s.items = items.iter().copied().collect());
    }

    unsafe extern "system" fn ask(drawable: u64) -> i32 {
        // As the cloth mod may do: it asks for the choice while it is asked itself.
        vi_body_bridge(drawable);
        RULE.lock().unwrap().get(&drawable).copied().unwrap_or(-1)
    }

    pub(super) fn cloth_mod() -> Option<Ask> {
        Some(ask)
    }

    /// The item is shown with a drawable that the rule says this of.
    pub(crate) fn rule(item: u32, says: Option<bool>) {
        let drawable = 0x10_0000 + u64::from(item) * 16;
        RULE.lock().unwrap().insert(drawable, says.map_or(-1, i32::from));
        with_state(|s| {
            s.rule.clear();
            s.items = BTreeMap::from([(drawable as usize, item)]);
        });
    }

    fn block(len: usize) -> &'static mut [u64] {
        Box::leak(vec![0u64; len.div_ceil(8)].into_boxed_slice())
    }

    fn at(b: &[u64]) -> u64 {
        b.as_ptr() as u64
    }

    fn put32(b: &mut [u64], at: usize, v: u32) {
        let shift = at % 8 * 8;
        b[at / 8] = b[at / 8] & !(0xFFFF_FFFFu64 << shift) | u64::from(v) << shift;
    }

    /// A store with drawables at the places 3, 9 and 20, of which 20 is not in use.
    fn store() -> (usize, [usize; 3]) {
        const STRIDE: usize = 24;
        let (store, used, storage) = (block(104), block(8), block(32 * STRIDE));
        used[0] = 1 << 3 | 1 << 9;
        let drawables = [3, 9, 20].map(|n| {
            let (dict, list, drawable) = (block(56), block(8), block(16));
            (list[0], dict[6]) = (at(drawable), at(list));
            storage[n * STRIDE / 8] = at(dict);
            at(drawable) as usize
        });
        (store[7], store[12]) = (at(storage), at(used));
        put32(store, 64, STRIDE as u32);
        (at(store) as usize, drawables)
    }

    /// Shows these: an item and the places of its drawables, with the bits of the store above them as in the game.
    fn ped(records: &[(u32, [u32; 3])]) -> usize {
        let (ped, handler) = (block(rva::ENT_DRAW_HANDLER_OFF + 8), block(rva::DRAW_HANDLER_VAR_COMP_OFF + 8));
        let (look, list) = (block(0x40), block(records.len() * RECORD));
        for (n, (item, places)) in records.iter().enumerate() {
            put32(list, n * RECORD + RECORD_ITEM, *item);
            for (k, p) in places.iter().enumerate() {
                put32(list, n * RECORD + RECORD_PLACES + k * 4, if *p == NOWHERE { NOWHERE } else { p | 5 << 22 });
            }
        }
        put32(look, 0x1C, records.len() as u32);
        look[4] = at(list);
        handler[rva::DRAW_HANDLER_VAR_COMP_OFF / 8] = at(look);
        ped[rva::ENT_DRAW_HANDLER_OFF / 8] = at(handler);
        at(ped) as usize
    }

    #[test]
    fn a_drawable_is_found_by_the_list_of_what_is_shown() {
        let _g = only_one();
        let (tee, shoes, skirt) = (0xB200_0001, 0xB200_0002, 0xB200_0003);
        breast_support::tests::forget(&[tee]);
        let (store, [near, middle, gone]) = store();
        let her = ped(&[(shoes, [NOWHERE; 3]), (tee, [9, 3, NOWHERE]), (skirt, [20, 31, NOWHERE])]);
        let top = WornPiece { item: tee, variant: 0, slot: 0xB717_4333 };
        let look = |peds: &[usize]| look(store, 0, peds.iter().map(|p| (*p, std::slice::from_ref(&top))));
        look(&[her]);
        with_state(|s| assert_eq!(s.items, BTreeMap::from([(near, tee), (middle, tee)])));
        assert_eq!([near, middle, gone, 0].map(|d| vi_body_bridge(d as u64)), [-1; 4], "nothing chosen");
        breast_support::set_bridge(&top, Some(false));
        assert_eq!([near, middle, gone].map(|d| vi_body_bridge(d as u64)), [0, 0, -1]);
        breast_support::set_bridge(&top, Some(true));
        assert_eq!(vi_body_bridge(near as u64), 1);
        assert_eq!(vi_body_top_size(middle as u64), 1.0, "as made");
        breast_support::set_top_size(&top, Some(0.7));
        assert_eq!([near, middle, gone].map(|d| vi_body_top_size(d as u64)), [0.7, 0.7, 1.0]);

        // The rule's answer comes from whichever drawable has one, and is kept while there is none.
        assert_eq!(rule_of(tee), None);
        RULE.lock().unwrap().insert(middle as u64, 0);
        assert_eq!(rule_of(tee), Some(false));
        look(&[0x20_0000, block(0x400).as_ptr() as usize]);
        assert_eq!((rule_of(tee), vi_body_bridge(near as u64)), (Some(false), -1), "she shows nothing now");
        breast_support::tests::forget(&[tee]);
    }
}
