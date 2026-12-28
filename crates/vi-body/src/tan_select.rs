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
#[cfg(test)]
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

/// Single-zone picker, kept for tests (the live picker is `pick_pair`).
#[cfg(test)]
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

/// How much tan drawn at the waist that she does not have there (or the other way round) costs, against the area-weighted
/// fit error of a zone.
pub(crate) const WAIST_WEIGHT: f32 = 1.0;

/// Sums for one zone's fit: s = strength, error(s) = a s^2 - 2 b s + c.
fn sums(levels: &[f32; 8], profile: &[f32; 8], w: &[f32; 8]) -> (f32, f32, f32) {
    let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
    for i in 0..8 {
        a += w[i] * profile[i] * profile[i];
        b += w[i] * levels[i] * profile[i];
        c += w[i] * levels[i] * levels[i];
    }
    (a, b, c)
}

/// Whether the tan of these two layers meets without a line: neither has any at the waist, or both have it all the way
/// round. In the second case they need the same strength.
pub(crate) fn meets(up: Option<&TanLayer>, lo: Option<&TanLayer>) -> bool {
    up.is_some_and(|l| l.waist) == lo.is_some_and(|l| l.waist)
}

/// Strengths for one upper and one lower layer (`None` = no layer) and the total cost; `None` when they would show a line
/// at the waist.
fn fit_pair(
    up: (&[f32; 8], Option<&TanLayer>, &[f32; 8]),
    lo: (&[f32; 8], Option<&TanLayer>, &[f32; 8]),
) -> Option<(f32, f32, f32)> {
    const ZERO: [f32; 8] = [0.0; 8];
    if !meets(up.1, lo.1) {
        return None;
    }
    let (au, bu, cu) = sums(up.0, up.1.map_or(&ZERO, |l| &l.profile), up.2);
    let (al, bl, cl) = sums(lo.0, lo.1.map_or(&ZERO, |l| &l.profile), lo.2);
    // The tan tracked next to the waist. Front: belly (upper 1) with groin and hips (lower 0, 1); back: lower back
    // (upper 4) with butt (lower 2).
    let t = [(up.0[1] + 0.5 * (lo.0[0] + lo.0[1])) * 0.5, (up.0[4] + lo.0[2]) * 0.5];
    let (tt, w) = (t[0] * t[0] + t[1] * t[1], WAIST_WEIGHT);
    let best = |a: f32, b: f32| if a > 0.0 { (b / a).clamp(0.0, 1.0) } else { 0.0 };
    let error = |a: f32, b: f32, s: f32| a * s * s - 2.0 * b * s;
    let (su, sl, e) = if up.1.is_some_and(|l| l.waist) {
        let (a, b) = (au + al + 2.0 * w, bu + bl + w * (t[0] + t[1]));
        let s = best(a, b);
        (s, s, error(a, b, s))
    } else {
        let (su, sl) = (best(au, bu), best(al, bl));
        (su, sl, error(au, bu, su) + error(al, bl, sl))
    };
    Some((su, sl, (e + cu + cl + w * tt).max(0.0)))
}

/// (layer, strength) for the upper and the lower zone together, so their tan meets evenly at the waist.
/// Keeps the pair shown unless another pair costs clearly less.
pub(crate) fn pick_pair(
    up: (&[f32; 8], &[TanLayer], &[f32; 8], &[f32; 8]),
    lo: (&[f32; 8], &[TanLayer], &[f32; 8], &[f32; 8]),
    current: (Option<usize>, Option<usize>),
) -> (Option<(usize, f32)>, Option<(usize, f32)>) {
    let weights = |area: &[f32; 8], weight: &[f32; 8]| {
        let mut w = [0.0; 8];
        for i in 0..8 {
            w[i] = area[i] * weight[i];
        }
        w
    };
    let (wu, wl) = (weights(up.2, up.3), weights(lo.2, lo.3));
    let max = |v: &[f32; 8]| v.iter().copied().fold(0.0, f32::max);
    let cand = |levels: &[f32; 8], n: usize| -> Vec<Option<usize>> {
        let mut c = vec![None];
        if max(levels) >= MIN_LEVEL {
            c.extend((0..n).map(Some));
        }
        c
    };
    let eval = |u: Option<usize>, l: Option<usize>| {
        fit_pair((up.0, u.map(|i| &up.1[i]), &wu), (lo.0, l.map(|i| &lo.1[i]), &wl))
    };
    let mut best: Option<(Option<usize>, Option<usize>, f32, f32, f32)> = None;
    for u in cand(up.0, up.1.len()) {
        for l in cand(lo.0, lo.1.len()) {
            let Some((su, sl, e)) = eval(u, l) else { continue };
            if best.is_none_or(|b| e < b.4) {
                best = Some((u, l, su, sl, e));
            }
        }
    }
    let Some((mut bu, mut bl, mut su, mut sl, be)) = best else { return (None, None) };
    let cur_ok = |c: Option<usize>, n: usize, levels: &[f32; 8]| c.is_none_or(|i| i < n && max(levels) >= MIN_LEVEL);
    if (current.0, current.1) != (bu, bl) && cur_ok(current.0, up.1.len(), up.0) && cur_ok(current.1, lo.1.len(), lo.0) {
        if let Some((cu, cl, ce)) = eval(current.0, current.1)
            && be >= ce * SWITCH_GAIN - 1e-6
        {
            (bu, bl, su, sl) = (current.0, current.1, cu, cl);
        }
    }
    (bu.map(|i| (i, su)), bl.map(|i| (i, sl)))
}

/// Whether what is shown on both halves meets without a line at the waist.
pub(crate) fn even(up: Shown, lo: Shown, uppers: &[TanLayer], lowers: &[TanLayer]) -> bool {
    let (u, l) = (up.map(|(i, _)| &uppers[i]), lo.map(|(i, _)| &lowers[i]));
    meets(u, l) && (!u.is_some_and(|l| l.waist) || up.map(|z| z.1) == lo.map(|z| z.1))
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
            TanLayer { layer: 1, item: "a", profile: [1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0], waist: false, neck: 0.0 },
            TanLayer { layer: 2, item: "b", profile: [1.0, 1.0, 1.0, 1.0, 0.2, 0.2, 0.2, 0.2], waist: false, neck: 0.0 },
        ];
        let w = [1.0; 8];
        let mid = [0.5, 0.5, 0.5, 0.5, 0.05, 0.05, 0.05, 0.05];
        assert_eq!(pick(&mid, &two, &w, &w, Some(0)).unwrap().0, 0);
        assert_eq!(pick(&mid, &two, &w, &w, Some(1)).unwrap().0, 1);
        // A shape that fits exactly wins over the one shown.
        let exact = [0.5, 0.5, 0.5, 0.5, 0.1, 0.1, 0.1, 0.1];
        assert_eq!(pick(&exact, &two, &w, &w, Some(0)).unwrap().0, 1);
    }

    fn pair(u: [f32; 8], l: [f32; 8], cur: (Option<usize>, Option<usize>)) -> (Option<(usize, f32)>, Option<(usize, f32)>) {
        pick_pair((&u, UPPER_LAYERS, &UPPER_AREA, &UPPER_WEIGHT), (&l, LOWER_LAYERS, &LOWER_AREA, &LOWER_WEIGHT), cur)
    }

    /// Tan left on each side of the waist seam (front and back) as drawn.
    fn seam_gap(p: (Option<(usize, f32)>, Option<(usize, f32)>)) -> f32 {
        let e = |z: Option<(usize, f32)>, layers: &[TanLayer]| z.map_or(0.0, |(i, s)| if layers[i].waist { s } else { 0.0 });
        (e(p.0, UPPER_LAYERS) - e(p.1, LOWER_LAYERS)).abs()
    }

    #[test]
    fn the_waist_seam_stays_even() {
        // Levels from the user's 19:40 UTC run (t-shirt / shorts outside, a car ride): the old picker drew upper
        // 6A8019C0 (nothing at the seam) with lower E7DE2406 at 30% (tan at the seam): a line at the waist.
        let u = [0.052, 0.026, 0.131, 0.091, 0.052, 0.250, 0.427, 0.428];
        let l = [0.0, 0.052, 0.026, 0.219, 0.428, 0.428, 0.343, 0.0004];
        let p = pair(u, l, (None, None));
        assert!(seam_gap(p) < 1e-6, "{p:?} gap {}", seam_gap(p));
        let lo = &LOWER_LAYERS[p.1.unwrap().0];
        assert!(lo.profile[0] == 0.0 && lo.profile[6] > 0.9, "shorts line below: {} {p:?} up {}", lo.item, UPPER_LAYERS[p.0.unwrap().0].item);
        // Even when the old pair is the one shown, it is left for an even one.
        let old_u = UPPER_LAYERS.iter().position(|x| x.layer == 0x6A80_19C0).unwrap();
        let old_l = LOWER_LAYERS.iter().position(|x| x.layer == 0xE7DE_2406).unwrap();
        let q = pair(u, l, (Some(old_u), Some(old_l)));
        assert!(seam_gap(q) < 1e-6, "{q:?}");
        // Sunbathing nude: full tan both halves, about the same strength, seam even.
        let r = pair([0.7; 8], [0.5; 8], (None, None));
        assert!(seam_gap(r) < 1e-6, "{r:?} gap {}", seam_gap(r));
        // Every single-zone test case still gives a seam no worse than 0.1 when paired.
        for lv in [0.2f32, 0.5, 0.9] {
            for (ul, ll) in [(&UPPER_LAYERS[0], &LOWER_LAYERS[1]), (&UPPER_LAYERS[8], &LOWER_LAYERS[3])] {
                let p = pair(ul.profile.map(|x| x * lv), ll.profile.map(|x| x * lv), (None, None));
                assert!(seam_gap(p) < 1e-6, "{} {} {lv}: {p:?}", ul.item, ll.item);
            }
        }
    }

    #[test]
    fn no_line_at_the_waist_whatever_she_wore_in_the_sun() {
        // Each half as tanned as any layer makes it, at any strength, also with the other half bare or an uneven pair shown.
        for ul in UPPER_LAYERS {
            for ll in LOWER_LAYERS {
                for (a, b) in [(0.9, 0.9), (0.5, 0.75), (0.8, 0.1), (0.0, 0.6), (0.6, 0.0)] {
                    for cur in [(None, None), (Some(8), Some(0)), (Some(0), Some(2))] {
                        let p = pair(ul.profile.map(|x| x * a), ll.profile.map(|x| x * b), cur);
                        assert!(seam_gap(p) < 1e-6, "{} {a} {} {b}: {p:?}", ul.item, ll.item);
                    }
                }
            }
        }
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
