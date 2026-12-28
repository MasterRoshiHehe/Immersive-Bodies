//! How much sun each part of the played lead's skin has had (dynamic tan lines).
//!
//! Pure model, no game calls: `tan.rs` feeds it the sun (game hour, outside or not, car, rain) and
//! what she wears. How the result is drawn is `tan_select.rs`'s job, so exact lines from her real
//! clothes can reuse this model later.
//!
//! Regions 0..8 are the upper body (`tan_data::UPPER_REGIONS`), 8..16 the lower body.

pub(crate) const REGIONS: usize = 16;

// Clothing categories (joaat of the category name, as `WornPiece::slot` gives them).
const SHIRTS: u32 = 0x1B3E_549C;
const TSHIRTS: u32 = 0xB717_4333;
const TANKTOPS: u32 = 0x3F50_F104;
const HOODIES: u32 = 0x70D4_BE6A;
const JACKETS: u32 = 0xB82D_0DBA;
const GILETS: u32 = 0xAC64_1C9A;
const SWEATSHIRTS: u32 = 0x690F_FEE0;
const OUTERWEAR: u32 = 0x96B7_9275;
const DRESS: u32 = 0xE067_789F;
const DRESSES: u32 = 0xA292_6F9B;
const FULLBODY: u32 = 0xAC82_AD6B;
const JUMPSUITS: u32 = 0x8024_7D56;
const OVERALLS: u32 = 0xA90A_E93C;
const ROMPERS: u32 = 0xBCFE_AD6C;
const BODYSUITS: u32 = 0xF2A8_5059;
const COATS: u32 = 0xE06D_30CE;
const VESTS: u32 = 0x485E_E834;
const SWEATERS: u32 = 0x1F46_FAEE;
const PANTS: u32 = 0x1D4C_528A;
const SHORTS: u32 = 0x9173_11A8;
const SKIRTS: u32 = 0xA0E3_AB7F;
const SHOES: u32 = 0xD7C6_BADD;
const BOOTS: u32 = 0x777E_C6EF;
const SOCKS: u32 = 0x7B42_0F92;
const BRAS: u32 = 0xA997_270C;
const BASETOPS: u32 = 0x3459_6CE1;
const LINGERIE: u32 = 0xB26E_035D;
const SWIMSUIT: u32 = 0x1FA3_2872;
const UNDIES: u32 = 0x768B_C00A;
const BASEBOTTOMS: u32 = 0x4E34_7DC1;
const GLOVES: u32 = 0xEABE_0032;
const CYCLING: u32 = 0xF6D4_976D;
const COSTUME: u32 = 0x596D_BAB8;
const LEGGINGS: u32 = 0xF408_B0AA;

//                         chest belly shou  ubak  lbak  uarm  farm  hand | groin hips butt  thiU  thiL  knee  calf  feet
const C_TSHIRT: [f32; 16] = [1.0, 1.0, 1.0, 1.0, 1.0, 0.6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const C_SHIRT: [f32; 16] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.7, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const C_TANK: [f32; 16] = [1.0, 1.0, 0.4, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const C_SLEEVED: [f32; 16] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.9, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const C_VEST: [f32; 16] = [1.0, 1.0, 0.5, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const C_DRESS: [f32; 16] = [1.0, 1.0, 0.3, 0.8, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.8, 0.3, 0.0, 0.0, 0.0];
const C_FULL: [f32; 16] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.9, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0];
const C_ROMPER: [f32; 16] = [1.0, 1.0, 0.4, 0.9, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.6, 0.0, 0.0, 0.0, 0.0];
const C_BODYSUIT: [f32; 16] = [1.0, 1.0, 0.4, 0.8, 1.0, 0.0, 0.0, 0.0, 1.0, 0.7, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0];
const C_PANTS: [f32; 16] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0];
const C_SHORTS: [f32; 16] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.7, 0.0, 0.0, 0.0, 0.0];
const C_SKIRT: [f32; 16] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.6, 0.2, 0.0, 0.0, 0.0];
const C_SHOES: [f32; 16] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.8];
const C_BOOTS: [f32; 16] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.2, 0.6, 1.0];
const C_SOCKS: [f32; 16] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.2, 1.0];
const C_BRA: [f32; 16] = [0.6, 0.0, 0.0, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const C_CROP: [f32; 16] = [1.0, 0.3, 0.3, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
const C_SWIMSUIT: [f32; 16] = [0.6, 0.8, 0.0, 0.3, 0.6, 0.0, 0.0, 0.0, 1.0, 0.6, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0];
const C_UNDIES: [f32; 16] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.3, 0.7, 0.0, 0.0, 0.0, 0.0, 0.0];
const C_GLOVES: [f32; 16] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

/// What one clothing category covers, per region (0 = bare, 1 = fully covered). `None`: nothing on the body
/// (hats, glasses, jewellery, bags, body and hair pieces).
pub(crate) fn category_cover(slot: u32) -> Option<&'static [f32; 16]> {
    Some(match slot {
        TSHIRTS => &C_TSHIRT,
        SHIRTS => &C_SHIRT,
        TANKTOPS => &C_TANK,
        HOODIES | JACKETS | SWEATSHIRTS | SWEATERS | COATS | OUTERWEAR => &C_SLEEVED,
        VESTS | GILETS => &C_VEST,
        DRESS | DRESSES => &C_DRESS,
        FULLBODY | JUMPSUITS | OVERALLS | COSTUME => &C_FULL,
        ROMPERS => &C_ROMPER,
        BODYSUITS => &C_BODYSUIT,
        PANTS | LEGGINGS => &C_PANTS,
        SHORTS | CYCLING => &C_SHORTS,
        SKIRTS => &C_SKIRT,
        SHOES => &C_SHOES,
        BOOTS => &C_BOOTS,
        SOCKS => &C_SOCKS,
        BRAS | LINGERIE => &C_BRA,
        BASETOPS => &C_CROP,
        SWIMSUIT => &C_SWIMSUIT,
        UNDIES | BASEBOTTOMS => &C_UNDIES,
        GLOVES => &C_GLOVES,
        _ => return None,
    })
}

/// Coverage of everything worn: per region the most any one piece covers.
pub(crate) fn coverage(slots: impl IntoIterator<Item = u32>) -> [f32; REGIONS] {
    let mut c = [0.0f32; REGIONS];
    for s in slots {
        if let Some(p) = category_cover(s) {
            for (a, b) in c.iter_mut().zip(p) {
                *a = a.max(*b);
            }
        }
    }
    c
}

/// What the game says about where she is, read on the script thread.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct SunSample {
    /// Game clock, seconds since 1970.
    pub(crate) clock: i64,
    /// Game hour of day, 0.0..24.0.
    pub(crate) hour: f32,
    pub(crate) outside: bool,
    pub(crate) in_vehicle: bool,
    pub(crate) on_bike: bool,
    /// 0..1.
    pub(crate) rain: f32,
}

/// Daylight strength by game hour: 0 at night, 1 at 13:00, sunrise 06:30, sunset 19:30.
pub(crate) fn daylight(hour: f32) -> f32 {
    let h = hour.rem_euclid(24.0);
    let x = (h - 6.5) / 13.0;
    if !(0.0..=1.0).contains(&x) {
        return 0.0;
    }
    (std::f32::consts::PI * x).sin().max(0.0).powf(1.3)
}

/// Sun on her skin, 0..1.
pub(crate) fn sun_strength(s: &SunSample) -> f32 {
    if !s.outside {
        return 0.0;
    }
    let mut v = daylight(s.hour);
    if s.in_vehicle && !s.on_bike {
        v *= 0.25;
    }
    v * (1.0 - 0.6 * s.rain.clamp(0.0, 1.0))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Settings {
    /// Multiplies how fast she tans.
    pub(crate) speed: f32,
    /// Game days for a tan to fade to half.
    pub(crate) fade_days: f32,
    /// Game hours in full sun to get about two thirds of the full tan.
    pub(crate) tan_hours: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { speed: 1.0, fade_days: 4.0, tan_hours: 6.0 }
    }
}

/// Longest stretch of game time one step may count as sun (a skip in time, like sleeping, only fades).
pub(crate) const MAX_SUN_STEP_S: f64 = 120.0;

/// Moves the tan on by `dt_game_s` game seconds of `sun` with `cover` worn (share of each region covered).
pub(crate) fn step(levels: &mut [f32; REGIONS], dt_game_s: f64, sun: f32, cover: &[f32; REGIONS], cfg: &Settings) {
    if !(dt_game_s > 0.0) {
        return;
    }
    let fade_s = (cfg.fade_days.max(0.05) as f64) * 86_400.0;
    let keep = (-std::f64::consts::LN_2 * dt_game_s / fade_s).exp() as f32;
    let tau = (cfg.tan_hours.max(0.1) as f64) * 3_600.0;
    let sun_dt = dt_game_s.min(MAX_SUN_STEP_S);
    // Cover is the share of the region's skin under clothes: the region's mean tan heads for the bare
    // share (a shorts hem over half the thigh leaves at most half its tan), never down by sun.
    let e = (sun.clamp(0.0, 1.0) * cfg.speed.max(0.0)) as f64;
    let gain = (1.0 - (-e * sun_dt / tau).exp()) as f32;
    for (l, c) in levels.iter_mut().zip(cover) {
        let target = 1.0 - c.clamp(0.0, 1.0);
        let mut v = *l * keep;
        if v < target {
            v += (target - v) * gain;
        }
        *l = v.clamp(0.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noon_outside() -> SunSample {
        SunSample { clock: 0, hour: 13.0, outside: true, in_vehicle: false, on_bike: false, rain: 0.0 }
    }

    #[test]
    fn no_sun_at_night_or_inside() {
        assert_eq!(daylight(2.0), 0.0);
        assert_eq!(daylight(21.0), 0.0);
        assert!((daylight(13.0) - 1.0).abs() < 1e-4);
        assert_eq!(sun_strength(&SunSample { outside: false, ..noon_outside() }), 0.0);
        let car = sun_strength(&SunSample { in_vehicle: true, ..noon_outside() });
        let bike = sun_strength(&SunSample { in_vehicle: true, on_bike: true, ..noon_outside() });
        assert!(car < 0.3 && (bike - 1.0).abs() < 1e-4);
        assert!(sun_strength(&SunSample { rain: 1.0, ..noon_outside() }) < 0.5);
    }

    #[test]
    fn covered_skin_stays_light() {
        let cover = coverage([TSHIRTS, SHORTS]);
        let mut l = [0.0; REGIONS];
        let cfg = Settings::default();
        for _ in 0..(6 * 3600 / 30) {
            step(&mut l, 30.0, 1.0, &cover, &cfg);
        }
        assert!(l[0] < 0.01, "chest under the t-shirt {}", l[0]);
        assert!(l[6] > 0.55 && l[6] < 0.7, "bare forearms after 6 h full sun {}", l[6]);
        assert!(l[8] < 0.01, "groin under shorts");
        assert!(l[14] > 0.55, "calves");
        assert!(l[5] > 0.1 && l[5] < l[6], "half covered upper arms {}", l[5]);
    }

    #[test]
    fn tan_fades_to_half_in_fade_days_and_sleep_gives_no_sun() {
        let mut l = [0.8; REGIONS];
        let cfg = Settings::default();
        // One long jump of four game days at full sun counts as at most MAX_SUN_STEP_S of sun.
        step(&mut l, 4.0 * 86_400.0, 1.0, &[1.0; REGIONS], &cfg);
        assert!((l[0] - 0.4).abs() < 1e-3, "{}", l[0]);
        let mut m = [0.0; REGIONS];
        step(&mut m, 8.0 * 3600.0, 1.0, &[0.0; REGIONS], &cfg);
        assert!(m[0] < 0.01, "8 h skipped counts as 2 min of sun: {}", m[0]);
    }

    #[test]
    fn layers_take_the_most_covering_piece() {
        let c = coverage([BRAS, SHIRTS, 0x1234_5678]);
        assert_eq!(c[0], 1.0);
        assert_eq!(c[6], 0.7);
        assert_eq!(c[8], 0.0);
        assert_eq!(coverage([]), [0.0; REGIONS]);
    }
}
