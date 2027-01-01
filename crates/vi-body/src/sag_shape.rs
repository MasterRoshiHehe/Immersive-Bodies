//! The shape the body itself takes with breast sag and the worn clothes' support: the game's own Breast Height channel
//! (`gcbreastheight`) is lowered or raised for the woman you play and her stand-in in the wardrobe. It moves the rig's
//! breast bones, so the skin, the clothes on the body-shape bones and the hand contact surface all follow. `jiggle.rs`
//! adds the turn of the breast bone (`Hold::turn`) and holds the bounce still (`Hold::still`).
//!
//! Sag runs `-1..=2`: -1 firm like implants (high, barely moving), 0 natural, 1 the old full sag, 2 extremely saggy.
//! Support runs `0..=2`: 1 holds all the sag up (the old full support), 2 is a push-up top (lifted, held still).

use std::sync::Mutex;

/// Breast Height units taken off per unit of sag without support. Measured on the user's preset (Breasts 2.19, Height
/// 0.75): at sag 1 with the 15 degree turn the breasts hang about 40 mm lower on average, against 13 mm with the turn
/// alone.
pub const SHAPE_MAX: f32 = 1.25;
/// Breast Height the drop comes near but never reaches up to sag 1. Below about -0.5 the lower slope starts to fold on
/// large breasts (rig measurement: edges bent over 90 degrees stay at or under the turn-only count down to -0.5).
pub const FLOOR: f32 = -0.6;
/// Past sag 1 the floor goes this much further down, to the rig's own end near -1.5. Rig measurement on the user's
/// preset: sag 1.5 (about -1.0 and a 20 degree turn) hangs about 72 mm, folds over 60 degrees 11 against 6 at sag 1;
/// sag 2 (about -1.45, 25 degrees) hangs about 105 mm with 23 such folds.
const EXTREME_FLOOR: f32 = 0.9;
/// How softly the drop levels out above the floor, so the Breast Height slider keeps doing something at full sag.
const SOFT: f32 = 0.15;
/// Breast Height units added at the firm end (sag -1) or by a push-up top (support 2): about 12 mm higher on her preset.
pub const LIFT_MAX: f32 = 0.75;
/// Highest Breast Height a lift goes to; the slider alone goes further.
const CEILING: f32 = 1.5;
/// Share of the free bounce taken away at the firm end, and by a push-up top.
const FIRM_STILL: f32 = 0.6;
const PUSH_UP_STILL: f32 = 0.7;
/// Turn of the breast bone toward the ground, in units of the old full sag's 15 degrees: past sag 1 it grows to 25
/// degrees at 2; a push-up top turns it up by 5 degrees.
const EXTREME_TURN: f32 = 10.0 / 15.0;
const PUSH_UP_TURN: f32 = 5.0 / 15.0;
/// Steps the height is rounded to, so a slider drag or a support change rewrites the rig only when it shows.
const STEP: f32 = 0.025;
/// People kept at once: the player and the wardrobe stand-in, with room for a change of character.
const KEEP: usize = 4;

/// What breast sag and the worn clothes' support do together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    /// Change of Breast Height (down below 0), in steps of `STEP`.
    pub height: f32,
    /// Breast Height a drop levels out toward.
    pub floor: f32,
    /// Turn of the breast bone toward the ground, in units of 15 degrees (up below 0).
    pub turn: f32,
    /// Share of the free bounce taken away, `0..1`; the spring is stiffer by as much.
    pub still: f32,
    /// Sag less what the top holds, for the shape of her skin (`top_press::sag`).
    pub hang: f32,
}

/// Sag and support as the files hold them (out of range values are brought into range).
pub fn hold(sag: f32, support: f32) -> Hold {
    let sag = if sag.is_finite() { sag.clamp(-1.0, 2.0) } else { 0.0 };
    let support = if support.is_finite() { support.clamp(0.0, 2.0) } else { 0.0 };
    let hang = sag.max(0.0) * (1.0 - support.min(1.0));
    let firm = (-sag).max(0.0);
    let push = (support - 1.0).max(0.0);
    let past = (hang - 1.0).max(0.0);
    let lift = LIFT_MAX * (1.0 - (1.0 - firm) * (1.0 - push));
    let height = ((lift - SHAPE_MAX * hang) / STEP).round() * STEP;
    Hold {
        hang,
        height: if height.abs() < STEP * 0.5 { 0.0 } else { height },
        floor: FLOOR - EXTREME_FLOOR * past,
        turn: hang.min(1.0) + EXTREME_TURN * past - PUSH_UP_TURN * push,
        still: 1.0 - (1.0 - FIRM_STILL * firm) * (1.0 - PUSH_UP_STILL * push),
    }
}

/// Breast Height after the change. Down: by `-height`, levelling out softly toward `floor`, so a higher preset value
/// always gives a higher result, never above the preset's own value, and a value already below the floor is not
/// lowered. Up: by `height`, never past the rig's end.
pub fn lowered(own: f32, height: f32, floor: f32) -> f32 {
    if !own.is_finite() || height == 0.0 {
        return own;
    }
    if height > 0.0 {
        return (own + height).min(CEILING.max(own));
    }
    let x = (own + height - floor) / SOFT;
    // Softplus, written so it cannot overflow.
    let soft = floor + SOFT * (x.max(0.0) + (-x.abs()).exp().ln_1p());
    own.min(soft)
}

static HANGS: Mutex<Vec<(usize, f32)>> = Mutex::new(Vec::new());

/// The hang last set for a person.
pub fn hang(ped: usize) -> f32 {
    HANGS.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(p, _)| *p == ped).map_or(0.0, |h| h.1)
}

static HEIGHTS: Mutex<Vec<(usize, f32, f32)>> = Mutex::new(Vec::new());

/// Remembers the Breast Height change for one person. `true` when it changed, so the body shape must be written again.
pub fn set(ped: usize, hold: Hold) -> bool {
    let (height, floor) = (hold.height, hold.floor);
    {
        let mut hangs = HANGS.lock().unwrap_or_else(|e| e.into_inner());
        hangs.retain(|(p, _)| *p != ped);
        if hangs.len() >= KEEP {
            hangs.remove(0);
        }
        hangs.push((ped, hold.hang));
    }
    let mut all = HEIGHTS.lock().unwrap_or_else(|e| e.into_inner());
    match all.iter_mut().find(|(p, ..)| *p == ped) {
        Some((_, h, f)) if *h == height && *f == floor => false,
        Some((_, h, f)) => {
            let shows = *h != height || height < 0.0;
            (*h, *f) = (height, floor);
            shows
        }
        None => {
            if all.len() >= KEEP {
                all.remove(0);
            }
            all.push((ped, height, floor));
            height != 0.0
        }
    }
}

/// The Breast Height change and floor remembered for a person; none for everyone else.
pub fn get(ped: usize) -> (f32, f32) {
    let all = HEIGHTS.lock().unwrap_or_else(|e| e.into_inner());
    all.iter().find(|(p, ..)| *p == ped).map_or((0.0, FLOOR), |&(_, h, f)| (h, f))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn old_values_keep_their_meaning() {
        assert_eq!(hold(0.0, 0.0), Hold { height: 0.0, floor: FLOOR, turn: 0.0, still: 0.0, hang: 0.0 });
        let full = hold(1.0, 0.0);
        assert!(close(full.height, -1.25) && close(full.floor, FLOOR) && close(full.turn, 1.0) && full.still == 0.0);
        let half = hold(0.5, 0.0);
        assert!(close(half.height, -0.625) && close(half.turn, 0.5));
        assert!(close(hold(1.0, 0.8).height, -0.25), "a bra holds most of it");
        assert!(close(hold(1.0, 0.8).turn, 0.2));
        assert_eq!(hold(1.0, 1.0), Hold { height: 0.0, floor: FLOOR, turn: 0.0, still: 0.0, hang: 0.0 });
        assert!(close(hold(0.305, 0.0).height, -0.375), "a small slider move does not rewrite the rig");
        assert_eq!(hold(f32::NAN, f32::NAN), hold(0.0, 0.0));
    }

    #[test]
    fn the_ends_go_firm_extreme_and_push_up() {
        let firm = hold(-1.0, 0.0);
        assert!(close(firm.height, LIFT_MAX) && firm.turn == 0.0 && close(firm.still, FIRM_STILL));
        let extreme = hold(2.0, 0.0);
        assert!(close(extreme.height, -2.5) && close(extreme.floor, -1.5) && close(extreme.turn, 1.0 + 10.0 / 15.0));
        assert!(close(hold(2.0, 0.5).height, -1.25), "support takes the extreme sag back to the old full one");
        let push = hold(1.0, 2.0);
        assert!(close(push.height, LIFT_MAX) && close(push.turn, -5.0 / 15.0) && close(push.still, PUSH_UP_STILL));
        let both = hold(-1.0, 2.0);
        assert!(close(both.height, LIFT_MAX) && both.still > PUSH_UP_STILL && both.still < 1.0);
        assert_eq!(hold(5.0, 9.0), hold(2.0, 2.0), "brought into range");
    }

    #[test]
    fn breast_height_moves_softly_to_the_floor_and_the_slider_still_works() {
        let full = lowered(0.748, -1.25, FLOOR);
        assert!((-0.46..-0.42).contains(&full), "the user's preset at full sag: {full}");
        assert!((lowered(0.748, -0.625, FLOOR) - 0.123).abs() < 2e-3, "far above the floor the whole drop is taken");
        let extreme = lowered(0.748, -2.5, -1.5);
        assert!((-1.5..-1.35).contains(&extreme), "{extreme}");
        assert_eq!(lowered(-0.8, -0.5, FLOOR), -0.8, "a preset already lower is left alone");
        assert_eq!(lowered(0.3, 0.0, FLOOR), 0.3);
        assert!(close(lowered(0.748, 0.75, FLOOR), 1.498));
        assert_eq!(lowered(1.2, 0.75, FLOOR), 1.5, "a lift ends there");
        assert_eq!(lowered(2.0, 0.75, FLOOR), 2.0, "a slider past it stays what it is");
        let mut last = f32::MIN;
        for i in 0..=300 {
            let own = -1.5 + i as f32 * 0.01;
            let v = lowered(own, -1.25, FLOOR);
            assert!(v >= last && v <= own && v >= FLOOR.min(own) - 1e-6, "{own} -> {v}");
            assert!(last == f32::MIN || v - last < 0.0101);
            last = v;
        }
        assert!(lowered(0.748, -1.25, FLOOR) - lowered(0.5, -1.25, FLOOR) > 0.07, "a quarter step on the slider shows");
    }

    #[test]
    fn a_changed_height_asks_for_a_new_shape_once() {
        let ped = 0x5A6_0000;
        assert!(!set(ped, hold(0.0, 0.0)), "nothing to write for a new person without sag");
        assert!(set(ped, hold(0.5, 0.0)));
        assert!(!set(ped, hold(0.5, 0.0)));
        assert!(close(get(ped).0, -0.625));
        assert!(set(ped, hold(2.0, 0.0)));
        assert!(close(get(ped).1, -1.5));
        assert!(set(ped, hold(0.0, 0.0)));
        assert_eq!(get(0x1), (0.0, FLOOR));
    }
}
