//! Sag as a shape of her bare skin: the upper slope lies flat against her and the breast hangs as a round, heavy bottom that
//! rests on her belly, as the user drew it. `sag.bin` says how far each place of a coarse grid goes at Sag 2 (metres in the
//! mesh as made, mirrored left/right); the bones her size sliders scale carry it further on a larger breast. From Sag 0 (as
//! made) to 2 (all of the way) it changes evenly.

use super::shape::V;

const SHAPE: [usize; 3] = [26, 40, 27];
/// Low corner and spacing of the grid, in glb axes (|x|, up, forward).
const LOW: V = [0.0, 0.11907, -0.01291];
const STEP: f32 = 0.007;
static GRID: &[u8] = include_bytes!("sag.bin");

/// How much of the grid's way a hang (Sag less what a top holds) takes, in steps of 0.01.
pub fn amount(hang: f32) -> f32 {
    let hang = if hang.is_finite() { hang.clamp(0.0, 2.0) } else { 0.0 };
    (hang * 50.0).round() / 100.0
}

fn node(i: [usize; 3]) -> V {
    let at = ((i[0] * SHAPE[1] + i[1]) * SHAPE[2] + i[2]) * 12;
    std::array::from_fn(|c| GRID.get(at + c * 4..at + c * 4 + 4).map_or(0.0, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])))
}

/// The way of a place of the mesh (game axes: x, back, up) at amount 1.
pub fn way([x, y, z]: V) -> V {
    let at = [x.abs(), z, -y];
    let g: V = std::array::from_fn(|c| (at[c] - LOW[c]) / STEP);
    if (0..3).any(|c| !(g[c] >= 0.0 && g[c] < (SHAPE[c] - 1) as f32)) {
        return [0.0; 3];
    }
    let low: [usize; 3] = std::array::from_fn(|c| g[c] as usize);
    let mut sum = [0.0f32; 3];
    for corner in 0..8usize {
        let up: [usize; 3] = std::array::from_fn(|c| (corner >> c) & 1);
        let share: f32 = (0..3).map(|c| { let f = g[c] - low[c] as f32; if up[c] == 1 { f } else { 1.0 - f } }).product();
        let n = node(std::array::from_fn(|c| low[c] + up[c]));
        (0..3).for_each(|c| sum[c] += n[c] * share);
    }
    [if x < 0.0 { -sum[0] } else { sum[0] }, -sum[2], sum[1]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sag_is_even_from_none_to_all_and_alike_on_both_sides() {
        assert_eq!(GRID.len(), SHAPE[0] * SHAPE[1] * SHAPE[2] * 12);
        assert_eq!((amount(-1.0), amount(0.0), amount(1.0), amount(2.0), amount(f32::NAN)), (0.0, 0.0, 0.5, 1.0, 0.0));
        let (a, b) = (way([0.09, -0.11, 0.2]), way([-0.09, -0.11, 0.2]));
        assert!(a[2] < -0.003, "{a:?}");
        assert_eq!([a[0], a[1], a[2]], [-b[0], b[1], b[2]]);
        assert_eq!(way([0.094, 0.1, 0.24]), [0.0; 3], "her back stays");
        assert_eq!(way([0.0, -0.1, 0.6]), [0.0; 3]);
    }

    /// `SAG_POINTS`: the places of her own mesh that sag, one "x y z" a line. Every one of them may move.
    #[test]
    fn every_place_that_sags_can_move() {
        let Ok(text) = std::env::var("SAG_POINTS").map(|p| std::fs::read_to_string(p).unwrap()) else { return };
        let (mut lost, mut stuck, mut all) = (0.0f32, 0, 0);
        for line in text.lines() {
            let v: Vec<f32> = line.split_whitespace().map(|v| v.parse().unwrap()).collect();
            let p = [v[0], v[1], v[2]];
            all += 1;
            if super::super::shape::held(p).is_none() && super::super::shape::chest(p) <= 0.01 {
                stuck += 1;
                lost = lost.max(way(p).iter().map(|v| v * v).sum::<f32>().sqrt());
            }
        }
        println!("sag places {all}, stuck {stuck}, worst {} mm", lost * 1e3);
        assert!(lost < -1.0, "PROBE places {all} stuck {stuck} worst {} mm", lost * 1e3);
    }
}
