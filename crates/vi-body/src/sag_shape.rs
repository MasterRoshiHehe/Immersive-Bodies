//! The hang the body itself takes with breast sag: the game's own Breast Height channel (`gcbreastheight`) is lowered
//! for the woman you play and her stand-in in the wardrobe, as far as the sag slider and the worn clothes' support say.
//! It moves the rig's breast bones down, so the skin, the clothes on the body-shape bones and the hand contact surface
//! all follow. `jiggle.rs` adds the turn of the breast bone toward the ground on top of it.

use std::sync::Mutex;

/// Breast Height units taken off at full sag without support. Measured on the user's preset (Breasts 2.19, Height
/// 0.75): with the 15 degree turn the breasts hang about 40 mm lower on average, against 13 mm with the turn alone.
pub const SHAPE_MAX: f32 = 1.25;
/// Breast Height the sag comes near but never reaches. Below about -0.5 the lower slope folds on large breasts (rig
/// measurement: edges bent over 90 degrees stay at or under today's count down to -0.5, and grow past it).
pub const FLOOR: f32 = -0.6;
/// How softly the sag levels out above `FLOOR`, so the Breast Height slider keeps doing something at full sag.
const SOFT: f32 = 0.15;
/// Steps the drop is rounded to, so a slider drag or a support change rewrites the rig only when it shows.
const STEP: f32 = 0.025;
/// People kept at once: the player and the wardrobe stand-in, with room for a change of character.
const KEEP: usize = 4;

static DROPS: Mutex<Vec<(usize, f32)>> = Mutex::new(Vec::new());

/// How far Breast Height goes down for a sag slider value and the clothes' support (both `0..=1`).
pub fn drop_for(sag: f32, support: f32) -> f32 {
    let d = SHAPE_MAX * sag.clamp(0.0, 1.0) * (1.0 - support.clamp(0.0, 1.0));
    if d.is_finite() { (d / STEP).round() * STEP } else { 0.0 }
}

/// Breast Height after the drop: `own - drop`, levelling out softly toward `FLOOR`, so a higher preset value always
/// gives a higher result. Never above the preset's own value; a value already below the floor is left as it is.
pub fn lowered(own: f32, drop: f32) -> f32 {
    if drop <= 0.0 || !own.is_finite() {
        return own;
    }
    let x = (own - drop - FLOOR) / SOFT;
    // Softplus, written so it cannot overflow.
    let soft = FLOOR + SOFT * (x.max(0.0) + (-x.abs()).exp().ln_1p());
    own.min(soft)
}

/// Remembers the drop for one person. `true` when it changed, so the body shape must be written again.
pub fn set(ped: usize, drop: f32) -> bool {
    let mut all = DROPS.lock().unwrap_or_else(|e| e.into_inner());
    match all.iter_mut().find(|(p, _)| *p == ped) {
        Some((_, d)) if *d == drop => false,
        Some((_, d)) => {
            *d = drop;
            true
        }
        None => {
            if all.len() >= KEEP {
                all.remove(0);
            }
            all.push((ped, drop));
            drop != 0.0
        }
    }
}

/// The drop remembered for a person, 0 for everyone else.
pub fn get(ped: usize) -> f32 {
    let all = DROPS.lock().unwrap_or_else(|e| e.into_inner());
    all.iter().find(|(p, _)| *p == ped).map_or(0.0, |(_, d)| *d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sag_lowers_breast_height_down_to_the_floor_and_support_holds_it_up() {
        assert_eq!(drop_for(0.0, 0.0), 0.0);
        assert!((drop_for(1.0, 0.0) - SHAPE_MAX).abs() < 1e-6);
        assert!((drop_for(0.5, 0.0) - 0.625).abs() < 1e-6);
        assert!((drop_for(1.0, 0.8) - 0.25).abs() < 1e-6, "a bra holds most of it");
        assert_eq!(drop_for(1.0, 1.0), 0.0);
        assert_eq!(drop_for(f32::NAN, 0.0), 0.0);
        assert!((drop_for(0.3, 0.0) - 0.375).abs() < 1e-6);
        assert!((drop_for(0.305, 0.0) - 0.375).abs() < 1e-6, "a small slider move does not rewrite the rig");
        let full = lowered(0.748, 1.25);
        assert!((-0.46..-0.42).contains(&full), "the user's preset at full sag: {full}");
        assert!((lowered(0.748, 0.625) - 0.123).abs() < 2e-3, "far above the floor the whole drop is taken");
        assert_eq!(lowered(-0.8, 0.5), -0.8, "a preset already lower is left alone");
        assert_eq!(lowered(0.3, 0.0), 0.3);
        // The Breast Height slider still works at full sag, and never jumps.
        let mut last = f32::MIN;
        for i in 0..=300 {
            let own = -1.5 + i as f32 * 0.01;
            let v = lowered(own, 1.25);
            assert!(v >= last && v <= own && v >= FLOOR.min(own) - 1e-6, "{own} -> {v}");
            assert!(v - last < 0.0101 || last == f32::MIN);
            last = v;
        }
        assert!(lowered(0.748, 1.25) - lowered(0.5, 1.25) > 0.07, "a quarter step on the slider shows");
    }

    #[test]
    fn a_changed_drop_asks_for_a_new_shape_once() {
        let ped = 0x5A6_0000;
        assert!(!set(ped, 0.0), "nothing to write for a new person without sag");
        assert!(set(ped, 0.5));
        assert!(!set(ped, 0.5));
        assert_eq!(get(ped), 0.5);
        assert!(set(ped, 0.0));
        assert_eq!(get(0x1), 0.0);
    }
}
