//! Keeps the skin of the chest under open shirts and jackets when the breasts are larger than the game's own range.
//!
//! The game cuts a body into up to 255 regions, and each piece of clothing lists the ones it covers: that skin is not
//! drawn. The lists of open tops name patches on both sides of the chest, right for the game's own body. On a larger
//! one those patches come out past the edge of the cloth, and there are holes. So the chest is taken out of the lists of
//! open tops, in the game's memory only. A list that also names the middle of the chest belongs to a closed top, or to
//! one worn closed, and stays as it is.
//!
//! The lists are shared: others who wear the same open top keep that skin too, below the cloth. How they are laid out is
//! from vicerpf's docs/FORMAT.md (MIT); which region is where is from the body mesh itself.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::face_mesh::write_words;
use crate::hair_makeup;
use crate::wardrobe_naked::WornPiece;
use crate::wardrobe_studio::read_safe;

/// Shirts, hoodies, jackets, body warmers, coats, vests, other tops: the kinds that can be open in front.
const OPEN_TOPS: [u32; 7] =
    [0x1B3E_549C, 0x70D4_BE6A, 0xB82D_0DBA, 0xAC64_1C9A, 0xE06D_30CE, 0x485E_E834, 0x96B7_9275];

/// Regions of the body with arms and hands. Legs and head have lists of their own.
const BODY: u32 = 0xB4D9_D470;
type Regions = [u64; 4];
/// The front of the chest (88 regions), and those of it in the middle (27).
const CHEST: Regions = [0xEF07_E0FB_3A1F_F340, 0x6000_0000_0000_000F, 0x1CA0_0000_001F_2BC0, 0x7FFF_FDFC_A000_0000];
const MIDDLE: Regions = [0x0000_0008_201D_7000, 0x0000_0000_0000_0000, 0x0000_0000_000B_20C0, 0x49E6_6C00_0000_0000];
/// Of 36 open tops of the game, sets for the open front name 1 to 11 of the middle, and closed ones 12 or more.
const MIDDLE_WHEN_OPEN: u32 = 11;

/// An item: parent, ways to wear it (count, list).
const PARENT: usize = 0x04;
const WAYS: usize = 0x0C;
const WAY_LIST: usize = 0x10;
/// A way to wear it: the regions it hides, and more of them from farther away.
const WAY_SIZE: usize = 0xB8;
const NEAR: usize = 0x58;
const FAR: usize = 0x70;
/// A map: list and count.
const MAP_LIST: usize = 0x08;
const MAP_COUNT: usize = 0x10;
/// Entries of the maps: key and regions; key and map by level of detail; level and regions.
const HIDES_SIZE: usize = 36;
const FAR_SIZE: usize = 32;
const FAR_MAP: usize = 0x08;

/// Not known before the first look at the player: then it counts as wanted.
static WANTED: AtomicBool = AtomicBool::new(true);
static LOG_LINES: AtomicU32 = AtomicU32::new(0);
/// Items done, each with where it was: the game may load its data again.
static DONE: Mutex<Option<HashMap<u32, usize>>> = Mutex::new(None);

/// Whether the played lead's breasts need it.
pub(crate) fn want(on: bool) {
    WANTED.store(on, Ordering::Release);
}

fn count(a: &Regions, b: &Regions) -> u32 {
    a.iter().zip(b).map(|(x, y)| (x & y).count_ones()).sum()
}

/// The list without the chest; `None` if it is that of a closed top or names no chest.
fn opened(hides: &Regions) -> Option<Regions> {
    let open = count(hides, &CHEST) > 0 && count(hides, &MIDDLE) <= MIDDLE_WHEN_OPEN;
    open.then(|| std::array::from_fn(|i| hides[i] & !CHEST[i]))
}

/// Entries of a map: where each is.
fn entries(map: usize, size: usize) -> Vec<usize> {
    let n = usize::from(read_safe::<u16>(map + MAP_COUNT).unwrap_or(0));
    match read_safe::<usize>(map + MAP_LIST) {
        Some(list) if (1..=64).contains(&n) => (0..n).map(|i| list + i * size).collect(),
        _ => Vec::new(),
    }
}

fn keyed(map: usize, size: usize) -> Option<usize> {
    entries(map, size).into_iter().find(|&e| read_safe::<u32>(e) == Some(BODY))
}

/// Takes the chest out of the lists of one way to wear an item. Returns how many regions that were, near and far.
fn open_way(way: usize) -> Option<(u32, u32)> {
    let near = keyed(way + NEAR, HIDES_SIZE)? + 4;
    let hides = read_safe::<Regions>(near)?;
    let rest = opened(&hides)?;
    if !write_words(near, &rest) {
        return None;
    }
    let mut far = 0;
    if let Some(e) = keyed(way + FAR, FAR_SIZE) {
        for level in entries(e + FAR_MAP, HIDES_SIZE) {
            let Some(more) = read_safe::<Regions>(level + 4) else { continue };
            let n = count(&more, &CHEST);
            let rest: Regions = std::array::from_fn(|i| more[i] & !CHEST[i]);
            if n > 0 && write_words(level + 4, &rest) {
                far += n;
            }
        }
    }
    Some((count(&hides, &CHEST), far))
}

/// All ways to wear one item: (way, regions near, regions far) of those that were opened.
fn open_item(def: usize) -> Vec<(u32, u32, u32)> {
    let ways = read_safe::<i32>(def + WAYS).unwrap_or(0);
    let Some(list) = read_safe::<usize>(def + WAY_LIST).filter(|_| (1..=64).contains(&ways)) else { return Vec::new() };
    (0..ways as usize)
        .map(|i| list + i * WAY_SIZE)
        .filter_map(|way| open_way(way).map(|(near, far)| (read_safe::<u32>(way).unwrap_or(0), near, far)))
        .collect()
}

/// All that an item leaves out in any way of wearing it, near and far, whatever part of her the lists are for.
pub(crate) fn hides(item: u32) -> Regions {
    let mut out = Regions::default();
    let mut add = |at: usize| if let Some(r) = read_safe::<Regions>(at) { (0..4).for_each(|i| out[i] |= r[i]) };
    let mut item = item;
    for _ in 0..6 {
        let Some(def) = hair_makeup::item_def_ptr(item) else { break };
        let ways = read_safe::<i32>(def + WAYS).unwrap_or(0);
        if let Some(list) = read_safe::<usize>(def + WAY_LIST).filter(|_| (1..=64).contains(&ways)) {
            for way in (0..ways as usize).map(|i| list + i * WAY_SIZE) {
                entries(way + NEAR, HIDES_SIZE).into_iter().for_each(|e| add(e + 4));
                entries(way + FAR, FAR_SIZE).into_iter().flat_map(|e| entries(e + FAR_MAP, HIDES_SIZE)).for_each(|l| add(l + 4));
            }
        }
        match read_safe::<u32>(def + PARENT) {
            Some(parent) if parent != 0 && parent != item => item = parent,
            _ => break,
        }
    }
    out
}

/// For clothes that are about to be put on, or are worn.
pub(crate) fn open_up(pieces: &[WornPiece]) {
    if !WANTED.load(Ordering::Acquire) {
        return;
    }
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    let done = done.get_or_insert_default();
    for p in pieces.iter().filter(|p| p.item != 0 && OPEN_TOPS.contains(&p.slot)) {
        let mut item = p.item;
        // An item has its lists from the ones it is based on.
        for _ in 0..6 {
            let Some(def) = hair_makeup::item_def_ptr(item) else { break };
            if done.insert(item, def) != Some(def) {
                let ways = open_item(def);
                if LOG_LINES.fetch_add(1, Ordering::Relaxed) < 200 {
                    tracing::info!("vi_body [open chest]: {:08x} ({item:08x}) kept skin (way, regions, from afar) {ways:x?}", p.item);
                }
            }
            match read_safe::<u32>(def + PARENT) {
                Some(parent) if parent != 0 && parent != item => item = parent,
                _ => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hawaiian Shirt (kit 0D96348D): open, open from afar, buttoned, and all of it.
    const OPEN: Regions = [0x1000_0001_8C00_0000, 0x4000_01FF_FFD0_0000, 0x1F5B_0000_6010_CCBE, 0x300A_087F_7B00_0040];
    const OPEN_FAR: Regions = [0xE700_0000_0200_0000, 0x200F_EA00_4000_FABE, 0x0000_8000_0000_0010, 0x02E4_0220_0080_0000];
    const BUTTONED: Regions = [0xFF07_E0FF_DE00_0000, 0xE0F0_7FFF_FFDF_0FC7, 0x1FFB_0000_601F_EFFF, 0x7FFF_FDFF_7A00_007E];
    const ALL: Regions = [0xFFFF_FFFF_FFFF_FFFF, 0xFFFF_FFFF_FFFF_FFFF, 0x1FFB_FFE0_7E1F_BFFF, 0x7FFF_FFFF_FBFF_E07E];

    #[test]
    fn only_open_fronts_keep_the_chest() {
        assert_eq!((count(&CHEST, &CHEST), count(&MIDDLE, &CHEST)), (88, 27));
        let rest = opened(&OPEN).unwrap();
        assert_eq!((count(&OPEN, &CHEST), count(&rest, &CHEST)), (20, 0));
        assert_eq!(count(&rest, &OPEN), count(&OPEN, &OPEN) - 20, "back, shoulders and belly stay hidden");
        assert!(opened(&BUTTONED).is_none() && opened(&ALL).is_none() && opened(&rest).is_none() && opened(&[0; 4]).is_none());
    }

    fn put<T: Copy>(at: &mut [u8], off: usize, v: T) {
        assert!(off + size_of::<T>() <= at.len());
        unsafe { at.as_mut_ptr().add(off).cast::<T>().write_unaligned(v) }
    }

    /// An item laid out as the game has it, with an open and a buttoned way to wear it.
    #[test]
    fn finds_the_lists_of_an_item() {
        let mut near = [vec![0u8; 2 * HIDES_SIZE], vec![0u8; 2 * HIDES_SIZE]];
        for (list, hides) in near.iter_mut().zip([OPEN, BUTTONED]) {
            put(list, 0, 0x4A2F_7F1Du32);
            put(list, 4, ALL);
            put(list, HIDES_SIZE, BODY);
            put(list, HIDES_SIZE + 4, hides);
        }
        let mut level = vec![0u8; HIDES_SIZE];
        put(&mut level, 0, 2u8);
        put(&mut level, 4, OPEN_FAR);
        let mut far = vec![0u8; FAR_SIZE];
        put(&mut far, 0, BODY);
        put(&mut far, FAR_MAP + MAP_LIST, level.as_ptr() as usize);
        put(&mut far, FAR_MAP + MAP_COUNT, 1u16);
        let mut ways = vec![0u8; 2 * WAY_SIZE];
        for (i, way) in [0xD0E9_DCBFu32, 0x3E73_C25E].into_iter().enumerate() {
            put(&mut ways, i * WAY_SIZE, way);
            put(&mut ways, i * WAY_SIZE + NEAR + MAP_LIST, near[i].as_ptr() as usize);
            put(&mut ways, i * WAY_SIZE + NEAR + MAP_COUNT, 2u16);
        }
        put(&mut ways, FAR + MAP_LIST, far.as_ptr() as usize);
        put(&mut ways, FAR + MAP_COUNT, 1u16);
        let mut item = vec![0u8; 0x58];
        put(&mut item, WAYS, 2i32);
        put(&mut item, WAY_LIST, ways.as_ptr() as usize);

        let n = count(&OPEN_FAR, &CHEST);
        let def = item.as_ptr() as usize;
        assert_eq!(open_item(def), [(0xD0E9_DCBF, 20, n)]);
        let at = |list: &Vec<u8>, off: usize| read_safe::<Regions>(list.as_ptr() as usize + off).unwrap();
        assert_eq!(at(&near[0], HIDES_SIZE + 4), opened(&OPEN).unwrap());
        assert_eq!(at(&near[0], 4), ALL, "other parts of the body stay");
        assert_eq!(at(&near[1], HIDES_SIZE + 4), BUTTONED);
        assert_eq!(count(&at(&level, 4), &CHEST), 0);
        assert!(open_item(def).is_empty(), "once is enough");
        assert!(open_item(0).is_empty());
    }
}
