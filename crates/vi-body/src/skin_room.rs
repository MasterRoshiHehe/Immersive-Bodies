//! Breasts and butt a little smaller while clothes cover them.
//!
//! Clothes hang on a few clothing bones, the skin on many more. Between those bones, and while the body swings, the
//! cloth cannot follow the skin exactly, and skin comes through. Under cloth nobody sees the skin, so it can make
//! room: the clothing bones, and with them the look of the clothes, stay where they are.

use body_core::{BodyPreset, GarmentRefitConfig};

use crate::breast_support::{FIRM_SLOTS, GAME_BRA};
use crate::chest_fit;
use crate::top_press::Press;

/// Size of the breasts under a top, once `chest_fit` shapes that top.
const BREASTS: f32 = 0.92;
/// Size of the breasts under a jacket over a top. The top hangs partly on the breasts, so it keeps back from the jacket.
const BREASTS_LAYERED: f32 = 0.75;
/// Size of the butt under a skirt, shorts, trousers or a one-piece.
const BUTT: f32 = 0.90;

/// T-shirts, tank tops, sweatshirts, sweaters, shirts, hoodies, jackets, body warmers, coats, vests, other tops.
const TOPS: [u32; 11] = [
    0xB717_4333, 0x3F50_F104, 0x690F_FEE0, 0x1F46_FAEE, 0x1B3E_549C, 0x70D4_BE6A, 0xB82D_0DBA, 0xAC64_1C9A, 0xE06D_30CE,
    0x485E_E834, 0x96B7_9275,
];
/// Hoodies, jackets, body warmers, coats, vests.
pub(crate) const OPEN_FRONTS: [u32; 5] = [0x70D4_BE6A, 0xB82D_0DBA, 0xAC64_1C9A, 0xE06D_30CE, 0x485E_E834];
/// Pants, shorts, skirts.
const BOTTOMS: [u32; 3] = [0x1D4C_528A, 0x9173_11A8, 0xA0E3_AB7F];
/// Dresses, full body clothes, jumpsuits, overalls, rompers, bodysuits.
const ONE_PIECES: [u32; 7] =
    [0xE067_789F, 0xA292_6F9B, 0xAC82_AD6B, 0x8024_7D56, 0xA90A_E93C, 0xBCFE_AD6C, 0xF2A8_5059];

/// Sizes to put on the breast and butt bones, 1 = as the sliders say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub breasts: f32,
    pub butt: f32,
    /// A jacket over a top: `chest_fit` has another shape for that, and the breasts swing less.
    pub layered: bool,
    /// How much the clothes hold the breasts up against their hang, 0..1 (`breast_support`).
    pub support: f32,
    pub motion: Motion,
    /// What the worn top does to the place of the breasts (`top_press`).
    pub press: Press,
}

/// What a worn top sets for the breasts' own motion, in place of physics.json.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub bounce: Option<f32>,
    pub softness: Option<f32>,
    pub settling: Option<f32>,
    /// Taken as it is: no clothes hold it up.
    pub sag: Option<f32>,
    /// How far the breasts swing up, down, forward, back, and left and right (`jiggle::SWING_RANGE`, 1 = as before).
    pub up: Option<f32>,
    pub down: Option<f32>,
    pub forward: Option<f32>,
    pub back: Option<f32>,
    pub left_right: Option<f32>,
    /// How heavy the breasts feel (`jiggle::WEIGHT_RANGE`, 1 = as before).
    pub weight: Option<f32>,
    /// How far what a top leaves bare bounces, and what is in it (`jiggle::TOPS_RANGE`, 1 = as the top holds them).
    pub cleavage: Option<f32>,
    pub in_top: Option<f32>,
}

const HERS: Motion =
    Motion {
        bounce: None,
        softness: None,
        settling: None,
        sag: None,
        up: None,
        down: None,
        forward: None,
        back: None,
        left_right: None,
        weight: None,
        cleavage: None,
        in_top: None,
    };

pub const NONE: Room = Room { breasts: 1.0, butt: 1.0, layered: false, support: 0.0, motion: HERS, press: Press { way: [[0.0; 3]; 2] } };

impl Room {
    /// Sag, and how much of it the clothes hold up.
    pub fn sag(&self, body: f32) -> (f32, f32) {
        self.motion.sag.map_or((body, self.support), |own| (own, 0.0))
    }

    /// A jacket over a top that nothing keeps off that top: the breasts cannot swing far in there. Where ogc-cloth keeps both off
    /// them they have their full size ([`Room::keep_size`]), and swing as in any top.
    pub fn is_stiff(&self) -> bool {
        self.layered && self.breasts < 1.0
    }

    /// Covered breasts keep their size where ogc-cloth keeps the clothes off them (`cloth_marks::full_size`).
    /// Two layers are two layers here before the jacket hangs on the bones, too, when `layered` does not say so yet.
    pub fn keep_size(&mut self, held: i32, slots: &[u32]) {
        if held & if layers(slots) > 1 { 2 } else { 1 } != 0 {
            self.breasts = 1.0;
        }
    }
}

/// Pieces over the chest, one for each slot.
fn layers(slots: &[u32]) -> usize {
    TOPS.iter().chain(&ONE_PIECES).filter(|s| slots.contains(s)).count()
}

/// Room for what is worn in these slots. Breasts within the game's own range fit the game's tops and stay as they are.
pub fn for_clothes(slots: &[u32], preset: Option<&BodyPreset>, refit: &GarmentRefitConfig) -> Room {
    let Some(preset) = preset.filter(|_| refit.enabled && refit.skin_room) else { return NONE };
    let any = |list: &[u32]| slots.iter().any(|s| list.contains(s) || ONE_PIECES.contains(s));
    let share = chest_fit::share(false, preset, refit);
    let layered = refit.jacket_room && share > 0.0 && layers(slots) > 1;
    let breasts = if layered { BREASTS_LAYERED } else { BREASTS };
    Room {
        breasts: if any(&TOPS) { 1.0 - (1.0 - breasts) * share } else { 1.0 },
        butt: if any(&BOTTOMS) { BUTT } else { 1.0 },
        layered,
        ..NONE
    }
}

/// An open piece straight over a bra, bikini top or swimsuit. That is not `layered`: the bones and the breasts keep the
/// shape for one layer. But the front must hang on the bones for ogc-cloth to keep it off what is below.
/// `worn` is slot and item of each piece; the bra the game itself puts below everything does not count.
pub fn open_over_bra(worn: &[(u32, u32)], preset: Option<&BodyPreset>, refit: &GarmentRefitConfig) -> bool {
    refit.enabled
        && refit.skin_room
        && refit.jacket_room
        && preset.is_some_and(|p| chest_fit::share(false, p, refit) > 0.0)
        && worn.iter().any(|w| OPEN_FRONTS.contains(&w.0))
        && worn.iter().any(|w| FIRM_SLOTS.contains(&w.0) && w.1 != GAME_BRA)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jacket_over_a_bikini_hangs_on_the_bones_without_being_two_layers() {
        let (on, big) = (GarmentRefitConfig::default(), body(2.2));
        let (bikini, jacket, hoodie, tee) = ((0xA997_270C, 1), (0xB82D_0DBA, 2), (0x70D4_BE6A, 3), (0xB717_4333, 4));
        let at = |worn: &[(u32, u32)]| open_over_bra(worn, Some(&big), &on);
        assert!(at(&[bikini, jacket]) && at(&[hoodie, bikini]) && at(&[(0x1FA3_2872, 5), jacket]));
        assert!(!at(&[jacket]) && !at(&[bikini]) && !at(&[bikini, tee]) && !at(&[(0xA997_270C, GAME_BRA), jacket]));
        assert!(!for_clothes(&[bikini.0, jacket.0], Some(&big), &on).layered);
        assert!(!open_over_bra(&[bikini, jacket], Some(&body(1.0)), &on) && !open_over_bra(&[bikini, jacket], None, &on));
        let off = GarmentRefitConfig { jacket_room: false, ..on };
        assert!(!open_over_bra(&[bikini, jacket], Some(&big), &off));
    }

    fn body(breasts: f32) -> BodyPreset {
        let mut p = BodyPreset::stock("x", body_core::BodyGender::Female);
        p.uncapped = true;
        p.set_morph("gcbreasts", breasts);
        p
    }

    #[test]
    fn only_what_is_covered_makes_room() {
        let (on, big) = (GarmentRefitConfig::default(), body(2.2));
        let (shirt, skirt, dress, shoes) = (0xB717_4333, 0xA0E3_AB7F, 0xE067_789F, 0xD7C6_BADD);
        let at = |slots: &[u32]| for_clothes(slots, Some(&big), &on);
        assert_eq!(at(&[shirt, shoes]), Room { breasts: BREASTS, butt: 1.0, layered: false, ..NONE });
        assert_eq!(at(&[skirt]), Room { breasts: 1.0, butt: BUTT, layered: false, ..NONE });
        assert_eq!(at(&[dress]), Room { breasts: BREASTS, butt: BUTT, layered: false, ..NONE });
        assert_eq!((at(&[]), at(&[shoes])), (NONE, NONE));
    }

    #[test]
    fn a_jacket_over_a_top_is_two_layers() {
        let (on, big) = (GarmentRefitConfig::default(), body(2.2));
        let (shirt, jacket, dress, shorts) = (0xB717_4333, 0xB82D_0DBA, 0xE067_789F, 0x9173_11A8);
        let at = |slots: &[u32], b: &BodyPreset, c: &GarmentRefitConfig| for_clothes(slots, Some(b), c);
        for worn in [[jacket, shirt, shorts], [shirt, shorts, jacket], [dress, jacket, shorts]] {
            assert_eq!(at(&worn, &big, &on), Room { breasts: BREASTS_LAYERED, butt: BUTT, layered: true, ..NONE });
        }
        assert!(!at(&[jacket, shorts], &big, &on).layered && !at(&[shirt, shirt], &big, &on).layered);
        assert_eq!(at(&[jacket, shirt], &body(1.0), &on), NONE, "the game's own range fits its own jackets");
        let off = GarmentRefitConfig { jacket_room: false, ..on };
        assert_eq!(at(&[jacket, shirt], &big, &off), Room { breasts: BREASTS, butt: 1.0, layered: false, ..NONE });
    }

    #[test]
    fn covered_breasts_keep_their_size_only_where_the_cloth_is_kept_off_them() {
        let (on, big) = (GarmentRefitConfig::default(), body(2.2));
        let at = |slots: &[u32], held: i32| {
            let mut room = for_clothes(slots, Some(&big), &on);
            room.keep_size(held, slots);
            room
        };
        let (dress, both) = ([0xE067_789F], [0xB82D_0DBA, 0xB717_4333, 0x9173_11A8]);
        assert_eq!([0, 1, 2, 3].map(|held| at(&dress, held).breasts), [BREASTS, 1.0, BREASTS, 1.0]);
        assert_eq!([0, 1, 2, 3].map(|held| at(&both, held).breasts), [BREASTS_LAYERED, BREASTS_LAYERED, 1.0, 1.0]);
        // A jacket still on the game's own cloth has the shape for one layer.
        let mut early = for_clothes(&both, Some(&big), &GarmentRefitConfig { jacket_room: false, ..on.clone() });
        early.keep_size(1, &both);
        assert_eq!((early.breasts, early.layered), (BREASTS, false));
        assert!(at(&both, 3).layered && at(&both, 3).butt == BUTT, "the bones and the butt stay as they were");
        assert_eq!(crate::cloth_marks::full_size(), 0, "no ogc-cloth here");
    }

    #[test]
    fn nothing_changes_within_the_games_range_or_when_switched_off() {
        let on = GarmentRefitConfig::default();
        assert_eq!(for_clothes(&[0xB717_4333], Some(&body(1.0)), &on), NONE);
        assert_eq!(for_clothes(&[0xB717_4333], None, &on), NONE);
        for off in [GarmentRefitConfig { skin_room: false, ..on.clone() }, GarmentRefitConfig { enabled: false, ..on }] {
            assert_eq!(for_clothes(&[0xE067_789F], Some(&body(2.2)), &off), NONE);
        }
    }
}
