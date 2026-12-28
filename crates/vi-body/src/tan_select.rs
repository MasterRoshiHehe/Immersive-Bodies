//! Picks which of the game's own tan line layers best draws the tan `sun_exposure` tracked, and how strong.
//!
//! One layer per zone (upper body, lower body), as vi_body's fixed tan styles already do. The layer is the
//! one whose shape (`tan_data`) fits the tan per region best, after scaling it to the right strength.

use crate::tan_data::TanLayer;

/// Hands and feet count less: their area on the model is large but they matter little to the lines.
pub(crate) const UPPER_WEIGHT: [f32; 8] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.3];
pub(crate) const LOWER_WEIGHT: [f32; 8] = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.5];
/// Below this much tan anywhere in a zone, no layer at all.
pub(crate) const MIN_LEVEL: f32 = 0.03;
/// A new layer must fit at least this much better than the one shown.
pub(crate) const SWITCH_GAIN: f32 = 0.85;

/// Best scale and error of one layer for these levels.
fn fit(levels: &[f32; 8], profile: &[f32; 8], w: &[f32; 8]) -> (f32, f32) {
    let (mut lp, mut pp) = (0.0f32, 0.0f32);
    for i in 0..8 {
        lp += w[i] * levels[i] * profile[i];
        pp += w[i] * profile[i] * profile[i];
    }
    let s = if pp > 0.0 { (lp / pp).clamp(0.0, 1.0) } else { 0.0 };
    let err = (0..8).map(|i| w[i] * (levels[i] - s * profile[i]).powi(2)).sum();
    (s, err)
}

/// (layer index, strength 0..1) for one zone, keeping `current` unless another fits clearly better.
pub(crate) fn pick(
    levels: &[f32; 8],
    layers: &[TanLayer],
    area: &[f32; 8],
    weight: &[f32; 8],
    current: Option<usize>,
) -> Option<(usize, f32)> {
    if levels.iter().copied().fold(0.0, f32::max) < MIN_LEVEL {
        return None;
    }
    let mut w = [0.0; 8];
    for i in 0..8 {
        w[i] = area[i] * weight[i];
    }
    let mut best: Option<(usize, f32, f32)> = None;
    for (i, l) in layers.iter().enumerate() {
        let (s, e) = fit(levels, &l.profile, &w);
        if best.is_none_or(|(_, _, be)| e < be) {
            best = Some((i, s, e));
        }
    }
    let (bi, bs, be) = best?;
    if let Some(ci) = current.filter(|&c| c < layers.len() && c != bi) {
        let (cs, ce) = fit(levels, &layers[ci].profile, &w);
        if be >= ce * SWITCH_GAIN - 1e-6 {
            return Some((ci, cs));
        }
    }
    Some((bi, bs))
}

/// Strength in percent as the game takes it, in steps of 5 (0 = no layer).
pub(crate) fn percent(strength: f32, max_strength: f32) -> i32 {
    let p = (strength * max_strength.clamp(0.0, 1.0) * 100.0).round() as i32;
    if p < 3 { 0 } else { ((p + 2) / 5 * 5).clamp(5, 100) }
}

/// One zone as shown: layer index and percent.
pub(crate) type Shown = Option<(usize, i32)>;

/// True when the change is worth a skin refresh (a clothing request in the game, so keep them rare).
pub(crate) fn worth_refresh(shown: Shown, want: Shown) -> bool {
    match (shown, want) {
        (None, None) => false,
        (Some(_), None) | (None, Some(_)) => true,
        (Some((a, pa)), Some((b, pb))) => a != b || (pa - pb).abs() >= 10,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tan_data::*;

    fn pick_up(l: [f32; 8]) -> Option<(usize, f32)> {
        pick(&l, UPPER_LAYERS, &UPPER_AREA, &UPPER_WEIGHT, None)
    }
    fn pick_lo(l: [f32; 8]) -> Option<(usize, f32)> {
        pick(&l, LOWER_LAYERS, &LOWER_AREA, &LOWER_WEIGHT, None)
    }

    #[test]
    fn every_layer_picks_itself() {
        for (i, l) in UPPER_LAYERS.iter().enumerate() {
            let v: Vec<f32> = l.profile.iter().map(|p| p * 0.8).collect();
            let (j, s) = pick_up(v.try_into().unwrap()).unwrap();
            assert_eq!(j, i, "upper {}", l.item);
            assert!((s - 0.8).abs() < 0.01);
        }
        for (i, l) in LOWER_LAYERS.iter().enumerate() {
            let v: Vec<f32> = l.profile.iter().map(|p| p * 0.5).collect();
            let (j, _) = pick_lo(v.try_into().unwrap()).unwrap();
            assert_eq!(j, i, "lower {}", l.item);
        }
    }

    #[test]
    fn t_shirt_and_shorts_tan_picks_sleeve_and_shorts_lines() {
        // Tan only on forearms/hands and part of the upper arms; legs below the shorts.
        let (u, _) = pick_up([0.0, 0.0, 0.0, 0.0, 0.0, 0.25, 0.6, 0.6]).unwrap();
        let p = &UPPER_LAYERS[u].profile;
        assert!(p[0] < 0.2 && p[1] < 0.1 && p[6] > 0.8, "upper picked {}", UPPER_LAYERS[u].item);
        let (l, _) = pick_lo([0.0, 0.0, 0.0, 0.2, 0.6, 0.6, 0.6, 0.3]).unwrap();
        let p = &LOWER_LAYERS[l].profile;
        assert!(p[0] == 0.0 && p[2] == 0.0 && p[6] > 0.9, "lower picked {}", LOWER_LAYERS[l].item);
    }

    #[test]
    fn nude_sunbathing_picks_full_tan() {
        let (u, s) = pick_up([0.7; 8]).unwrap();
        assert_eq!(UPPER_LAYERS[u].layer, 0xEB27_9B01);
        assert!((s - 0.7).abs() < 0.02);
        let (l, _) = pick_lo([0.7; 8]).unwrap();
        assert_eq!(LOWER_LAYERS[l].layer, 0x3167_B718);
    }

    #[test]
    fn untanned_gives_nothing_and_shown_layer_sticks() {
        assert!(pick_up([0.01; 8]).is_none());
        // Two made-up shapes; levels halfway between them: whichever is shown stays shown.
        let two = [
            TanLayer { layer: 1, item: "a", profile: [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0] },
            TanLayer { layer: 2, item: "b", profile: [1.0, 1.0, 1.0, 1.0, 0.2, 0.2, 0.2, 0.2] },
        ];
        let w = [1.0; 8];
        let mid = [0.5, 0.5, 0.5, 0.5, 0.05, 0.05, 0.05, 0.05];
        assert_eq!(pick(&mid, &two, &w, &w, Some(0)).unwrap().0, 0);
        assert_eq!(pick(&mid, &two, &w, &w, Some(1)).unwrap().0, 1);
        // A shape that fits exactly wins over the one shown.
        let exact = [0.5, 0.5, 0.5, 0.5, 0.1, 0.1, 0.1, 0.1];
        assert_eq!(pick(&exact, &two, &w, &w, Some(0)).unwrap().0, 1);
    }

    #[test]
    fn refresh_only_on_real_changes() {
        assert_eq!(percent(0.01, 1.0), 0);
        assert_eq!(percent(0.62, 1.0), 60);
        assert_eq!(percent(0.04, 1.0), 5);
        assert_eq!(percent(1.0, 0.5), 50);
        assert!(!worth_refresh(Some((3, 60)), Some((3, 65))));
        assert!(worth_refresh(Some((3, 60)), Some((3, 70))));
        assert!(worth_refresh(Some((3, 60)), Some((4, 60))));
        assert!(worth_refresh(None, Some((4, 5))));
        assert!(!worth_refresh(None, None));
    }
}
