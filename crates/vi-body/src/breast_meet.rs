//! Breasts that meet in their swing (user 2026-12-26 19:04): they stop each other, press flat against each other and
//! part softly. The contact is part of the spring: both breasts feel it in the same steps, with what they weigh, so a
//! harder swing pushes the other one along. The press is shown through the breast bones: a short squash of
//! `SEC_*_Full_Breast` across, given to the other two ways so the volume stays, only while they are into each other.
//! Her skin itself is written by Top Press alone (agreed with it 2026-12-26 20:02).
//!
//! Only the skin that faces the other breast counts (`breast_inner`), skinned as the bones are, with Top Press's way
//! where it moved her skin. Skin that already touches at rest (the game's own cleavage, Top Press's wall under a top)
//! is the start: only what the swing brings further together presses.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::bones::Quat;
use crate::breast_inner::{INNER_LEFT, INNER_MADE_LEFT, INNER_MADE_RIGHT, INNER_RIGHT};
use crate::hand_contact::{Frame, skin};
use crate::rva::Vec3;
use crate::soft_points::SkinPoint;
use crate::top_press::data::{TO_PARENT_L, TO_PARENT_R};

/// The inner skin of the left and the right breast.
pub(crate) const INNER: [&[SkinPoint]; 2] = [&INNER_LEFT, &INNER_RIGHT];
const MAX_INNER: usize = 16;
/// Pairs of points (one of each side) that face each other.
const PAIRS: usize = 24;
/// Points of the two sides this far apart across the way between them (m, at the game's size; with the bones' size)
/// can meet. Further across they would need to come closer than they can.
const ACROSS: f32 = 0.017;
/// How round the skin is there (m, at the game's size): points beside each other across need to come this much closer
/// before they meet, so a pair comes in smoothly as the breasts move.
const ROUND: f32 = 0.05;
/// Pull of the contact, times the breast spring's own (as the bone travels), at 100% weight. Firm enough that they stop
/// each other within a few centimetres of bone travel, soft enough that they do not bounce off like balls.
const STIFF: f32 = 3.0;
/// Damping of the contact: share of what stops two equal breasts without a rebound.
const DAMP: f32 = 0.7;
/// Inner skin moved by a squash of the breast bone (m per share of squash, per unit of bone size). Measured on her mesh
/// at the user's sliders (17:58 clip report, bone size 2.4): 10% squash moves it 3.1 mm.
const SQUASH_REACH: f32 = 0.013;
/// The bone moves outward by this much (m per share of squash, per unit of bone size), so her outer side stays where
/// it is (measured on the same pose: within 0.5 mm at 10%).
const SQUASH_SHIFT: f32 = 0.0008;
/// Most squash of a breast bone across.
const MOST_SQUASH: f32 = 0.3;
/// Share of what the squash takes off across that goes into the other two ways: all of it (the bone's volume is kept;
/// her mesh: +1% at 10%). Under clothes it is less, the cloth leaves little room (ogc-cloth: about 6 mm at Top Size 50%).
const GROW: f32 = 1.0;
const GROW_COVERED: f32 = 0.3;
/// The press comes on within about this time (s) and goes in this: tissue gives way at once and fills out slowly.
const PRESS_IN_S: f32 = 0.015;
const PRESS_OUT_S: f32 = 0.06;
/// Below this (m) nothing is pressed.
const NOTHING: f32 = 1e-5;

/// One point of each side that face each other: how far apart they are (along the way between the breasts, less what
/// being beside each other across adds), and the share of each that swings with its breast.
#[derive(Clone, Copy, Default)]
struct Pair {
    gap: f32,
    follow: [f32; 2],
}

/// The inner skin of both breasts for one pose, before anything swings.
#[derive(Clone, Copy)]
pub(crate) struct Meet {
    /// From the left breast to the right one.
    pub(crate) n: Vec3,
    pairs: [Pair; PAIRS],
    count: usize,
    /// Size of each breast bone (mean of its three sizes).
    size: [f32; 2],
}

/// The skin of one breast: where each point is and the share that swings with the breast.
type Inner = ([Vec3; MAX_INNER], [f32; MAX_INNER], usize);

impl Meet {
    /// `bone`: the skin bones before anything swings, `moves[side]`: the bones that swing with that breast,
    /// `targets`: where each breast bone belongs, `top`: the turn of each breast bone's parent (Top Press's way at each
    /// point is in its axes). `None` when a side's skin is not known or the breasts cannot meet (far apart).
    pub(crate) fn new(
        inner: [&[SkinPoint]; 2],
        bone: impl Fn(u8) -> Option<Frame>,
        moves: [&dyn Fn(u8) -> bool; 2],
        targets: [Vec3; 2],
        top: [Quat; 2],
        size: [f32; 2],
    ) -> Option<Meet> {
        let n = targets[1].sub(targets[0]);
        if !(n.len() > 1e-4) {
            return None;
        }
        let n = n.normalize();
        let sides: [Option<Inner>; 2] = std::array::from_fn(|side| {
            let mut out: Inner = ([Vec3::ZERO; MAX_INNER], [0.0; MAX_INNER], 0);
            for (k, point) in inner[side].iter().take(MAX_INNER).enumerate() {
                let Some((p, _, s, follow)) = skin(point, &bone, moves[side]) else { continue };
                let w = top_way(side, k);
                let p = if w.len() > 0.0 { p.add(top[side].rotate_vec(w).scale(s.clamp(0.5, 3.0))) } else { p };
                out.0[out.2] = p;
                out.1[out.2] = follow;
                out.2 += 1;
            }
            (out.2 * 2 >= inner[side].len().min(MAX_INNER) && out.2 > 0).then_some(out)
        });
        let [Some(l), Some(r)] = sides else { return None };
        let mut meet = Meet { n, pairs: [Pair::default(); PAIRS], count: 0, size };
        let scale = ((size[0] + size[1]) * 0.5).clamp(1.0, 3.0);
        let (across, round) = (ACROSS * scale, ROUND * scale);
        for i in 0..l.2 {
            for j in 0..r.2 {
                let d = r.0[j].sub(l.0[i]);
                let along = d.dot(n);
                let side = d.sub(n.scale(along)).len();
                let follow = [l.1[i], r.1[j]];
                if side > 2.0 * across || follow.iter().any(|f| *f < 0.05) {
                    continue;
                }
                // Skin that touches at rest is where they start from: only coming further together presses.
                let gap = along.max(0.0) + side * side / (2.0 * round);
                let pair = Pair { gap, follow };
                // The `PAIRS` closest pairs are kept.
                if meet.count < PAIRS {
                    meet.pairs[meet.count] = pair;
                    meet.count += 1;
                } else if let Some(far) = meet.pairs.iter_mut().max_by(|a, b| a.gap.total_cmp(&b.gap)).filter(|f| f.gap > gap) {
                    *far = pair;
                }
            }
        }
        (meet.count > 0).then_some(meet)
    }

    /// How far the inner skins are into each other (m, the deepest pair) with each breast shown `off` from its place
    /// (in the skeleton's space).
    pub(crate) fn depth(&self, off: [Vec3; 2]) -> f32 {
        let [l, r] = off.map(|o| o.dot(self.n));
        self.pairs[..self.count].iter().fold(0.0f32, |m, p| m.max(p.follow[0] * l - p.follow[1] * r - p.gap))
    }

    /// The nearest any pair comes, with nothing swung: further than the breasts can swing, they cannot meet.
    pub(crate) fn nearest(&self) -> f32 {
        self.pairs[..self.count].iter().fold(f32::INFINITY, |m, p| m.min(p.gap))
    }

    /// Squash of breast `side` that shows `depth` (both press half of it), and how far it moves out.
    pub(crate) fn squash(&self, side: usize, depth: f32) -> (f32, f32) {
        let size = self.size[side].clamp(0.5, 3.0);
        let share = (depth * 0.5 / (SQUASH_REACH * size)).clamp(0.0, MOST_SQUASH);
        (share, share * SQUASH_SHIFT * size)
    }
}

/// What one breast's spring feels of the other during the steps of one pose: the other is where it was at the start of
/// the pose, moving on as fast as it was then.
#[derive(Clone, Copy)]
pub(crate) struct Touch {
    pub(crate) meet: Meet,
    /// 0 left, 1 right.
    pub(crate) side: usize,
    /// Share of each spring's swing that is shown, and the resting offset shown on top (hang, Top Press).
    pub(crate) amount: [f32; 2],
    pub(crate) lift: [Vec3; 2],
    /// Where each free swing starts to ease into its limit, and the limit (`eased_limit`): the breasts meet as shown.
    pub(crate) limits: [(f32, f32); 2],
    /// The other breast's spring at the start of the pose and where it belongs.
    pub(crate) other_x: Vec3,
    pub(crate) other_v: Vec3,
    pub(crate) other_target: Vec3,
    /// How fast that place goes in this pose.
    pub(crate) other_goes: Vec3,
    /// The contact's pull and damping for this breast (per unit of its weight).
    pub(crate) k: f32,
    pub(crate) c: f32,
}

impl Touch {
    /// For breasts on springs of pull `k` (at 100% weight) that weigh `weight`.
    pub(crate) fn pull(k: f32, weight: f32) -> (f32, f32) {
        let k = STIFF * k / weight.max(0.05);
        // Critical for the two of them together, shared by both.
        (k, DAMP * (2.0 * k).sqrt())
    }

    /// Push on this breast's spring (in the spring's own measure) while it is `d` from its place at speed `v`, `t`
    /// seconds into the pose, the other moving on as it was at the start of the pose.
    pub(crate) fn accel(&self, d: Vec3, v: Vec3, t: f32) -> Vec3 {
        let me = self.side;
        let mut ds = [Vec3::ZERO; 2];
        let mut vs = [Vec3::ZERO; 2];
        ds[me] = d;
        vs[me] = v;
        ds[1 - me] = self.other_x.add(self.other_v.sub(self.other_goes).scale(t)).sub(self.other_target);
        vs[1 - me] = self.other_v;
        self.both(ds, vs)[me]
    }

    /// Push on both breasts' springs (in their own measure) while they are `d` from their places at speed `v`. It only
    /// ever pushes them apart, as hard as they are into each other and as fast as they still come together.
    pub(crate) fn both(&self, d: [Vec3; 2], v: [Vec3; 2]) -> [Vec3; 2] {
        if self.amount.iter().any(|a| *a < 0.05) {
            return [Vec3::ZERO; 2];
        }
        let m = &self.meet;
        // Where each breast is shown, and how fast (a swing near its limit is shown slowed down as much).
        let shown = [0, 1].map(|i| {
            let off = d[i].scale(self.amount[i]);
            let (start, most) = self.limits[i];
            let len = off.len();
            let eased = if most > 0.0 && len > start { eased_limit(off, start, most) } else { off };
            let slowed = if len > 1e-9 { eased.len() / len } else { 1.0 };
            (eased.add(self.lift[i]).dot(m.n), v[i].scale(self.amount[i] * slowed).dot(m.n))
        });
        let [(l, vl), (r, vr)] = shown;
        // The deepest pair holds them apart: one spring for the whole touch, so it stays as firm (and as steady in
        // each step) however much skin meets.
        let Some((into, closing, follow)) = m.pairs[..m.count]
            .iter()
            .map(|p| (p.follow[0] * l - p.follow[1] * r - p.gap, p.follow[0] * vl - p.follow[1] * vr, p.follow))
            .filter(|p| p.0 > 0.0)
            .max_by(|a, b| a.0.total_cmp(&b.0))
        else {
            return [Vec3::ZERO; 2];
        };
        let force = (self.k * into + self.c * closing).max(0.0);
        // As far and as fast as the bone travels: the skin there swings only `follow` with it.
        let push = [0, 1].map(|i| force / (follow[i] * self.amount[i]).max(0.02));
        // The left one is pushed back against n, the right one along it.
        [m.n.scale(-push[0]), m.n.scale(push[1])]
    }
}

/// A swing `off` past `start` eases towards `most` instead of hitting a wall (the shown free swing).
pub(crate) fn eased_limit(off: Vec3, start: f32, most: f32) -> Vec3 {
    let len = off.len();
    if len <= start {
        return off;
    }
    let room_left = most - start;
    off.scale((start + room_left * ((len - start) / room_left).tanh()) / len)
}

/// How far Top Press moved her skin at each inner point (left, then right; model axes as made, metres, `f32` bits).
static TOP_WAYS: [[AtomicU32; 3]; 2 * MAX_INNER] = [const { [const { AtomicU32::new(0) }; 3] }; 2 * MAX_INNER];
/// The mesh place nearest to each inner point, for the mesh it was found in (its number of places and first place).
static NEAREST: Mutex<Option<(usize, [f32; 3], Vec<Option<usize>>)>> = Mutex::new(None);
/// A mesh place further than this from a point is not its skin.
const NEAR_PLACE: f32 = 0.03;
/// Most a top moves the skin (Top Press shows 64 mm at most).
const MOST_TOP_WAY: f32 = 0.1;

/// Top Press wrote her mesh (`hand_contact::top_ways` passes it on): the inner points take the way of the place they
/// lie on, so the gap between the breasts is the one shown.
pub(crate) fn top_ways(places: &[([f32; 3], [f32; 3])], way: &[[f32; 3]]) {
    let mut ways = [[0.0f32; 3]; 2 * MAX_INNER];
    if !places.is_empty() && way.len() == places.len() {
        let mut near = NEAREST.lock().unwrap_or_else(|e| e.into_inner());
        let key = (places.len(), places[0].0);
        if near.as_ref().is_none_or(|n| (n.0, n.1) != key) {
            // Left in the first `MAX_INNER`, right in the rest.
            let at = |k: usize| if k < MAX_INNER { INNER_MADE_LEFT.get(k) } else { INNER_MADE_RIGHT.get(k - MAX_INNER) };
            let found = (0..2 * MAX_INNER)
                .map(|k| {
                    let m = at(k)?;
                    let d2 = |p: &[f32; 3]| (0..3).map(|k| (p[k] - m[k]).powi(2)).sum::<f32>();
                    let (j, d) = places.iter().enumerate().map(|(j, p)| (j, d2(&p.0))).fold((0, f32::MAX), |a, b| if b.1 < a.1 { b } else { a });
                    (d <= NEAR_PLACE * NEAR_PLACE).then_some(j)
                })
                .collect();
            *near = Some((key.0, key.1, found));
        }
        if let Some((_, _, found)) = near.as_ref() {
            for (w, j) in ways.iter_mut().zip(found) {
                let Some(v) = j.map(|j| way[j]).filter(|v| v.iter().all(|x| x.is_finite())) else { continue };
                let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                *w = if len > MOST_TOP_WAY { v.map(|x| x * MOST_TOP_WAY / len) } else { v };
            }
        }
    }
    for (cell, w) in TOP_WAYS.iter().zip(ways) {
        for (c, x) in cell.iter().zip(w) {
            c.store(x.to_bits(), Ordering::Relaxed);
        }
    }
}

/// Top Press's way at inner point `k` of breast `side`, in the axes of the breast bone's parent.
fn top_way(side: usize, k: usize) -> Vec3 {
    let Some(cell) = TOP_WAYS.get(side * MAX_INNER + k) else { return Vec3::ZERO };
    let w = cell.each_ref().map(|c| f32::from_bits(c.load(Ordering::Relaxed)));
    if w == [0.0; 3] {
        return Vec3::ZERO;
    }
    let to = if side == 0 { &TO_PARENT_L } else { &TO_PARENT_R };
    let dot = |r: &[f32; 3]| r[0] * w[0] + r[1] * w[1] + r[2] * w[2];
    Vec3::new(dot(&to[0]), dot(&to[1]), dot(&to[2]))
}

/// The press shown, eased: it comes on fast and goes slowly, and is exactly nothing once they are apart.
pub(crate) fn eased(shown: f32, want: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return shown;
    }
    let time = if want > shown { PRESS_IN_S } else { PRESS_OUT_S };
    let next = want + (shown - want) * (-dt / time).exp();
    if next < NOTHING { 0.0 } else { next }
}

/// How much a squash of `share` across grows the other two ways, by whether clothes cover the breasts.
pub(crate) fn grow(covered: bool) -> f32 {
    if covered { GROW_COVERED } else { GROW }
}

/// Sizes of a breast bone's three ways for a squash of `share` across `toward` (in the bone's own axes, unit): less
/// along it, more square to it.
pub(crate) fn squashed(toward: Vec3, share: f32, grow: f32) -> [f32; 3] {
    // Grown this much in every way across `toward`, the bone keeps its volume exactly (`grow` 1).
    let wide = 1.0 / (1.0 - share).max(0.1).sqrt() - 1.0;
    let a = [toward.x, toward.y, toward.z];
    a.map(|x| {
        let along = x * x;
        (1.0 - share * along) * (1.0 + grow * wide * (1.0 - along))
    })
}

/// Poses in which the breasts pressed into each other, the deepest press (0.01 mm) and squash (0.1 %) since the last line.
pub(crate) static POSES: AtomicU32 = AtomicU32::new(0);
pub(crate) static DEEPEST: AtomicU32 = AtomicU32::new(0);
pub(crate) static MOST: AtomicU32 = AtomicU32::new(0);

/// One line for the last window in which they met.
pub(crate) fn line(seconds: f64) -> Option<String> {
    let poses = POSES.swap(0, Ordering::Relaxed);
    let deepest = DEEPEST.swap(0, Ordering::Relaxed);
    let most = MOST.swap(0, Ordering::Relaxed);
    (poses > 0).then(|| {
        format!(
            "vi_body [breasts meet]: last {seconds:.0} s: pressed together in {poses} poses, deepest {:.1} mm, squash up to {:.1} %",
            deepest as f32 / 100.0,
            most as f32 / 10.0
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::soft_points::{SKIN_BONES, POSED};

    fn posed(b: u8) -> Option<Frame> {
        POSED.get(b as usize).map(|&(q, t, s)| Frame::new((Quat::from_arr(q), Vec3::new(t[0], t[1], t[2]), s)))
    }

    fn bone(name: &str) -> usize {
        SKIN_BONES.iter().position(|b| *b == name).unwrap()
    }

    fn swings(side: usize) -> impl Fn(u8) -> bool {
        let names: [&str; 3] = if side == 0 {
            ["SEC_L_Full_Breast", "SEC_L_Mid_Breast", "BM_L_Bot_Breast"]
        } else {
            ["SEC_R_Full_Breast", "SEC_R_Mid_Breast", "BM_R_Bot_Breast"]
        };
        move |b| names.contains(&SKIN_BONES[b as usize])
    }

    fn real() -> Meet {
        let [l, r] = ["SEC_L_Full_Breast", "SEC_R_Full_Breast"].map(|b| POSED[bone(b)].1).map(|t| Vec3::new(t[0], t[1], t[2]));
        let (sl, sr) = (swings(0), swings(1));
        Meet::new(INNER, posed, [&sl, &sr], [l, r], [Quat::from_arr([0.0, 0.0, 0.0, 1.0]); 2], [1.0; 2]).expect("her inner skin")
    }

    #[test]
    fn her_real_inner_skin_is_apart_at_rest_and_meets_when_both_swing_in() {
        let m = real();
        assert!(m.count >= 8, "{} pairs", m.count);
        assert!(m.n.x.abs() > 0.9, "left to right {:?}", m.n);
        let rest = m.nearest();
        assert!(rest > 0.002 && rest < 0.03, "{} mm apart at rest", rest * 1e3);
        assert_eq!(m.depth([Vec3::ZERO; 2]), 0.0);
        // This pose (a pose dump of 12-25) is 17 mm apart. Both bones 40 mm towards each other: the skin, which
        // follows them only in part (a quarter to a half), meets.
        let deep = m.depth([m.n.scale(0.04), m.n.scale(-0.04)]);
        assert!(deep > 0.0 && deep < 0.08 - rest, "{} mm", deep * 1e3);
        // 10 mm each is not enough.
        assert_eq!(m.depth([m.n.scale(0.01), m.n.scale(-0.01)]), 0.0);
    }

    #[test]
    fn the_squash_keeps_the_volume_and_puts_it_up_and_out() {
        for share in [0.05, 0.1, 0.2, MOST_SQUASH] {
            let [a, b, c] = squashed(Vec3::new(1.0, 0.0, 0.0), share, GROW);
            assert!(a < 1.0 && b > 1.0 && c > 1.0 && (b - c).abs() < 1e-6);
            assert!((a * b * c - 1.0).abs() < 1e-5, "{share}: {}", a * b * c);
        }
        // Under a top it grows less (the cloth holds it).
        let [_, worn, _] = squashed(Vec3::new(1.0, 0.0, 0.0), 0.2, grow(true));
        let [_, bare, _] = squashed(Vec3::new(1.0, 0.0, 0.0), 0.2, grow(false));
        assert!(worn > 1.0 && worn < bare);
        assert_eq!(squashed(Vec3::new(0.6, 0.8, 0.0), 0.0, GROW), [1.0; 3]);
    }

    #[test]
    fn the_press_comes_on_quicker_than_it_goes_and_ends_at_exactly_nothing() {
        let dt = 1.0 / 60.0;
        let on = eased(0.0, 0.01, dt);
        let off = 0.01 - eased(0.01, 0.0, dt);
        assert!(on > off && on > 0.005 && off > 0.0);
        let mut p = 0.01;
        let mut n = 0;
        while p > 0.0 {
            let next = eased(p, 0.0, dt);
            assert!(next < p);
            p = next;
            n += 1;
        }
        assert!(n > 5 && n < 60, "{n} poses");
    }

    #[test]
    fn only_the_closest_pairs_are_kept() {
        let m = real();
        assert!(m.count <= PAIRS);
        // Every pair left out is no closer than the farthest one kept.
        let far = m.pairs[..m.count].iter().fold(0.0f32, |a, p| a.max(p.gap));
        assert!(m.nearest() <= far);
    }
}
