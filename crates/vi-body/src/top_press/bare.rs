//! Shows the skin that a smaller top leaves bare.
//!
//! The game cuts her body into regions and leaves out those that her clothes cover as made. A top shown in a smaller size
//! covers less, and there would be holes. What is left out is kept for each person, put together from all she wears, and
//! looked at again in every frame it is drawn. So it can be changed while she wears the clothes, for her alone, and the
//! game's own list comes back with the size.
//!
//! What shows depends on more than the size: how large her breasts are, how the top presses them, where one looks from. So
//! under tops that ogc-cloth keeps off her skin her whole chest is drawn, in every size.

use std::sync::Mutex;

use super::bare_data::PLACES;
use super::shape::{Lies, V, Worn};
use crate::body_details::{SLOT_BODYLOWERS, SLOT_BODYUPPERS};
use crate::cloth_marks::pointer;
use crate::face_mesh::write_words;
use crate::rva;
use crate::wardrobe_studio::read_safe;

pub type Regions = [u64; 4];

/// Skin this close to the new edge is shown too: a region is only left out as a whole, and the cloth moves a little.
const MARGIN: f32 = 0.018;

/// What of her skin is covered by the clothes as made and not in the size they are shown in.
pub fn bare(made: &[Lies], shown: &[Lies]) -> Regions {
    let skin: Vec<(V, V)> = PLACES.iter().map(|p| (p.1, p.2)).collect();
    let [made, shown] = [made, shown].map(|w| w.iter().map(|l| Worn::new(l, &skin)).collect::<Vec<_>>());
    let covers = |worn: &[Worn], p: V, n: V| worn.iter().any(|w| w.outmost(p, n).is_some());
    let mut out = Regions::default();
    for &(region, p, n) in &PLACES {
        let (word, bit) = (usize::from(region / 64), 1u64 << (region % 64));
        if out[word] & bit == 0 && around(p, n).into_iter().any(|q| covers(&made, q, n) && !covers(&shown, q, n)) {
            out[word] |= bit;
        }
    }
    out
}

/// All of her chest, from side to side and from below the breasts to the collarbones.
pub fn chest() -> Regions {
    static CHEST: std::sync::OnceLock<Regions> = std::sync::OnceLock::new();
    *CHEST.get_or_init(|| {
        let mut out = Regions::default();
        let mut arms = Regions::default();
        for (region, p, _) in &PLACES {
            let (word, bit) = (usize::from(region / 64), 1u64 << (region % 64));
            if p[0].abs() > 0.235 {
                arms[word] |= bit;
            } else if p[0].abs() < 0.19 && p[1] < 0.03 {
                out[word] |= bit;
            }
        }
        std::array::from_fn(|i| out[i] & !arms[i])
    })
}

/// Regions of her belly and her sides below [`PLACES`], and how high the middle of each is.
const BELLY: [(u8, f32); 39] = [
    (35, 0.200), (36, 0.181), (37, 0.156), (38, 0.138), (39, 0.076), (40, 0.028), (41, -0.001), (45, 0.188),
    (46, 0.160), (47, 0.135), (48, 0.121), (49, 0.108), (50, 0.079), (51, 0.042), (52, 0.007), (56, 0.190),
    (57, 0.160), (58, 0.148), (59, 0.130), (62, 0.179), (63, 0.156), (64, 0.143), (65, 0.115), (66, 0.090),
    (67, 0.066), (68, 0.037), (69, 0.002), (72, 0.174), (73, 0.161), (74, 0.139), (75, 0.122), (76, 0.091),
    (77, 0.056), (79, 0.017), (140, 0.013), (183, 0.084), (223, 0.057), (231, 0.115), (232, 0.076),
];

/// Her front and sides over a hem as high as `hem`. One can look up there where ogc-cloth leaves out what closes a short top on
/// the inside, and the front of a short shirt goes up over her breasts. A region that reaches a little below the hem is shown too.
pub fn belly(hem: f32) -> Regions {
    let mut out = Regions::default();
    BELLY.iter().filter(|b| b.1 > hem - 0.04).for_each(|b| out[usize::from(b.0 / 64)] |= 1 << (b.0 % 64));
    out
}

/// Regions of her back, and how high the middle of each is.
const BACK: [(u8, f32); 53] = [
    (70, 0.229), (71, 0.205), (72, 0.195), (78, 0.027), (79, 0.019), (80, 0.438),
    (83, 0.436), (84, 0.436), (86, 0.432), (88, 0.427), (89, 0.409), (90, 0.396),
    (91, 0.376), (92, 0.319), (93, 0.281), (94, 0.262), (95, 0.235), (96, 0.419),
    (97, 0.404), (98, 0.380), (99, 0.356), (100, 0.310), (101, 0.303), (102, 0.270),
    (103, 0.422), (104, 0.356), (105, 0.201), (106, 0.197), (107, 0.181), (108, 0.148),
    (109, 0.175), (110, 0.121), (111, 0.104), (112, 0.092), (113, 0.055), (114, 0.021),
    (115, 0.005), (127, 0.436), (129, 0.325), (130, 0.293), (131, 0.259), (132, 0.263),
    (133, 0.226), (143, 0.302), (157, 0.231), (158, 0.375), (182, 0.327), (184, 0.413),
    (185, 0.394), (198, 0.325), (222, 0.331), (224, 0.410), (225, 0.368),
];

/// Her back over a hem as high as `hem`. A short top that rides up leaves it in the open, with what it covers as made left out.
/// A region that reaches a little below the hem is shown too.
pub fn back(hem: f32) -> Regions {
    let mut out = Regions::default();
    BACK.iter().filter(|b| b.1 > hem - 0.04).for_each(|b| out[usize::from(b.0 / 64)] |= 1 << (b.0 % 64));
    out
}

/// The place, and four around it on the skin.
fn around(p: V, n: V) -> [V; 5] {
    let long = (n[0] * n[0] + n[1] * n[1]).sqrt();
    let side = if long > 1e-3 { [-n[1] / long, n[0] / long, 0.0] } else { [1.0, 0.0, 0.0] };
    let up = [n[1] * side[2] - n[2] * side[1], n[2] * side[0] - n[0] * side[2], n[0] * side[1] - n[1] * side[0]];
    let by = |v: V, s: f32| std::array::from_fn(|k| p[k] + v[k] * s);
    [p, by(side, MARGIN), by(side, -MARGIN), by(up, MARGIN), by(up, -MARGIN)]
}

/// How a person is put together: her parts, each with the numbers of its two lists of regions left out, and these lists.
const PARTS: usize = 0x0C;
const PART_LISTS: usize = 0x10;
const PART_LIST_SIZE: usize = 0x10;
const PART_NEAR: usize = 0x04;
const PART_COUNT: usize = 0x1C;
const PART_INFO: usize = 0x20;
const PART_INFO_SIZE: usize = 0x110;
const PART_SLOT: usize = 0x1C;
/// The regions left out from anywhere: a number and the regions.
const NEAR: usize = 0x60;
const NEAR_COUNT: usize = 0x68;
const NEAR_SIZE: usize = 36;
/// More of them by level of detail.
const LISTS: usize = 0x78;
const LIST_COUNT: usize = 0x80;
const LIST_SIZE: usize = 0xA8;
/// A list: its number, and the regions for each level of detail.
const LEVEL_COUNT: usize = 0x0C;
const LEVELS: usize = 0x10;
const LEVEL_SIZE: usize = 36;
const NO_LIST: u32 = u32::MAX;
const MOST: u32 = 64;

/// Where the regions are that are left out of her upper body: those left out from anywhere, and those of each level of
/// detail. The game draws a region only if none of them names it.
fn left_out(ped: usize, slot: u32) -> Option<Vec<usize>> {
    let look = pointer(pointer(ped + rva::ENT_DRAW_HANDLER_OFF)? + rva::DRAW_HANDLER_VAR_COMP_OFF)?;
    let count = |at: usize| read_safe::<u32>(look + at).filter(|n| (1..=MOST).contains(n));
    let (parts, info) = (count(PARTS)?.min(count(PART_COUNT)?) as usize, pointer(look + PART_INFO)?);
    let part = (0..parts).find(|i| read_safe::<u32>(info + i * PART_INFO_SIZE + PART_SLOT) == Some(slot))?;
    let part = pointer(look + PART_LISTS)? + part * PART_LIST_SIZE;
    // The list with the number that is kept at `number` for this part.
    let list = |number: usize, lists: usize, count: usize, size: usize| {
        let number = read_safe::<u32>(part + number).filter(|&n| n != NO_LIST)?;
        let (lists, n) = (pointer(look + lists)?, read_safe::<u16>(look + count).filter(|&n| u32::from(n) <= MOST)?);
        (0..usize::from(n)).map(|i| lists + i * size).find(|&l| read_safe::<u32>(l) == Some(number))
    };
    let near = list(PART_NEAR, NEAR, NEAR_COUNT, NEAR_SIZE).map(|l| l + 4);
    let levels = || {
        let list = list(0, LISTS, LIST_COUNT, LIST_SIZE)?;
        let (levels, n) = (pointer(list + LEVELS)?, read_safe::<u8>(list + LEVEL_COUNT).filter(|&n| n <= 8)?);
        Some((0..usize::from(n)).map(move |i| levels + i * LEVEL_SIZE + 4))
    };
    Some(near.into_iter().chain(levels().into_iter().flatten()).collect())
}

/// A list that holds something of ours: where, what the game had there, and what we left.
#[derive(Clone, Copy)]
struct Ours {
    at: usize,
    game: Regions,
    left: Regions,
}

static OURS: Mutex<Vec<(usize, Vec<Ours>)>> = Mutex::new(Vec::new());
const PEOPLE: usize = 8;

/// Underwear bottoms, swimsuits and bodysuits, tights.
const UNDIES: u32 = 0x768B_C00A;
const SWIMSUITS: u32 = 0x1FA3_2872;
const TIGHTS: u32 = 0x4E34_7DC1;

/// What the skirt she wears leaves out: always, since a skirt swings and goes up and her seat and legs are to be whole
/// under it. While ogc-cloth has a bottom slid down (`ogc_cloth_slid`), what pants and shorts leave out as well.
fn slid(ped: usize) -> Regions {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    type Ask = unsafe extern "system" fn() -> i32;
    let mut out = Regions::default();
    let down = unsafe {
        let host = GetModuleHandleA(c"ogc-cloth.asi".as_ptr().cast());
        !host.is_null() && GetProcAddress(host, c"ogc_cloth_slid".as_ptr().cast()).is_some_and(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Ask>(f)() != 0)
    };
    // Skirts; pants, shorts.
    let slots: &[u32] = if down { &[0xA0E3_AB7F, 0x1D4C_528A, 0x9173_11A8] } else { &[0xA0E3_AB7F] };
    for p in crate::wardrobe_naked::worn_pieces(ped).iter().filter(|p| p.item != 0 && slots.contains(&p.slot)) {
        let more = crate::open_chest::hides(p.item);
        (0..4).for_each(|i| out[i] |= more[i]);
    }
    out
}

/// Socks, a part of their own under a shoe.
const SOCKS: u32 = 0x7B42_0F92;
/// The regions of her legs and feet that lie on one side only (feet_fr1_000_nude_cull): none below the knee crosses over.
const LEFT: Regions = [0xF000_0000_0800_00C0, 0x07FF_C000_7FE7_81BF, 0x0000_0000_0000_001E, 0x0000_003F_80F4_0000];
const RIGHT: Regions = [0x0000_0000_1000_0300, 0, 0xFE00_03FF_3C0D_FF80, 0x03F8_0F40_0000_F03F];

/// Her ankle and foot on either side: the regions that begin less than 0.2 m above the sole.
const FOOT_LEFT: Regions = [0, 0x0780_0000_0000_01A0, 0, 0x0000_003F_80F4_0000];
const FOOT_RIGHT: Regions = [0, 0, 0x0000_0000_000D_0000, 0x03F8_0F40_0000_003C];

/// What is drawn of a leg out of its shoe, on her legs and on her socks or tights: the whole side. What the boot names is
/// not all that stays hidden with it (toes, heel and a ring above the ankle stayed cut). Below the ankle only socks and
/// tights count as covering it, since other pieces name those regions for ways they are not worn; above, any of them.
fn out_of_shoe(over: &Regions, rest: &Regions, mask: i32) -> (Regions, Regions) {
    let feet = of_side(&std::array::from_fn(|i| FOOT_LEFT[i] | FOOT_RIGHT[i]), mask);
    let under = of_side(&[!0; 4], mask);
    (std::array::from_fn(|i| (under[i] & !rest[i] & !feet[i]) | (feet[i] & !over[i])), under)
}

/// Of what her footwear leaves out, the part on the sides of `mask` (bit 1 left, bit 2 right).
fn of_side(footwear: &Regions, mask: i32) -> Regions {
    std::array::from_fn(|i| footwear[i] & ((if mask & 1 != 0 { LEFT[i] } else { 0 }) | (if mask & 2 != 0 { RIGHT[i] } else { 0 })))
}

/// The foot that is out of its shoe while ogc-cloth does not draw it (`ogc_cloth_shoes_off`): what her footwear leaves out on
/// that side, and of it what nothing else she wears leaves out, which is bare skin.
fn unshod(ped: usize) -> (Regions, Regions) {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    type Ask = unsafe extern "system" fn() -> i32;
    let off = unsafe {
        let host = GetModuleHandleA(c"ogc-cloth.asi".as_ptr().cast());
        if host.is_null() { 0 } else { GetProcAddress(host, c"ogc_cloth_shoes_off".as_ptr().cast()).map_or(0, |f| std::mem::transmute::<unsafe extern "system" fn() -> isize, Ask>(f)()) }
    };
    if off == 0 || crate::rva::local_player_ped() != Some(ped) {
        return Default::default();
    }
    let [mut over, mut rest] = [Regions::default(); 2];
    let mut named = Vec::new();
    for p in crate::wardrobe_naked::worn_pieces(ped).iter().filter(|p| p.item != 0) {
        let more = crate::open_chest::hides(p.item);
        let footwear = [0xD7C6_BADD, 0x777E_C6EF].contains(&p.slot);
        let feet: u32 = (0..4).map(|i| (more[i] & (FOOT_LEFT[i] | FOOT_RIGHT[i])).count_ones()).sum();
        if feet != 0 {
            named.push((p.slot, p.item, feet));
        }
        (0..4).for_each(|i| {
            if !footwear {
                rest[i] |= more[i];
                if [TIGHTS, SOCKS].contains(&p.slot) {
                    over[i] |= more[i];
                }
            }
        });
    }
    static SAID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
    if SAID.swap(off, std::sync::atomic::Ordering::Relaxed) != off {
        tracing::info!("vi_body [shoe]: foot mask {off} is out; (slot, item, foot regions named) {named:x?}");
    }
    out_of_shoe(&over, &rest, off)
}

/// What a towel she wears leaves out. It hangs from her as cloth and stands open at its top and hem: she is all there under it.
fn under_hem(ped: usize) -> Regions {
    let mut out = Regions::default();
    let worn = crate::wardrobe_naked::worn_pieces(ped);
    for p in worn.iter().filter(|p| p.item != 0 && p.slot == crate::wardrobe_naked::TOWEL_SLOT) {
        let more = crate::open_chest::hides(p.item);
        (0..4).for_each(|i| out[i] |= more[i]);
    }
    out
}

/// Script thread, every scan: these regions are drawn although her clothes leave them out. None gives the game's own back.
/// Returns how many regions that is, when it changed.
pub fn show(ped: usize, bare: &Regions) -> Option<u32> {
    let mut all = OURS.lock().unwrap_or_else(|e| e.into_inner());
    let at = all.iter().position(|o| o.0 == ped);
    let slid = slid(ped);
    let hem = under_hem(ped);
    // Her legs and seat, where clothes that have moved since no longer are.
    let below: Regions = std::array::from_fn(|i| slid[i] | hem[i]);
    let (foot, under) = unshod(ped);
    if at.is_none() && *bare == Regions::default() && below == Regions::default() && under == Regions::default() {
        return None;
    }
    let upper: Regions = std::array::from_fn(|i| bare[i] | slid[i] | hem[i]);
    let mut lists: Vec<(usize, Regions)> = left_out(ped, SLOT_BODYUPPERS).unwrap_or_default().into_iter().map(|a| (a, upper)).collect();
    if below != Regions::default() || under != Regions::default() || at.is_some() {
        // The skirt cuts away what lies below it: her skin, and also her underwear, swimwear or tights. Below a towel's hem only her skin is drawn.
        let with = |a: Regions, b: Regions| -> Regions { std::array::from_fn(|i| a[i] | b[i]) };
        for (slot, shown) in [(SLOT_BODYLOWERS, with(below, foot)), (UNDIES, slid), (SWIMSUITS, slid), (TIGHTS, with(slid, under)), (SOCKS, under)] {
            lists.extend(left_out(ped, slot).unwrap_or_default().into_iter().map(|a| (a, shown)));
        }
    }
    let before = at.map(|i| all.swap_remove(i).1).unwrap_or_default();
    let (mut now, mut changed) = (Vec::new(), None);
    for (at, bare) in lists {
        let Some(is) = read_safe::<Regions>(at) else { continue };
        // Anything but what we left there is new from the game.
        let game = before.iter().find(|o| o.at == at && o.left == is).map_or(is, |o| o.game);
        let left: Regions = std::array::from_fn(|i| game[i] & !bare[i]);
        if left != is {
            if !write_words(at, &left) {
                continue;
            }
            changed = changed.max(Some(game.iter().zip(&left).map(|(g, l)| (g & !l).count_ones()).sum()));
        }
        if left != game {
            now.push(Ours { at, game, left });
        }
    }
    if !now.is_empty() {
        // Those gone longest are first.
        if all.len() >= PEOPLE {
            all.remove(0);
        }
        all.push((ped, now));
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::top_press::shape::Mesh;

    /// A sheet in front of the chest from the belly up to `top`, a grid of 1 cm.
    fn sheet(top: f32) -> Lies {
        let (w, h) = (41usize, ((top - 0.10) / 0.01).round() as usize + 1);
        let front = |x: f32| -0.12 + 1.2 * x * x;
        let points = (0..h).flat_map(|j| (0..w).map(move |i| { let x = -0.20 + 0.01 * i as f32; [x, front(x), 0.10 + 0.01 * j as f32] })).collect();
        let at = |i: usize, j: usize| (j * w + i) as u32;
        let faces = (0..h - 1).flat_map(|j| (0..w - 1).flat_map(move |i| [[at(i, j), at(i + 1, j), at(i, j + 1)], [at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]])).collect();
        (points, faces)
    }

    fn regions_at(low: f32, high: f32) -> Regions {
        let mut out = Regions::default();
        PLACES.iter().filter(|(_, p, n)| n[1] < -0.8 && p[0].abs() < 0.10 && (low..high).contains(&p[2])).for_each(|p| out[usize::from(p.0 / 64)] |= 1 << (p.0 % 64));
        out
    }

    #[test]
    fn a_foot_out_of_its_shoe_shows_its_own_side_only() {
        let both: Regions = std::array::from_fn(|i| LEFT[i] | RIGHT[i]);
        assert!((0..4).all(|i| LEFT[i] & RIGHT[i] == 0));
        assert_eq!(of_side(&both, 1), LEFT);
        assert_eq!(of_side(&both, 2), RIGHT);
        assert_eq!(of_side(&both, 3), both);
        assert_eq!(of_side(&both, 0), Regions::default());
    }

    #[test]
    fn a_leg_out_of_its_shoe_is_whole() {
        let both: Regions = std::array::from_fn(|i| FOOT_LEFT[i] | FOOT_RIGHT[i]);
        assert!((0..4).all(|i| FOOT_LEFT[i] & !LEFT[i] == 0 && FOOT_RIGHT[i] & !RIGHT[i] == 0));
        let none = Regions::default();
        assert_eq!(out_of_shoe(&none, &none, 1), (LEFT, LEFT), "nothing else worn: all of that side, whatever the boot names");
        assert_eq!(out_of_shoe(&none, &both, 1), (LEFT, LEFT), "odd names do not keep the foot cut");
        assert_eq!(out_of_shoe(&LEFT, &LEFT, 1), (none, LEFT), "socks and what covers her shin keep it hidden");
        assert_eq!(out_of_shoe(&none, &none, 0), (none, none));
    }

    #[test]
    fn what_a_lower_edge_leaves_is_bare() {
        let (made, low) = ([sheet(0.40)], [sheet(0.28)]);
        assert_eq!(bare(&made, &made), Regions::default(), "as made nothing is");
        assert_eq!(bare(&[], &[]), Regions::default());
        assert_eq!(bare(&low, &made), Regions::default(), "a bigger one leaves nothing");
        let out = bare(&made, &low);
        let above = regions_at(0.30, 0.36);
        assert!(above != Regions::default() && (0..4).all(|i| above[i] & !out[i] == 0), "all that lies above the new edge");
        // Another piece over it still covers it.
        assert_eq!(bare(&[made[0].clone(), sheet(0.40)], &[low[0].clone(), sheet(0.40)]), Regions::default());
        let mut below = regions_at(0.17, 0.22);
        let edge = regions_at(0.255, 0.45);
        (0..4).for_each(|i| below[i] &= !edge[i]);
        assert!(below != Regions::default() && (0..4).all(|i| below[i] & out[i] == 0), "what lies well below it stays left out");
    }

    #[test]
    fn the_whole_chest_is_front_and_sides() {
        let (chest, front) = (chest(), regions_at(0.19, 0.40));
        assert!((0..4).all(|i| front[i] & !chest[i] == 0), "all of the front");
        let n: u32 = chest.iter().map(|w| w.count_ones()).sum();
        assert!((95..125).contains(&n), "{n} regions");
        let back = PLACES.iter().filter(|(_, p, _)| p[1] > 0.09).any(|(k, ..)| chest[usize::from(k / 64)] >> (k % 64) & 1 == 1);
        assert!(!back, "not her back");
    }

    #[test]
    fn over_a_hem_her_belly_shows() {
        let n = |hem: f32| belly(hem).iter().map(|w| w.count_ones()).sum::<u32>();
        assert_eq!((n(-0.1), n(0.3)), (BELLY.len() as u32, 0));
        assert!(n(0.05) > n(0.12) && n(0.12) > n(0.16));
        assert!((0..4).all(|i| belly(0.12)[i] & !belly(0.05)[i] == 0));
        // Her lower back too, left and right of the spine.
        let has = |hem: f32, r: usize| back(hem)[r / 64] >> (r % 64) & 1 == 1;
        assert!([71, 72, 108].iter().all(|&r| has(0.15, r)) && !has(0.15, 115));
    }

    #[test]
    fn a_smaller_top_leaves_some_bare() {
        let (points, faces) = sheet(0.40);
        let made = Mesh { points, faces, ..Mesh::default() };
        let small = made.sized(0.5);
        let out = bare(&[(made.points.clone(), made.faces.clone())], &[(small.points, small.faces)]);
        assert_ne!(out, Regions::default());
    }

    /// A person as the game keeps her: two parts, the second her upper body, with two levels of detail.
    struct Person {
        blocks: Vec<Vec<u64>>,
        lists: [usize; 2],
        near: usize,
    }

    fn put<T: Copy>(b: &mut [u64], at: usize, v: T) {
        assert!(at + size_of::<T>() <= b.len() * 8);
        unsafe { b.as_mut_ptr().cast::<u8>().add(at).cast::<T>().write_unaligned(v) }
    }

    fn person(hides: [Regions; 2], list_of_body: u32) -> Person {
        let block = |n: usize| vec![0u64; n / 8 + 1];
        let mut b = [block(rva::ENT_DRAW_HANDLER_OFF + 8), block(rva::DRAW_HANDLER_VAR_COMP_OFF + 8), block(0x90), block(2 * PART_LIST_SIZE), block(2 * PART_INFO_SIZE), block(2 * LIST_SIZE), block(2 * LEVEL_SIZE), block(2 * NEAR_SIZE)];
        let at: Vec<usize> = b.iter().map(|b| b.as_ptr() as usize).collect();
        put(&mut b[0], rva::ENT_DRAW_HANDLER_OFF, at[1]);
        put(&mut b[1], rva::DRAW_HANDLER_VAR_COMP_OFF, at[2]);
        put(&mut b[2], PARTS, 2u32);
        put(&mut b[2], PART_COUNT, 2u32);
        put(&mut b[2], PART_LISTS, at[3]);
        put(&mut b[2], PART_INFO, at[4]);
        put(&mut b[2], LISTS, at[5]);
        put(&mut b[2], LIST_COUNT, 2u16);
        put(&mut b[2], NEAR, at[7]);
        put(&mut b[2], NEAR_COUNT, 2u16);
        put(&mut b[3], 0, NO_LIST);
        put(&mut b[3], PART_NEAR, 7u32);
        put(&mut b[3], PART_LIST_SIZE, list_of_body);
        // The two kinds have numbers of their own.
        put(&mut b[3], PART_LIST_SIZE + PART_NEAR, if list_of_body == 7 { 2u32 } else { list_of_body });
        put(&mut b[7], 0, 7u32);
        put(&mut b[7], NEAR_SIZE, 2u32);
        put(&mut b[7], NEAR_SIZE + 4, hides[0]);
        put(&mut b[4], PART_INFO_SIZE + PART_SLOT, SLOT_BODYUPPERS);
        put(&mut b[5], 0, 3u32);
        put(&mut b[5], LIST_SIZE, 7u32);
        put(&mut b[5], LIST_SIZE + LEVEL_COUNT, 2u8);
        put(&mut b[5], LIST_SIZE + LEVELS, at[6]);
        put(&mut b[6], 4, hides[0]);
        put(&mut b[6], LEVEL_SIZE, 2u8);
        put(&mut b[6], LEVEL_SIZE + 4, hides[1]);
        Person { lists: [at[6] + 4, at[6] + LEVEL_SIZE + 4], near: at[7] + NEAR_SIZE + 4, blocks: b.into() }
    }

    impl Person {
        fn ped(&self) -> usize {
            self.blocks[0].as_ptr() as usize
        }
        fn near(&self) -> Regions {
            read_safe(self.near).unwrap()
        }
        fn hides(&self) -> [Regions; 2] {
            self.lists.map(|at| read_safe(at).unwrap())
        }
    }

    #[test]
    fn regions_are_shown_and_given_back() {
        let (near, far) = ([0xFF, 0, 5, 0], [0xFFF, 0, 5, 1]);
        let p = person([near, far], 7);
        assert_eq!(show(p.ped(), &[0; 4]), None);
        assert_eq!(p.hides(), [near, far]);
        assert_eq!(show(p.ped(), &[0xF0, 0, 1, 0]), Some(5));
        assert_eq!(p.hides(), [[0x0F, 0, 4, 0], [0xF0F, 0, 4, 1]]);
        assert_eq!(p.near(), [0x0F, 0, 4, 0], "the one for everywhere too, or they stay holes");
        assert_eq!(show(p.ped(), &[0xF0, 0, 1, 0]), None, "once is enough");
        // Less of it, from the game's own and not from ours.
        assert!(show(p.ped(), &[0x10, 0, 0, 0]).is_some());
        assert_eq!(p.hides()[0], [0xEF, 0, 5, 0]);
        // Another outfit: the game writes its own list.
        let new: Regions = [0x3F, 0, 0, 0];
        assert!(write_words(p.lists[0], &new));
        assert!(show(p.ped(), &[0x10, 0, 0, 0]).is_some());
        assert_eq!(p.hides()[0], [0x2F, 0, 0, 0]);
        assert!(show(p.ped(), &[0; 4]).is_some());
        assert_eq!(p.hides(), [new, far], "all of the game's own is back");
        assert_eq!(p.near(), near);
        assert!(OURS.lock().unwrap().iter().all(|o| o.0 != p.ped()));
    }

    #[test]
    fn a_body_nothing_is_left_out_of_is_not_touched() {
        for number in [NO_LIST, 9] {
            let p = person([[1; 4]; 2], number);
            assert_eq!(show(p.ped(), &[u64::MAX; 4]), None);
            assert_eq!(p.hides(), [[1; 4]; 2]);
        }
        assert_eq!(show(0, &[1; 4]), None);
    }
}
