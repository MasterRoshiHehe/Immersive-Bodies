//! The flesh under the skin of her breasts, for `soft`: a coarse body of points from the skin down to the ribs, tied to
//! each other and kept at its size. A touch goes into it as a push and comes out elsewhere as a wave, it swings as one
//! heavy mass, and a forearm that lies across it lifts it up instead of going through it.

use std::f32::consts::TAU;

use super::super::sits::Place;
use super::aside::{Aside, Moves};
use super::soft::{Body, add, long};
use super::*;
use crate::hand_contact::PER_SIDE_PIECES;

/// Way between two points in the mesh as made (metres), and how far a point holds the skin around it, in those ways.
const APART: f32 = 0.0135;
const HOLDS: f32 = 2.2;
/// In each breast lies a heavy ball, the gland: a cone from behind the nipple that widens back to her chest, with soft fat
/// around it. The fat is so thick below and beside it and so much thicker towards her collarbone (shares of how far the
/// breast stands out), thin only at the nipple: it gets that thick over this way from there. A thin layer is behind it.
const FAT: (f32, f32) = (0.14, 0.16);
const NIPPLE: (f32, f32) = (0.10, 0.60);
const BEHIND_BALL: (f32, f32) = (0.06, 0.16);
/// It goes over into the fat within this way (metres, as made).
const BALL_ENDS: f32 = 0.006;
/// Fat weighs this share of what the ball does, and the ball holds together so many times as hard.
const LIGHT: f32 = 0.35;
const FIRMER: f32 = 1.0;
/// The flesh swings so often in a second on its own, the fat around the ball less, and all of it firmer towards the ribs.
const HEAVY_HZ: f32 = 1.7;
const LAZY: f32 = 0.75;
const RIBS_HZ: f32 = 9.0;
/// The same for the fat up her chest and at her side, which goes this deep (metres, as made).
const CHEST_HZ: f32 = 4.0;
const CHEST_DEEP: f32 = 0.020;
/// On an arm that carries it, it swings so much faster and less far.
const HELD_HZ: f32 = 1.5;
/// A breast of this size (cubic metres) swings just so. A larger one is slower to start and to stop and gives way more, a
/// smaller one is quick and tight: by the root of its size, within these.
const LARGE: f32 = 0.00385;
const QUICK: (f32, f32) = (0.6, 1.8);
/// How hard a point pulls the next one along (1/s2): a touch crosses a breast in about a fifth of a second.
const PULLS: f32 = 700.0;
/// How soon the swing dies (1/s), and how much points beside each other take on each other's speed (1/s): that is the
/// thickness of fat, small shivers go first and the big slow swing last.
const DIES: f32 = 22.0;
const THICK: f32 = 26.0;
/// How soon the rest of a breast swells by what is pressed together in it (1/s), and by how much at most.
const SWELLS: f32 = 5.0;
const MOST_SWELL: (f32, f32) = (-0.15, 0.35);
/// Share of the swing of her bones that it feels.
const FEELS: f32 = 0.3;
/// The same when the arms let go of it, for this long (seconds) and with less to stop it (1/s): it falls by its own weight,
/// goes past its place and comes back once.
const FALLS: f32 = 0.6;
const FALLS_S: f32 = 0.45;
const FALLS_DIES: f32 = 9.0;
/// Further from its place than this (metres) it is drawn back by this much more for each metre (1/s).
const LOOSE: f32 = 0.035;
const DRAWS: f32 = 250.0;
/// Without an arm that carries it, only one that has lost more than this share of itself does.
const PRESSED: f32 = 0.02;
/// The same for a carried one: how soon it is given more room to come out as large as it is, and how much more at most.
const CARRIED_SWELLS: (f32, f32) = (6.0, 0.25);
/// Flesh further than this from where it belongs (metres) is still on its way.
const STILL_UP: f32 = 0.06;
const NEAR_ENOUGH: f32 = 0.012;
/// A part of a carried breast that would be smaller than this, of what it is as held, is folded over.
const FOLDED: f32 = 0.1;
/// Her size is what it is on average over this time (seconds).
const OWN_S: f32 = 2.5;
/// Her skin comes out or goes in for that by this much at most (metres), and this soon (seconds).
const COMES: f32 = 0.012;
const COMES_S: f32 = 0.02;
/// A press comes and goes this soon for that (seconds).
const PRESSED_S: f32 = 0.05;
const STEP_S: f32 = 1.0 / 240.0;
/// Times in each step that the cells are brought back to their size.
const ROUNDS: usize = 2;
/// A hand moves it no faster than this (metres a second).
const PRESSES: f32 = 1.2;
const BEHIND: f32 = 0.05;
/// An arm carries a breast that lies over it: one across her, about level (share of up in its way: none from the second
/// on), not above the breast, and so far behind its front (share of the breast's depth; an arm less deep than that
/// presses it from the front). Fully after this time (seconds), sooner when the arm comes fast (metres a second).
const LEVEL: (f32, f32) = (0.42, 0.62);
const FAST: (f32, f32) = (0.6, 1.6);
const CARRIES_FAST_S: f32 = 0.08;
/// Which side of an arm a breast is on is settled once, when they meet, and stays so until they part: an arm that comes to
/// rest below the first height is beneath it, above that it is in front of it (share of the breast; seen so many seconds
/// ahead). One beneath it is let go above the second, one in front only gets beneath it from below the third.
const MEETS: (f32, f32, f32) = (0.47, 0.62, 0.18);
const SOON_S: f32 = 0.08;
/// Two arms that cross are one shelf: with the other one beneath the breast, a level one that comes up from below is
/// beneath it too, up to this height. A quick crossing goes past the middle of the breast before it settles.
/// One that comes back from before her is beneath it again from the second on, where the arms lie on each other.
const CROSSED: (f32, f32) = (0.95, 0.60);
/// So far before the front of the breast it is not beneath it yet (share of its depth).
const UNDER_FROM: f32 = -0.12;
/// An arm this low and this deep behind the front of the breast comes from beneath it, however fast.
const SCOOPS: (f32, f32) = (0.30, 0.35);
/// They have parted when the arm is so far below, above or before it (shares of the breast).
const APART_FROM: (f32, f32, f32) = (-0.20, 1.15, -0.24);
const BENEATH: (f32, f32) = (0.76, 0.92);
/// One arm alone carries it only from further below: a hand or an arm higher up is before it and presses it in.
const ALONE: (f32, f32) = (0.36, 0.50);
const BEHIND_FRONT: (f32, f32) = (0.25, 0.40);
/// Low under it (share of the breast) it lies before the slope of its underside already, and carries it from so far behind on.
const LOW: (f32, f32) = (0.20, 0.45);
const LOW_FRONT: (f32, f32) = (0.06, 0.16);
/// With another arm beneath the breast already, one in front of that carries it too from here on.
const BOTH: (f32, f32) = (0.12, 0.22);
const CARRIES_S: f32 = 0.22;
/// It is carried or it is not, nothing between for long: from this much on, and until less than the second.
const TAKES: (f32, f32) = (0.40, 0.20);
/// The front of a carried breast hangs down before the arm by this much (metres), nearly empty, and so much more when full.
const HANGS: (f32, f32) = (0.045, 0.105);
/// Its weight lies on the arm: how high a round it makes above that, by how far it sets out from her chest and how upright its
/// front stands when full (shares of the way).
const SETS_OUT: f32 = 0.25;
const STEEPER: f32 = 0.15;
/// How far it stands out: this share of as held, and this much more (metres) when full.
const STANDS: (f32, f32) = (0.92, 0.070);
/// How far the slope down from her collarbone sets out forward when full, not along her chest.
const FULL: f32 = 1.0;
/// Its outer edge goes out to the side by so much (metres; share of its width at most), where there is room, and nothing
/// does so far past that edge.
const WIDER: (f32, f32) = (0.0, 0.15);
const SIDE: f32 = 0.06;
/// Lifted by less than this it keeps its own shape.
const LIFTED: f32 = 0.06;
/// Arms that go down this far in a frame and more (metres) are taken away from under it, over this much.
const DROPS: (f32, f32) = (0.010, 0.020);
const DROPS_AS_IS: f32 = 0.5;
/// Arms this high (share of the breast) or higher have the whole of it on top of them, below the first it hangs over too.
const ON_TOP: (f32, f32) = (0.50, 0.62);
/// Its front there: this high between the arms and where it begins, and leaning over the arm by up to so much (metres) to hold
/// what it held.
const TIP: f32 = 0.42;
const LEANS: f32 = 0.115;
/// How round its upper side is at its edges and in its middle: so much flatter it sets out than straight to its front, and
/// never flatter than the last (radians).
const ROUND: (f32, f32) = (0.12, 0.35);
const FLAT: f32 = 0.20;
/// Share of being soft from which on flesh goes all the way with the skin outside.
const ROOT: f32 = 0.25;
/// Rounds of evening out how far her skin goes on arms.
const SMOOTHS: usize = 20;
const SMOOTHS_ASIDE: usize = 12;
/// More of them where a breast goes over into the skin around it: all below the first share of being soft, none from the second.
const EDGE_ROUNDS: usize = 12;
const EDGE: (f32, f32) = (0.35, 0.75);
/// How steep her upper chest goes back where that is not known.
const STEEP: f32 = -1.0;
/// Cuts across a breast; in how many directions, how far apart, each is looked at; how near skin is to belong to a cut
/// (metres), and how sharp the outermost of it counts.
const CUTS: usize = 11;
const RAYS: usize = 26;
const FAN: f32 = TAU / 60.0;
const COLUMN: f32 = 0.018;
const LOWEST: f32 = 0.008;
/// Skin goes with the outline nearest to it, evened out over this way, and flesh over that one.
const NEAR_OUTLINE: (f32, f32) = (0.012, 0.030);
/// Past its ends an arm carries less and less over this way.
const ENDS: f32 = 0.06;
/// Half as thick as a hand that carries.
const PALM: f32 = 0.020;
/// Skin above the breast, which its bones hardly move, goes along with its swing by this share, over this time at most.
const UPPER: f32 = 0.5;
const HANGS_S: f32 = 1.0;
const MOST_UPPER: f32 = 0.04;
/// A breast swings as a whole, from its underside to well above the nipple. Only from this high up in it on, over this way
/// (shares of how tall it is), it goes less, by this much at its top.
const FADES: (f32, f32, f32) = (0.60, 0.25, 1.1);
/// Up to this height its underside goes less than its bones, by this much at the bottom: it is not what is seen to swing.
const UNDER: (f32, f32) = (0.5, 0.8);
/// What touches a hand keeps this share of its speed in each step: fat does not spring off.
const STICKS: f32 = 0.7;
/// Flesh further on the wrong side of an arm than this has something else in its way (metres).
const IN: f32 = 0.12;
/// Skin that looks this much the way it would be pressed is on the far side.
const FAR_SIDE: f32 = 0.2;
/// Skin so many times as far off as a hand is thick is out of it.
const CLEARS: f32 = 0.8;
/// Air between a hand and the skin, and a press that the skin alone cannot take.
const SKIN: f32 = 0.0015;
const DEEP: f32 = 0.028;
/// The skin lies about this far over the outermost points.
const OVER: f32 = 0.008;
/// Slower and nearer to its place than this it rests.
const RESTS: (f32, f32) = (0.004, 0.0002);

/// A part of a hand: where it was, where it is, how thick, which of the hands' parts.
pub(super) struct Hand {
    pub(super) was: [V; 2],
    pub(super) now: [V; 2],
    pub(super) r: f32,
    pub(super) part: usize,
    /// It went so far in this frame that the way there is not known (`was` is `now`).
    pub(super) leaps: bool,
}

/// What never changes about it.
pub(super) struct Flesh {
    made: Vec<V>,
    holds: Vec<Vec<(u16, f32)>>,
    /// 0 on the ribs, 1 in front. `main`: the same for the breast alone, without the fat up her chest and at her side.
    soft: Vec<f32>,
    main: Vec<f32>,
    /// 1 in the ball in the middle of a breast, 0 in the fat around it.
    pub(super) ball: Vec<f32>,
    /// How often in a second each point swings on its own.
    hz: Vec<f32>,
    /// The breast of each point, and by how much it goes along with the swing of the breast below it.
    side: Vec<usize>,
    rides: Vec<f32>,
    /// How much less than its bones a point goes with their swing (`FADES`).
    fades: Vec<f32>,
    /// The place of her skin that is nearest to each point.
    nearest: Vec<u32>,
    ties: Vec<[u32; 2]>,
    cells: Vec<[u32; 4]>,
    /// The breast of each cell.
    sides: Vec<usize>,
    /// The points that hold each place of the skin.
    skin: Vec<Vec<(u32, f32)>>,
    /// Her skin around, which never moves with this, and what it hangs on.
    pub(super) around: Vec<(V, Vec<(u16, f32)>)>,
    front: f32,
}

fn six(a: V, b: V, c: V, d: V) -> f32 {
    dot(cross(sub(b, a), sub(c, a)), sub(d, a))
}

impl Flesh {
    #[cfg(test)]
    pub(super) fn share_of_ball(&self) -> [f32; 2] {
        [0, 1].map(|side| {
            let mine = || self.cells.iter().zip(&self.sides).filter(|(_, s)| **s == side).map(|(c, _)| {
                let [a, b, d, e] = c.map(|i| self.made[i as usize]);
                let of = |all: &[f32]| c.iter().map(|i| all[*i as usize]).sum::<f32>() / 4.0;
                (six(a, b, d, e), of(&self.ball), of(&self.main))
            }).filter(|c| c.2 > 0.5);
            mine().map(|c| c.0 * c.1).sum::<f32>() / mine().map(|c| c.0).sum::<f32>()
        })
    }

    pub(super) fn new(places: &[(V, V)], [soft, breast]: [&[f32]; 2], left: &[bool], hangs: &[[(u16, f32); 8]], swings: &[bool]) -> Flesh {
        let mut f = Flesh { made: Vec::new(), holds: Vec::new(), soft: Vec::new(), main: Vec::new(), ball: Vec::new(), hz: Vec::new(), side: Vec::new(), rides: Vec::new(), fades: Vec::new(), nearest: Vec::new(), ties: Vec::new(), cells: Vec::new(), sides: Vec::new(), skin: vec![Vec::new(); places.len()], around: Vec::new(), front: 1.0 };
        f.front = places.iter().zip(breast).map(|(p, s)| p.1[1] * s).sum::<f32>().signum();
        for side in [false, true] {
            let mine: Vec<usize> = (0..places.len()).filter(|&i| left[i] == side && soft[i] > 0.02).collect();
            // The ribs under the breast, as a plane through the skin around it.
            let rim: Vec<V> = mine.iter().filter(|&&i| (0.02..0.2).contains(&breast[i])).map(|&i| places[i].0).collect();
            if mine.len() < 50 || rim.len() < 10 {
                continue;
            }
            let ribs = plane(&rim);
            let height = |p: V| (p[1] - (ribs[0] + ribs[1] * p[0] + ribs[2] * p[2])) * f.front;
            let top = mine.iter().map(|&i| height(places[i].0)).fold(0.01f32, f32::max);
            // The nipple: where it stands out furthest.
            let tip = {
                let (sum, many) = mine.iter().filter(|&&i| height(places[i].0) > 0.97 * top).fold(([0.0; 3], 0.0f32), |a, &i| (add(a.0, places[i].0, 1.0), a.1 + 1.0));
                sum.map(|v| v / many.max(1.0))
            };
            let rises = mine.iter().filter(|&&i| breast[i] > 0.5).map(|&i| places[i].0[2]).fold((f32::MAX, f32::MIN), |a, z| (a.0.min(z), a.1.max(z)));
            let lo: V = std::array::from_fn(|c| mine.iter().map(|&i| places[i].0[c]).fold(f32::MAX, f32::min) - APART);
            let hi: V = std::array::from_fn(|c| mine.iter().map(|&i| places[i].0[c]).fold(f32::MIN, f32::max) + APART);
            let count: [usize; 3] = std::array::from_fn(|c| ((hi[c] - lo[c]) / APART) as usize + 1);
            let mut at = vec![u32::MAX; count[0] * count[1] * count[2]];
            let cell = |a: usize, b: usize, c: usize| a + count[0] * (b + count[1] * c);
            let first = f.made.len();
            for (c, b, a) in (0..count[2]).flat_map(|c| (0..count[1]).flat_map(move |b| (0..count[0]).map(move |a| (c, b, a)))) {
                let p: V = [lo[0] + a as f32 * APART, lo[1] + b as f32 * APART, lo[2] + c as f32 * APART];
                let mut near: Vec<(f32, usize)> = mine.iter().map(|&i| { let d = sub(places[i].0, p); (dot(d, d), i) }).collect();
                near.select_nth_unstable_by(5, |a, b| a.0.total_cmp(&b.0));
                near.truncate(6);
                near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let (q, n) = places[near[0].1];
                let high = height(p);
                let (deep, chest) = (-dot(sub(p, q), n), super::super::shape::chest(q));
                if deep < -0.25 * APART || !(high > -1.2 * APART && breast[near[0].1] > 0.02 || deep < CHEST_DEEP) {
                    continue;
                }
                at[cell(a, b, c)] = f.made.len() as u32;
                let mut hold: Vec<(u16, f32)> = Vec::new();
                for (d, i) in &near {
                    for (bone, share) in hangs[*i].iter().filter(|h| h.1 > 0.0) {
                        let s = share / (d + 1e-6);
                        match hold.iter_mut().find(|h| h.0 == *bone) { Some(h) => h.1 += s, None => hold.push((*bone, s)) }
                    }
                }
                let all: f32 = hold.iter().map(|h| h.1).sum();
                hold.iter_mut().for_each(|h| h.1 /= all);
                let follows: f32 = hold.iter().filter(|h| swings[h.0 as usize]).map(|h| h.1).sum();
                let height = (p[2] - rises.0) / (rises.1 - rises.0);
                let beyond = if breast[near[0].1] > 0.02 { 1.0 } else { chest };
                let less = FADES.2 * ease((height - FADES.0) / FADES.1);
                f.fades.push(follows * (less + UNDER.1 * (1.0 - ease(height / UNDER.0))));
                f.rides.push((1.0 - follows).clamp(0.0, 1.0) * ease((height - 0.4) / 0.3) * ease(soft[near[0].1] / 0.3) * beyond * (1.0 - less).max(0.0));
                f.side.push(usize::from(side));
                f.made.push(p);
                f.holds.push(hold);
                let main = ease(high / (0.45 * top)) * ease(breast[near[0].1] / 0.5);
                let fat = if deep < CHEST_DEEP { super::soft::CHEST * chest } else { 0.0 };
                let fat_here = top * (FAT.0 + FAT.1 * ease((height - 0.45) / 0.4)) * ease((long(sub(p, tip)) / top - NIPPLE.0) / (NIPPLE.1 - NIPPLE.0));
                let ball = ease((deep - fat_here) / BALL_ENDS + 0.5) * ease((high / top - BEHIND_BALL.0) / (BEHIND_BALL.1 - BEHIND_BALL.0)) * ease(2.0 * main);
                let hz = (HEAVY_HZ + (RIBS_HZ - HEAVY_HZ) * (1.0 - main).powi(3)) * (LAZY + (1.0 - LAZY) * ball);
                f.hz.push(hz + (hz.min(CHEST_HZ) - hz) * chest);
                f.ball.push(ball);
                f.main.push(main);
                f.soft.push(main.max(fat));
                f.nearest.push(near[0].1 as u32);
            }
            let node = |a: usize, b: usize, c: usize| (a < count[0] && b < count[1] && c < count[2]).then(|| at[cell(a, b, c)]).filter(|n| *n != u32::MAX);
            for (c, b, a) in (0..count[2]).flat_map(|c| (0..count[1]).flat_map(move |b| (0..count[0]).map(move |a| (c, b, a)))) {
                if let Some(i) = node(a, b, c) {
                    for (da, db, dc) in (-1i32..2).flat_map(|c| (-1i32..2).flat_map(move |b| (-1i32..2).map(move |a| (a, b, c)))).filter(|d| (d.2, d.1, d.0) > (0, 0, 0)) {
                        let to = |v: usize, d: i32| v.wrapping_add_signed(d as isize);
                        if let Some(j) = node(to(a, da), to(b, db), to(c, dc)) {
                            f.ties.push([i, j]);
                        }
                    }
                }
                let corner = |k: usize| node(a + (k & 1), b + (k >> 1 & 1), c + (k >> 2));
                let split = if (a + b + c) % 2 == 0 { [[0, 1, 2, 4], [3, 1, 2, 7], [5, 1, 4, 7], [6, 2, 4, 7], [1, 2, 4, 7]] } else { [[1, 0, 3, 5], [2, 0, 3, 6], [4, 0, 5, 6], [7, 3, 5, 6], [0, 3, 5, 6]] };
                for t in split {
                    if let [Some(p), Some(q), Some(r), Some(s)] = t.map(corner) {
                        // All turned the same way, so that a size below nothing is one pushed inside out.
                        let [a, b, c, d] = [p, q, r, s].map(|i| f.made[i as usize]);
                        f.cells.push(if six(a, b, c, d) > 0.0 { [p, q, r, s] } else { [p, r, q, s] });
                        f.sides.push(usize::from(side));
                    }
                }
            }
            let reach = HOLDS * APART;
            for &i in &mine {
                let far = |k: usize| long(sub(f.made[k], places[i].0));
                let mut hold: Vec<(u32, f32)> = (first..f.made.len()).filter(|&k| far(k) < reach).map(|k| (k as u32, (1.0 - (far(k) / reach).powi(2)).powi(2))).collect();
                let all: f32 = hold.iter().map(|h| h.1).sum();
                // Skin at the rim that few points hold moves by so much less.
                hold.iter_mut().for_each(|h| h.1 *= ease(soft[i] * 4.0) / all.max(0.5));
                f.skin[i] = hold;
            }
        }
        f
    }
}

/// `y = a + b x + c z` nearest to the points.
pub(super) fn plane(points: &[V]) -> V {
    let n = points.len() as f32;
    let mean = points.iter().fold([0.0; 3], |a, p| add(a, *p, 1.0 / n));
    let (mut xx, mut xz, mut zz, mut xy, mut zy) = (1e-9f32, 0.0f32, 1e-9f32, 0.0f32, 0.0f32);
    for p in points {
        let d = sub(*p, mean);
        (xx, xz, zz, xy, zy) = (xx + d[0] * d[0], xz + d[0] * d[2], zz + d[2] * d[2], xy + d[0] * d[1], zy + d[2] * d[1]);
    }
    let whole = xx * zz - xz * xz;
    let (b, c) = ((xy * zz - zy * xz) / whole, (zy * xx - xy * xz) / whole);
    [mean[1] - b * mean[0] - c * mean[2], b, c]
}

/// Where an arm is seen from a breast.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(super) enum Meets {
    /// Out of reach, or not settled yet.
    #[default]
    Nowhere,
    Beneath,
    Before,
}

#[derive(Default)]
pub(super) struct Fat {
    at: Vec<V>,
    speed: Vec<V>,
    goal: Vec<V>,
    /// Where the bones hold the points, without what an arm lifts and what goes along with the swing.
    held: Vec<V>,
    /// How large each cell is as it hangs (six times, cubic metres), and what the skin of each breast holds then: evened out
    /// over time, for the swing of the bones makes them larger and smaller.
    own: Vec<f32>,
    /// Her ribs as a plane and what both breasts hold before it, evened out the same way, and how far their skin comes out
    /// everywhere to hold as much in a swing (metres).
    ribs: V,
    whole: f32,
    comes: f32,
    /// Does anything press her flesh, 0 to 1. In a free swing nothing is missing beside a dent.
    pressed: f32,
    /// Where each breast hangs, evened out over time.
    hangs: [Option<V>; 2],
    /// How far each arm carries each breast, 0 to 1, and which side of it the breast is on.
    carries: [[f32; 2]; 2],
    meets: [[Meets; 2]; 2],
    /// By how much each breast swells for what is pressed together in it.
    swells: [f32; 2],
    /// How long each breast still falls after the arms let go of it (seconds).
    falls: [f32; 2],
    /// Six times what the skin on top of the flesh took from each breast in the last frame.
    pub(super) taken: [f32; 2],
    pub(super) moves: bool,
    /// Which side of each arm that does not carry it a breast is on.
    aside: Aside,
    /// Where each place of her skin belongs beside such an arm (empty: there is none).
    laid: Vec<V>,
    #[cfg(test)]
    lain: Vec<V>,
    #[cfg(test)]
    pub(super) seen: [[[f32; 5]; 2]; 2],
}

impl Fat {
    /// The game stood still for a moment: all of it is as far from its place as it was before that.
    pub(super) fn goes_on(&mut self, body: &Body, bones: &[Place]) {
        let f = &body.flesh;
        if self.at.len() != f.made.len() || self.held.len() != f.made.len() {
            return;
        }
        for (i, (p, holds)) in f.made.iter().zip(&f.holds).enumerate() {
            let now = holds.iter().fold([0.0; 3], |a, (b, s)| add(a, bones[*b as usize].point(*p), *s));
            let went = sub(now, self.held[i]);
            self.held[i] = now;
            self.at[i] = add(self.at[i], went, 1.0);
            if let Some(g) = self.goal.get_mut(i) { *g = add(*g, went, 1.0); }
        }
    }

    /// One frame. `x`: her skin as the bones hold it, now and in the last frame. Gives how far each place goes with the
    /// flesh (empty: nowhere).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn step(&mut self, body: &Body, bones: &[Place], (hands, uppers): (&[Hand], &[Option<([V; 2], f32)>; 2]), x: [&[V]; 2], face: &[V], (free, moved, swings_on): (&[f32], &[f32], &[f32]), kept: [V; 2], amount: f32, seconds: f32, afresh: bool) -> Vec<V> {
        let f = &body.flesh;
        let n = f.made.len();
        let goal: Vec<V> = f.made.iter().zip(&f.holds).map(|(p, h)| h.iter().fold([0.0; 3], |a, (b, s)| add(a, bones[*b as usize].point(*p), *s))).collect();
        if afresh || self.at.len() != n {
            *self = Fat { at: goal.clone(), speed: vec![[0.0; 3]; n], goal: goal.clone(), held: goal.clone(), hangs: [None; 2], carries: [[0.0; 2]; 2], swells: [0.0; 2], taken: [0.0; 2], ..Fat::default() };
        }
        let held_was = std::mem::replace(&mut self.held, goal.clone());
        let held = goal;
        // Her own up and forward, in the space of her ribs: that bone does not stand upright.
        let [up, front] = f.axes(&bones[0]);
        let arms = [0, 1].map(|arm| Arm::of(hands, arm, up, front));
        let most = |c: &[[f32; 2]; 2], side: usize| c[0][side].max(c[1][side]);
        let lay = self.carries;
        self.lift(f, &held, &arms, seconds, [up, front]);
        for side in 0..2 {
            self.falls[side] = if most(&self.carries, side) < most(&lay, side) { FALLS_S } else if most(&self.carries, side) > 0.0 { 0.0 } else { (self.falls[side] - seconds).max(0.0) };
        }
        let falls = self.falls.map(|s| s > 0.0);
        let mut goal = held.clone();
        // What her clothes keep back of the swing her flesh still does, but for what a tight top holds.
        if kept != [[0.0; 3]; 2] {
            (0..n).for_each(|i| goal[i] = add(goal[i], kept[f.side[i]], f.main[i] * swings_on[f.nearest[i] as usize]));
        }
        self.upper(f, &mut goal, seconds);
        let carried = self.carries.map(|c| c.map(ease));
        let hung = goal.clone();
        // Where the skin itself belongs is known better than the few points of the flesh under it can tell.
        let mut lain = f.carry(&mut goal, (x[0], [&body.breast, &body.soft], &body.left), bones, &arms, carried, [up, front]);
        // Smooth from one place to the next, or skin that is drawn together would lie in folds.
        self.evens(body, &mut lain, SMOOTHS, &[]);
        lain.iter_mut().enumerate().for_each(|(i, w)| *w = body.rooted(i, *w));
        // `moved`: a top keeps her from swinging, not from an arm that moves her.
        // An arm that is in a breast without carrying it: the whole breast goes to one side of it.
        let mut skin: Vec<V> = (0..x[0].len()).map(|i| add(x[0][i], lain.get(i).copied().unwrap_or_default(), 1.0)).collect();
        let loose = [(0..skin.len()).map(|i| if f.skin[i].is_empty() { 0.0 } else { ease(body.soft[i] / ROOT) * moved[i] }).collect::<Vec<f32>>(), f.soft.iter().zip(&f.nearest).map(|(s, i)| ease(s / ROOT) * moved[*i as usize]).collect()];
        let gives_way = self.aside.step(body, hands, uppers, (x[0], &held), &mut Moves { skin: &mut skin, flesh: &mut goal, free: [&loose[0], &loose[1]], side: &f.side }, (self.carries, self.meets, self.swells), seconds, [up, front]);
        let aside = gives_way != [false; 2];
        let presses = if aside || self.carries != [[0.0; 2]; 2] { 1.0 } else { 0.0 };
        self.pressed += (presses - self.pressed) * (1.0 - (-seconds / PRESSED_S).exp());
        self.laid.clear();
        if aside {
            lain = skin.iter().zip(x[0]).map(|(a, b)| sub(*a, *b)).collect();
            self.evens(body, &mut lain, SMOOTHS_ASIDE, &self.aside.room);
            lain.iter_mut().enumerate().for_each(|(i, w)| *w = body.rooted(i, *w));
            self.laid = lain.iter().zip(x[0]).map(|(a, b)| add(*a, *b, 1.0)).collect();
        }
        let was = std::mem::replace(&mut self.goal, goal.clone());
        #[cfg(test)]
        self.lain.clone_from(&lain);
        let steps = (seconds / STEP_S).ceil().max(1.0) as usize;
        let h = seconds / steps as f32;
        let soft: Vec<f32> = (0..n).map(|i| f.soft[i] * free[f.nearest[i] as usize]).collect();
        let swings = was.iter().zip(&goal).any(|(a, b)| long(sub(*a, *b)) > 0.0004);

        // Skin that a hand can come to in this frame.
        let mut close: Vec<(usize, Vec<usize>)> = Vec::new();
        let reach: Vec<[V; 2]> = hands.iter().map(|a| [0, 1].map(|end| std::array::from_fn(|c| {
            let all = [a.was[0][c], a.was[1][c], a.now[0][c], a.now[1][c]];
            if end == 0 { all.into_iter().fold(f32::MAX, f32::min) - a.r - 0.09 } else { all.into_iter().fold(f32::MIN, f32::max) + a.r + 0.09 }
        }))).collect();
        for i in (0..x[0].len()).filter(|&i| !f.skin[i].is_empty() && free[i] > 0.0) {
            let near: Vec<usize> = hands.iter().enumerate().filter(|(k, a)| {
                let [lo, hi] = &reach[*k];
                (0..3).all(|c| x[0][i][c] > lo[c] && x[0][i][c] < hi[c]) && [a.was, a.now].iter().any(|e| { let (to, _) = from_line(x[0][i], *e); dot(to, to) < (a.r + 0.09).powi(2) }) && {
                    // Not the far side of the breast, nor what lies on it.
                    let side = usize::from(body.left[i]);
                    carried[a.part / PER_SIDE_PIECES][side] < 1.0 && !self.behind(a.part, side, face[i]) && !self.clears(a.part, side, i, a.now, a.r)
                }
            }).map(|a| a.0).collect();
            if !near.is_empty() {
                close.push((i, near));
            }
        }
        if !aside && !swings && !self.moves && close.is_empty() && self.carries == [[0.0; 2]; 2] {
            return Vec::new();
        }

        // What it is held by: its place, the points around it, and its size.
        let rest: Vec<f32> = f.ties.iter().map(|t| long(sub(goal[t[0] as usize], goal[t[1] as usize]))).collect();
        let size: Vec<f32> = f.cells.iter().map(|c| { let [a, b, c, d] = c.map(|i| held[i as usize]); six(a, b, c, d) }).collect();
        let lifted = self.carried();
        if self.own.len() != size.len() { self.own.clone_from(&size); }
        let evens = 1.0 - (-seconds / OWN_S).exp();
        self.own.iter_mut().zip(&size).for_each(|(o, s)| *o += (s - *o) * evens);
        let quick = self.quick(f, &self.own);
        // Carried it belongs in another shape: each part of it is then as large as it is there.
        let wants: Vec<f32> = f.cells.iter().zip(&f.sides).zip(size.iter().zip(&self.own)).map(|((c, side), (size, own))| {
            let on = if gives_way[*side] { 1.0 } else { carried[0][*side].max(carried[1][*side]) };
            let [a, b, c, d] = c.map(|i| goal[i as usize]);
            let there = six(a, b, c, d) / size;
            // Folded over there: its ties alone hold it.
            if on > 0.0 && there < FOLDED { 0.0 } else { own * if gives_way[*side] && lifted == 0.0 { there * (1.0 + self.swells[*side]) } else { (1.0 + self.swells[*side]) * (1.0 - on) + there * on } }
        }).collect();
        // What a push moves: the fat goes first, the ball in it is slow to start and slow to stop.
        let light: Vec<f32> = soft.iter().zip(&f.ball).map(|(s, ball)| if *s > 0.02 { 1.0 - (1.0 - LIGHT) * ball } else { 0.0 }).collect();
        // The ball is heavy, not slowed down: what it has of speed it keeps as well as the fat does.
        let moves: Vec<f32> = light.iter().map(|l| if *l > 0.0 { 1.0 } else { 0.0 }).collect();
        let back: Vec<f32> = soft.iter().zip(&f.soft).zip(&f.hz).zip(&f.side).map(|(((s, own), hz), &side)| {
            // Under cloth it is held.
            let hz = hz * quick[side];
            let hz = hz + (RIBS_HZ - hz).max(0.0) * (1.0 - s / own.max(0.01)).max(0.0).powi(3) + HELD_HZ * lifted;
            1.0 / (1.0 + 1.0 / ((hz * TAU).powi(2) * h * h))
        }).collect();
        let give = quick.map(|q| 1.0 / (PULLS * q * q * h * h));
        let gives: Vec<f32> = f.ties.iter().map(|t| give[f.side[t[0] as usize]] / (1.0 + FIRMER * f.ball[t[0] as usize].min(f.ball[t[1] as usize]))).collect();
        let dies = [0, 1].map(|side| (-if falls[side] { FALLS_DIES } else { DIES } * quick[side] * h).exp());
        let thick = 1.0 - (-THICK * h).exp();
        let feels = falls.map(|falls| 1.0 - if falls { FALLS } else { FEELS } * amount);
        let mut touched = vec![false; n];
        let mut total = vec![1e-6f32; n];
        f.skin.iter().flatten().for_each(|(k, w)| total[*k as usize] += w);
        let (mut push, mut hit, mut mean, mut many) = (vec![[0.0f32; 3]; n], vec![0.0f32; n], vec![[0.0f32; 3]; n], vec![0.0f32; n]);
        f.ties.iter().flatten().for_each(|i| many[*i as usize] += 1.0);
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let place = |i: usize| add(was[i].map(|v| v * (1.0 - t)), goal[i], t);
            let hung = |i: usize| add(held_was[i].map(|v| v * (1.0 - t)), held[i], t);
            let went: Vec<V> = (0..n).map(|i| sub(goal[i], was[i]).map(|v| v / steps as f32)).collect();
            // It hangs behind the swing of her bones; what goes aside or up from an arm does so with that.
            let before: Vec<V> = (0..n).map(|i| {
                let side = f.side[i];
                let swing = if gives_way[side] && !falls[side] { sub(held[i], held_was[i]).map(|v| v / steps as f32) } else { went[i] };
                add(add(self.at[i], went[i], 1.0), swing, feels[side] - 1.0)
            }).collect();
            for i in 0..n {
                self.at[i] = if light[i] > 0.0 { add(before[i], self.speed[i], h) } else { place(i) };
                // Far off it is drawn back harder, or flesh that got tangled would stay so.
                let off = sub(place(i), self.at[i]);
                let far = (long(off) - LOOSE).max(0.0);
                self.at[i] = add(self.at[i], off, back[i].max(1.0 - (-far * DRAWS * h).exp()));
            }
            for ((tie, rest), give) in f.ties.iter().zip(&rest).zip(&gives) {
                let [a, b] = tie.map(|i| i as usize);
                let w = light[a] + light[b];
                let d = sub(self.at[b], self.at[a]);
                let far = long(d);
                if w > 0.0 && far > 1e-6 {
                    let by = (far - rest) / (far * (w + give));
                    self.at[a] = add(self.at[a], d, by * light[a]);
                    self.at[b] = add(self.at[b], d, -by * light[b]);
                }
            }
            for _ in 0..ROUNDS {
                for (cell, &size) in f.cells.iter().zip(&wants) {
                    let c = cell.map(|i| i as usize);
                    let [p, q, r, s] = c.map(|i| self.at[i]);
                    let (q, r, s) = (sub(q, p), sub(r, p), sub(s, p));
                    let (of_q, of_r, of_s) = (cross(r, s), cross(s, q), cross(q, r));
                    let ways = [std::array::from_fn(|k| -of_q[k] - of_r[k] - of_s[k]), of_q, of_r, of_s];
                    let has = dot(of_s, s);
                    if size == 0.0 || has < 0.0 {
                        // Pushed inside out: its ties bring it back, its size would hold it there.
                        continue;
                    }
                    let all: f32 = ways.iter().zip(&c).map(|(g, i)| light[*i] * dot(*g, *g)).sum();
                    // Never more than a share of the cell at once: a cell pressed flat has no way out.
                    let by = 0.6 * (size - has) / all.max(0.05 * size.abs().powf(4.0 / 3.0)).max(1e-14);
                    for (g, i) in ways.iter().zip(&c) {
                        self.at[*i] = add(self.at[*i], *g, by * light[*i]);
                    }
                }
            }
            // Hands on the skin: the flesh goes along by the share of its skin that they press.
            push.iter_mut().for_each(|p| *p = [0.0; 3]);
            hit.iter_mut().for_each(|p| *p = 0.0);
            for (i, near) in &close {
                let skin = f.skin[*i].iter().fold(add(x[1][*i].map(|v| v * (1.0 - t)), x[0][*i], t), |a, (k, w)| {
                    let k = *k as usize;
                    add(a, sub(self.at[k], hung(k)), *w)
                });
                let mut need = 0.0f32;
                for a in near.iter().map(|a| &hands[*a]) {
                    let ends = [0, 1].map(|e| add(a.was[e].map(|v| v * (1.0 - t)), a.now[e], t));
                    let to = from_line(skin, ends).0.map(|v| -v);
                    let up = dot(to, face[*i]);
                    let aside = dot(to, to) - up * up;
                    if aside < a.r * a.r && up > -BEHIND {
                        let whole = 1.0 - carried[a.part / PER_SIDE_PIECES][usize::from(body.left[*i])];
                        need = need.max(((a.r * a.r - aside).sqrt() - up + SKIN) * whole);
                    }
                }
                if need > 0.0 {
                    for (k, w) in &f.skin[*i] {
                        push[*k as usize] = add(push[*k as usize], face[*i], -need * w);
                        hit[*k as usize] += w;
                    }
                }
            }
            for i in (0..n).filter(|&i| light[i] > 0.0) {
                let mut by = if hit[i] > 0.0 { {
                    // A light touch is for the skin on top; a deep one takes the flesh along, or the hand would go through.
                    let deep = long(push[i]) / hit[i] / DEEP;
                    push[i].map(|v| v / hit[i] * (1.6 * hit[i] / total[i] * (1.0 + 4.0 * deep * deep).min(3.0)).min(1.0))
                } } else { [0.0; 3] };
                // Arms in it: out of them. Where it belongs on one that carries it leaves that its room.
                for a in hands.iter().filter(|a| a.part % PER_SIDE_PIECES == 0) {
                    let on = carried[a.part / PER_SIDE_PIECES][f.side[i]];
                    let share = (1.0 - 2.0 * on).max(0.0);
                    if share <= 0.0 {
                        continue;
                    }
                    let ends = [0, 1].map(|e| add(a.was[e].map(|v| v * (1.0 - t)), a.now[e], t));
                    // All of it to the same side, or it would close around the arm and go along when that leaves.
                    let (way, on) = self.aside.way(a.part, f.side[i]);
                    if on > 0.0 && dot(from_line(goal[i], ends).0, way) < 0.0 {
                        // It belongs on the other side of it.
                        continue;
                    }
                    let from = from_line(self.at[i], ends).0;
                    let (up, r) = (dot(from, way), a.r + OVER);
                    let beside = dot(from, from) - up * up;
                    if beside < r * r && up > -IN {
                        let w = way.map(|v| v * ((r * r - beside).sqrt() - up).max(0.0) * share * on);
                        by = if long(w) > long(by) { w } else { by };
                    }
                }
                let far = long(by);
                touched[i] = far > 0.0;
                if far > 0.0 {
                    self.at[i] = add(self.at[i], by, (PRESSES * h / far).min(1.0) * soft[i].sqrt());
                }
            }
            for i in 0..n {
                self.speed[i] = sub(self.at[i], before[i]).map(|v| v / h * moves[i] * dies[f.side[i]] * if touched[i] { STICKS } else { 1.0 });
            }
            mean.iter_mut().for_each(|m| *m = [0.0; 3]);
            for t in &f.ties {
                let [a, b] = t.map(|i| i as usize);
                mean[a] = add(mean[a], self.speed[b], 1.0);
                mean[b] = add(mean[b], self.speed[a], 1.0);
            }
            for i in 0..n {
                self.speed[i] = add(self.speed[i].map(|v| v * (1.0 - thick)), mean[i], thick / many[i].max(1.0));
            }
        }
        let (mut fastest, mut farthest) = (0.0f32, 0.0f32);
        for i in 0..n {
            fastest = fastest.max(long(self.speed[i]));
            farthest = farthest.max(long(sub(self.at[i], goal[i])));
        }
        if !(fastest + farthest).is_finite() || farthest > 0.4 {
            self.at.clear();
            self.moves = false;
            return Vec::new();
        }
        // On an arm it lies still, but not where the bones hold it.
        self.moves = fastest > RESTS.0 || farthest > RESTS.1 || goal.iter().zip(&held).any(|(a, b)| long(sub(*a, *b)) > RESTS.1);
        if !self.moves {
            self.at = goal.clone();
            self.speed.iter_mut().for_each(|v| *v = [0.0; 3]);
            return Vec::new();
        }
        let mut way: Vec<V> = f.skin.iter().enumerate().map(|(i, h)| h.iter().fold(lain.get(i).copied().unwrap_or_default(), |a, (k, w)| {
            let k = *k as usize;
            add(a, add(sub(self.at[k], goal[k]), sub(hung[k], held[k]), 1.0), *w)
        })).collect();
        // Around a breast, up to her collarbone, her armpit and between them, it all goes over into skin that stays.
        self.evens(body, &mut way, EDGE_ROUNDS, &body.soft.iter().map(|s| 1.0 - ease((s - EDGE.0) / (EDGE.1 - EDGE.0))).collect::<Vec<f32>>());
        between(body, x[0], &mut way, [up, front]);
        self.keeps(body, (x[0], face, free), &mut way, carried == [[0.0; 2]; 2] && !aside, seconds, evens, [up, front]);
        // What an arm presses together in one part of a breast swells the rest of it: she keeps her size.
        let mut whole = [1e-6f32; 2];
        size.iter().zip(&f.sides).for_each(|(s, side)| whole[*side] += s);
        let from = body.middle(x[0]);
        let mut lost = if self.carried() > 0.0 { self.taken } else { [0.0; 2] };
        for face in body.level.faces.iter().filter(|c| c.iter().all(|i| (*i as usize) < way.len())) {
            let [a, b, c] = face.map(|i| sub(x[0][i as usize], from));
            let [p, q, r] = face.map(|i| sub(add(x[0][i as usize], way[i as usize], 1.0), from));
            lost[usize::from(body.left[face[0] as usize])] += dot(cross(a, b), c) - dot(cross(p, q), r);
        }
        let carried = self.carried();
        let (soon, most) = if carried > 0.0 { CARRIED_SWELLS } else { (SWELLS, MOST_SWELL.1) };
        for (side, swell) in self.swells.iter_mut().enumerate() {
            // Let go it needs that room no longer. On its way up onto the arm nothing is known yet.
            *swell = if gives_way[side] && carried == 0.0 && self.falls[side] <= 0.0 { (*swell + soon * seconds * lost[side] / whole[side]).clamp(0.0, most) } else if self.falls[side] > 0.0 { *swell * (-25.0 * seconds).exp() } else if carried > 0.0 && (self.carries[0][side].max(self.carries[1][side]) < 1.0 || farthest > STILL_UP) { *swell } else if carried > 0.0 || lost[side] > PRESSED * whole[side] {
                // Near enough it stays, or it would never lie still.
                let by = lost[side] / whole[side];
                if by.abs() < NEAR_ENOUGH { *swell } else { (*swell + soon * seconds * by).clamp(MOST_SWELL.0, most) }
            } else { *swell * (-6.0 * seconds).exp() };
        }
        way
    }

    #[cfg(test)]
    pub(super) fn points(&self, f: &Flesh, i: usize) -> String {
        f.skin[i].iter().max_by(|a, b| a.1.total_cmp(&b.1)).map_or("none".into(), |(k, w)| { let k = *k as usize; format!("{} points, nearest {w:.2} side {} soft {:.2} held {:?} goal {:?} at {:?}", f.skin[i].len(), f.side[k], f.soft[k], self.held[k], self.goal[k], self.at[k]) })
    }

    /// How far each place of the skin would go if the flesh were just where it belongs.
    #[cfg(test)]
    pub(super) fn belongs(&self, f: &Flesh) -> Vec<V> {
        if self.lain.is_empty() { vec![[0.0; 3]; f.skin.len()] } else { self.lain.clone() }
    }

    /// How far each ball is from where it belongs, and which arms carry it.
    #[cfg(test)]
    pub(super) fn balls(&self) -> ([V; 2], [[f32; 2]; 2]) {
        (self.aside.off(), self.carries)
    }

    /// Whether an arm carries or moves a breast, 0 to 1.
    pub(super) fn pressed(&self) -> f32 { self.pressed }
    #[cfg(test)]
    pub(super) fn pressed_way(&self, part: usize, side: usize) -> (V, f32) { self.aside.way(part, side) }
    #[cfg(test)]
    pub(super) fn comes(&self) -> f32 { self.comes }
    #[cfg(test)]
    pub(super) fn wholes(&self) -> f32 { self.whole }

    /// What the flesh of each breast holds now, and as the bones hold it (cubic metres).
    #[cfg(test)]
    pub(super) fn holds(&self, f: &Flesh) -> [[f32; 2]; 2] {
        [&self.at, &self.held].map(|at| { let mut v = [0.0f32; 2]; f.cells.iter().zip(&f.sides).for_each(|(c, s)| { let [a, b, c, d] = c.map(|i| at[i as usize]); v[*s] += six(a, b, c, d) / 6.0; }); v })
    }

    #[cfg(test)]
    pub(super) fn size(&self, f: &Flesh) -> String {
        let all = |at: &[V]| { let mut v = [0.0f32; 2]; let mut turned = 0; f.cells.iter().zip(&f.sides).for_each(|(c, s)| { let [a, b, c, d] = c.map(|i| at[i as usize]); let k = six(a, b, c, d); v[*s] += k / 6e-6; turned += usize::from(k < 0.0); }); (v.map(|v| v.round()), turned) };
        let far = |s: usize| (0..self.goal.len()).filter(|&i| f.side[i] == s).map(|i| long(sub(self.goal[i], self.held[i]))).fold(0.0f32, f32::max);
        let off = |s: usize| (0..self.goal.len()).filter(|&i| f.side[i] == s).map(|i| long(sub(self.goal[i], self.at[i]))).fold(0.0f32, f32::max);
        let span = |s: usize, c: usize, soft: f32| (0..self.goal.len()).filter(|&i| f.side[i] == s && f.soft[i] >= soft).map(|i| self.held[i][c]).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        format!("carries {:?} goals {:?} off {:?} x {:?} y {:?} z {:?} ribs {:?}; {} points {} ties {} cells, as held {:?} now {:?} swells {:?}", self.carries, [far(0), far(1)], [off(0), off(1)], [span(0, 0, 0.5), span(1, 0, 0.5)], [span(0, 1, 0.5), span(1, 1, 0.5)], [span(0, 2, 0.5), span(1, 2, 0.5)], [span(0, 1, 0.0), span(1, 1, 0.0)], f.made.len(), f.ties.len(), f.cells.len(), all(&self.goal), all(&self.at), self.swells)
    }

    /// How far an arm carries a breast, 0 to 1.
    pub(super) fn carried(&self) -> f32 {
        ease(self.carries.iter().flatten().copied().fold(0.0, f32::max))
    }

    /// How much of a press this part of a hand leaves to the skin of each breast: none for an arm that carries it.
    pub(super) fn leaves(&self, part: usize) -> [f32; 2] {
        self.carries[part / PER_SIDE_PIECES].map(|c| 1.0 - ease(c))
    }

    #[cfg(test)]
    pub(super) fn squeezed(&self) -> [V; 2] {
        self.aside.squeezed()
    }

    #[cfg(test)]
    pub(super) fn meets(&self) -> [[Meets; 2]; 2] {
        self.meets
    }

    /// Skin that turns away from this part of a hand is on the far side of the breast: that is not pressed by it.
    pub(super) fn behind(&self, part: usize, side: usize, face: V) -> bool {
        let (way, on) = self.aside.way(part, side);
        dot(face, way) * on > FAR_SIDE
    }

    /// Evens out how far her skin goes, from one place to the next, each by its share (empty: all of it).
    fn evens(&self, body: &Body, lain: &mut Vec<V>, rounds: usize, shares: &[f32]) {
        if lain.is_empty() {
            return;
        }
        let who: Vec<(usize, &[u32], f32)> = body.level.near.iter().zip(&body.flesh.skin).enumerate().filter(|(_, (n, h))| !n.is_empty() && !h.is_empty()).map(|(i, (n, _))| (i, &n[..], shares.get(i).map_or(0.75, |s| 0.75 * s) / n.len() as f32)).collect();
        let mut next = lain.clone();
        for _ in 0..rounds {
            for (i, near, share) in &who {
                let sum = near.iter().fold([0.0f32; 3], |a, k| { let w = lain[*k as usize]; [a[0] + w[0], a[1] + w[1], a[2] + w[2]] });
                let own = lain[*i];
                let keeps = 1.0 - share * near.len() as f32;
                next[*i] = [own[0] * keeps + sum[0] * share, own[1] * keeps + sum[1] * share, own[2] * keeps + sum[2] * share];
            }
            std::mem::swap(lain, &mut next);
        }
    }

    /// In a swing her breasts lean over and their skin with them: what they hold stays the same all the time.
    #[allow(clippy::too_many_arguments)]
    fn keeps(&mut self, body: &Body, (x, face, free): (&[V], &[V], &[f32]), way: &mut [V], swings: bool, seconds: f32, evens: f32, axes: [V; 2]) {
        let ribs = body.ribs(x, axes);
        let both = |v: [f32; 2]| v[0] + v[1];
        let first = self.whole == 0.0;
        self.ribs = if first { ribs } else { add(self.ribs, sub(ribs, self.ribs), evens) };
        let holds = both(body.over(self.ribs, x, axes));
        self.whole = if first { holds } else { self.whole + (holds - self.whole) * evens };
        let comes = |i: usize, by: f32| add(way[i], face[i], by * body.breast[i] * free[i]);
        let with = |by: f32| both(body.over(self.ribs, &(0..x.len()).map(|i| add(x[i], comes(i, by), 1.0)).collect::<Vec<V>>(), axes));
        let to = if swings {
            let now = with(0.0);
            let more = (with(0.002) - now) / 0.002;
            if more > 1e-4 { ((self.whole - now) / more).clamp(-COMES, COMES) } else { 0.0 }
        } else { 0.0 };
        self.comes += (to - self.comes) * (1.0 - (-seconds / COMES_S).exp());
        if self.comes.abs() > 1e-5 {
            let by = self.comes;
            way.iter_mut().enumerate().for_each(|(i, w)| *w = add(*w, face[i], by * body.breast[i] * free[i]));
        }
    }

    /// How much quicker each breast swings than one of `LARGE`, by what it holds as it hangs (`size`: six times each cell).
    fn quick(&self, f: &Flesh, size: &[f32]) -> [f32; 2] {
        let mut whole = [0.0f32; 2];
        size.iter().zip(&f.sides).for_each(|(s, side)| whole[*side] += s / 6.0);
        whole.map(|w| (LARGE / w.max(1e-5)).sqrt().clamp(QUICK.0, QUICK.1))
    }

    /// How much of what goes in on her comes out beside it: all of it by a press, nothing in a free swing.
    pub(super) fn dents(&self) -> f32 {
        (1.0 - self.whole()) * self.pressed
    }

    /// How far a breast is moved as a whole by an arm: what goes in there does not come out beside it.
    pub(super) fn whole(&self) -> f32 {
        if self.laid.is_empty() { self.carried() } else { 1.0 }
    }

    /// Skin that belongs outside this part of a hand gets there with the flesh under it: nothing holds it back.
    pub(super) fn clears(&self, part: usize, side: usize, i: usize, ends: [V; 2], r: f32) -> bool {
        self.aside.way(part, side).1 > 0.0 && self.laid.get(i).is_some_and(|p| long(from_line(*p, ends).0) > CLEARS * r)
    }

    /// Which arms lie beneath which breast, and for how long.
    fn lift(&mut self, f: &Flesh, held: &[V], arms: &[Option<Arm>; 2], seconds: f32, axes: [V; 2]) {
        for side in 0..2 {
            let Some(b) = f.breast(held, side, axes) else { continue };
            // How deep each arm is behind the front of the breast, and how far it can carry it from its way and height.
            let xs = || (1..6).map(|x| b.across.0 + (b.across.1 - b.across.0) * x as f32 / 6.0);
            let high = |v: f32| (v - b.up.0) / (b.up.1 - b.up.0);
            let behind = |v: f32| (b.front - v) / (b.front - b.ribs);
            let seen = [0, 1].map(|k| arms[k].as_ref().map_or((0.0, 0.0, 0.0, 0.0), |arm| {
                xs().fold((0.0f32, 0.0f32, 0.0f32, 0.0f32), |best, x| {
                    let (at, r, past) = arm.at(x);
                    let (high, deep) = (high(at[0]), behind(at[1]));
                    let can = (1.0 - ease(past / 0.02)) * (1.0 - ease((high - BENEATH.0) / (BENEATH.1 - BENEATH.0))) * ease((at[0] + r - b.up.0) / 0.02) * arm.level;
                    if can * deep > best.0 * best.1 { (deep, can, 1.0 - ease((high - ALONE.0) / (ALONE.1 - ALONE.0)), 1.0 - ease((high - LOW.0) / (LOW.1 - LOW.0))) } else { best }
                })
            }));
            for k in 0..2 {
                // Seen in the middle of the breast, or as near to that as the arm gets.
                let middle = 0.5 * (b.across.0 + b.across.1);
                let near = arms[k].as_ref().and_then(|arm| {
                    let near = xs().filter_map(|x| { let (at, _, past) = arm.at(x); (past < 0.02).then(|| (high(at[0]), behind(at[1]), if arm.fast.is_finite() { (high(at[0]) - high(arm.was(x))) / seconds } else { f32::INFINITY }, (x - middle).abs())) });
                    near.filter(|n| n.0 > APART_FROM.0 && n.0 < APART_FROM.1 && n.1 > APART_FROM.2).min_by(|a, b| a.3.total_cmp(&b.3)).map(|n| (n.0, n.1, n.2))
                });
                let shelf = self.meets[1 - k][side] == Meets::Beneath && arms[k].as_ref().is_some_and(|a| a.level > 0.5);
                let m = &mut self.meets[k][side];
                *m = match (*m, near) {
                    (_, None) => Meets::Nowhere,
                    (Meets::Beneath, Some((high, _, _))) if shelf && high < CROSSED.0 => Meets::Beneath,
                    (Meets::Beneath, Some((high, _, _))) => if high > MEETS.1 || high > MEETS.0 && arms[k].as_ref().is_some_and(|a| a.level < 0.3) { Meets::Before } else { Meets::Beneath },
                    (Meets::Before, Some((high, _, _))) if shelf && high < CROSSED.1 => Meets::Beneath,
                    (Meets::Before, Some((high, deep, rises))) => if high.max(high + rises * SOON_S) < MEETS.2 && deep > 0.0 { Meets::Beneath } else { Meets::Before },
                    (Meets::Nowhere, Some((high, _, rises))) if shelf && high < CROSSED.0 && rises > 0.5 => Meets::Beneath,
                    (Meets::Nowhere, Some((high, deep, rises))) => {
                        let soon = high + rises * SOON_S;
                        if high < SCOOPS.0 && deep > SCOOPS.1 || deep > UNDER_FROM && high.max(soon) < MEETS.0 { Meets::Beneath } else if high >= MEETS.0 { Meets::Before } else { Meets::Nowhere }
                    }
                };
            }
            let from = |deep: f32, r: (f32, f32)| ease((deep - r.0) / (r.1 - r.0));
            let deep = seen.map(|(deep, can, _, low)| (from(deep, BEHIND_FRONT) + low * (from(deep, LOW_FRONT) - from(deep, BEHIND_FRONT))) * can);
            let own = [0, 1].map(|k| if self.meets[k][side] == Meets::Beneath { deep[k] * seen[k].2.max(ease(deep[1 - k] / TAKES.0)) } else { 0.0 });
            #[cfg(test)]
            for k in 0..2 {
                self.seen[k][side] = arms[k].as_ref().map_or([0.0; 5], |arm| {
                    let (at, _, past) = arm.at(0.5 * (b.across.0 + b.across.1));
                    [(at[0] - b.up.0) / (b.up.1 - b.up.0), (b.front - at[1]) / (b.front - b.ribs), arm.level, arm.fast / seconds, past * 1e3]
                });
            }
            for k in 0..2 {
                let both = if self.meets[1 - k][side] == Meets::Beneath && arms[k].as_ref().is_some_and(|a| a.level > 0.5) { 1.0 } else { from(seen[k].0, BOTH) };
                let to = if self.meets[k][side] == Meets::Beneath { own[k].max(both * seen[k].1 * own[1 - k]) } else { 0.0 };
                let c = &mut self.carries[k][side];
                let to = if to > if *c > 0.5 { TAKES.1 } else { TAKES.0 } { 1.0 } else { 0.0 };
                let fast = arms[k].as_ref().map_or(0.0, |a| ease((a.fast / seconds - FAST.0) / (FAST.1 - FAST.0)));
                let comes = CARRIES_S + (CARRIES_FAST_S - CARRIES_S) * fast;
                *c += (to - *c).clamp(-seconds / CARRIES_S, seconds / comes);
            }
        }
    }
}

/// An arm from the elbow over the wrist to the fingers, up, forward and across her.
struct Arm {
    at: [V; 3],
    from: [V; 3],
    /// How level it is, 0 to 1, and how far it went in this frame (no end: further than is known).
    level: f32,
    fast: f32,
}

/// Where a breast is, up, forward and across her.
struct Breast {
    up: (f32, f32),
    across: (f32, f32),
    front: f32,
    ribs: f32,
}

impl Arm {
    fn of(hands: &[Hand], arm: usize, up: V, front: V) -> Option<Arm> {
        let part = |k: usize| hands.iter().find(|h| h.part == arm * PER_SIDE_PIECES + k);
        let fore = part(0)?;
        let fingers = part(11).map_or([fore.was[1], fore.now[1]], |h| [h.was[1], h.now[1]]);
        let line = unit(sub(fore.now[1], fore.now[0]));
        let aside = cross(up, front);
        let level = (1.0 - ease((dot(line, up).abs() - LEVEL.0) / (LEVEL.1 - LEVEL.0))) * ease((dot(line, aside).abs() - 0.2) / 0.2);
        let fast = if fore.leaps { f32::INFINITY } else { [0, 1].map(|e| long(sub(fore.now[e], fore.was[e]))).into_iter().fold(0.0, f32::max) };
        let seen = |p: V| [dot(p, up), dot(p, front), dot(p, aside)];
        Some(Arm { at: [fore.now[0], fore.now[1], fingers[1]].map(seen), from: [fore.was[0], fore.was[1], fingers[0]].map(seen), level, fast })
    }

    /// How high its middle was there one frame ago.
    fn was(&self, x: f32) -> f32 {
        Arm { at: self.from, ..*self }.at(x).0[0]
    }

    /// Its middle where it crosses this far across her, how thick it is there, and how far past its end that is.
    fn at(&self, x: f32) -> (V, f32, f32) {
        [0, 1].map(|k| {
            let (a, b) = (self.at[k], self.at[k + 1]);
            let way = b[2] - a[2];
            let t = if way.abs() > 1e-4 { ((x - a[2]) / way).clamp(0.0, 1.0) } else { 0.0 };
            let on = add(a, sub(b, a), t);
            let r = [0.030, 0.030, PALM];
            (on, r[k] + (r[k + 1] - r[k]) * t.min(1.0), (on[2] - x).abs())
        }).into_iter().min_by(|a, b| a.2.total_cmp(&b.2)).unwrap()
    }
}

/// From the nearest point of a line to `p`, and where along it that is.
pub(super) fn from_line(p: V, ends: [V; 2]) -> (V, f32) {
    let line = sub(ends[1], ends[0]);
    let t = (dot(sub(p, ends[0]), line) / dot(line, line).max(1e-12)).clamp(0.0, 1.0);
    (sub(p, add(ends[0], line, t)), t)
}

/// The way out of an arm that carries: never down.
pub(super) fn over(way: V, up: V) -> V {
    add(way, up, -2.0 * dot(way, up).min(0.0))
}

impl Fat {
    /// A breast swings less and less towards its top, and the skin above it is moved by what hangs on it, less still.
    fn upper(&mut self, f: &Flesh, goal: &mut [V], seconds: f32) {
        for side in 0..2 {
            let (sum, many) = (0..goal.len()).filter(|&i| f.side[i] == side && f.main[i] > 0.8).fold(([0.0; 3], 0.0), |a, i| (add(a.0, goal[i], 1.0), a.1 + 1.0));
            if many < 1.0 {
                continue;
            }
            let now = sum.map(|v| v / many);
            let hangs = self.hangs[side].get_or_insert(now);
            *hangs = add(*hangs, sub(now, *hangs), 1.0 - (-seconds / HANGS_S).exp());
            let swing = sub(now, *hangs);
            // On an arm it goes as one.
            let free = 1.0 - ease(self.carries[0][side].max(self.carries[1][side]));
            (0..goal.len()).filter(|&i| f.side[i] == side).for_each(|i| goal[i] = add(goal[i], swing, -f.fades[i] * free));
            let swing = swing.map(|v| v * UPPER * (MOST_UPPER / long(swing).max(1e-6)).min(1.0));
            (0..goal.len()).filter(|&i| f.side[i] == side).for_each(|i| goal[i] = add(goal[i], swing, f.rides[i]));
        }
    }
}

impl Flesh {
    /// How thick the fat is below, in front of and above the ball of each breast, and how far behind it her ribs are (metres).
    #[cfg(test)]
    pub(super) fn fat_around(&self, bones: &[Place], skin: &[V], breast: &[f32], left: &[bool]) -> [[f32; 4]; 2] {
        let at: Vec<V> = self.made.iter().zip(&self.holds).map(|(p, h)| h.iter().fold([0.0; 3], |a, (b, s)| add(a, bones[*b as usize].point(*p), *s))).collect();
        let [up, front] = self.axes(&bones[0]);
        let across = cross(up, front);
        [0, 1].map(|side| {
            let mine: Vec<usize> = (0..at.len()).filter(|&i| self.side[i] == side && self.main[i] > 0.05).collect();
            let ball: Vec<V> = mine.iter().filter(|&&i| self.ball[i] > 0.5).map(|&i| at[i]).collect();
            let c = ball.iter().fold([0.0; 3], |a, p| add(a, *p, 1.0 / ball.len() as f32));
            // Along a line through its middle.
            let off = |p: V, way: V| { let d = sub(p, c); long(add(d, way, -dot(d, way))) };
            let far = |ps: &mut dyn Iterator<Item = V>, way: V| ps.filter(|p| off(*p, way) < 0.02).map(|p| dot(sub(p, c), way)).fold(0.0f32, f32::max);
            let skins = || (0..skin.len()).filter(|&i| usize::from(left[i]) == side && breast[i] > 0.02).map(|i| skin[i]);
            let _ = across;
            let [down, ahead, above] = [up.map(|v| -v), front, up].map(|w| far(&mut skins(), w) - far(&mut ball.iter().copied(), w));
            let back = front.map(|v| -v);
            [down, ahead, above, far(&mut mine.iter().map(|&i| at[i]), back) - far(&mut ball.iter().copied(), back)]
        })
    }

    #[cfg(test)]
    pub(super) fn whole(&self, bones: &[Place]) -> [f32; 2] {
        let at: Vec<V> = self.made.iter().zip(&self.holds).map(|(p, h)| h.iter().fold([0.0; 3], |a, (b, s)| add(a, bones[*b as usize].point(*p), *s))).collect();
        let mut all = [0.0; 2];
        self.cells.iter().zip(&self.sides).for_each(|(c, s)| { let [a, b, c, d] = c.map(|i| at[i as usize]); all[*s] += six(a, b, c, d) / 6.0; });
        all
    }

    /// Up and forward of her body as made, where her ribs are now.
    pub(super) fn axes(&self, ribs: &Place) -> [V; 2] {
        [[0.0, 0.0, 1.0], [0.0, self.front, 0.0]].map(|v| unit(ribs.way(v)))
    }

    fn breast(&self, at: &[V], side: usize, [up, front]: [V; 2]) -> Option<Breast> {
        let aside = cross(up, front);
        let edge = |way: V, soft: f32| (0..at.len()).filter(|&i| self.side[i] == side && self.main[i] > soft).map(|i| dot(at[i], way)).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        let (sum, many) = (0..at.len()).filter(|&i| self.side[i] == side && self.ball[i] == 0.0 && self.main[i] < 0.1 && self.soft[i] < 0.1).fold((0.0, 0.0f32), |a, i| (a.0 + dot(at[i], front), a.1 + 1.0));
        let b = Breast { up: edge(up, 0.5), across: edge(aside, 0.5), front: edge(front, 0.5).1, ribs: sum / many.max(1.0) };
        (many > 0.0 && b.up.0 < b.up.1 && b.ribs < b.front).then_some(b)
    }

    /// Where the points of a breast belong while arms carry it, and how far each place of her skin goes for it. In cuts across her the outline of what is held, from below her
    /// collarbone over the breast to where it meets her ribs, goes over into the outline of what lies on the arms, which
    /// holds as much: the flesh inside goes along with the outline around it.
    fn carry(&self, goal: &mut [V], (skin, [breast, soft], left): (&[V], [&[f32]; 2], &[bool]), bones: &[Place], arms: &[Option<Arm>; 2], carries: [[f32; 2]; 2], [up, front]: [V; 2]) -> Vec<V> {
        if carries == [[0.0; 2]; 2] {
            return Vec::new();
        }
        let mut lain = vec![[0.0; 3]; skin.len()];
        let aside = cross(up, front);
        let to = |p: V| [dot(p, up), dot(p, front), dot(p, aside)];
        let around: Vec<V> = self.around.iter().map(|(p, h)| to(h.iter().fold([0.0; 3], |a, (b, s)| add(a, bones[*b as usize].point(*p), *s)))).collect();
        let hers: [Vec<(V, f32)>; 2] = [0, 1].map(|side| (0..skin.len()).filter(|&k| usize::from(left[k]) == side && breast[k] > 0.02).map(|k| (to(skin[k]), breast[k])).collect());
        let across = [0, 1].map(|s| hers[s].iter().filter(|q| q.1 > 0.5).map(|q| q.0[2]).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v))));
        let collar = to(bones[0].point([0.0, 0.0, super::super::shape::COLLAR]))[0];
        for side in (0..2).filter(|&s| carries[0][s].max(carries[1][s]) > 0.0 && !hers[s].is_empty()) {
            let other = if hers[1 - side].is_empty() { across[side] } else { across[1 - side] };
            let inner = if across[side].0 + across[side].1 < other.0 + other.1 { across[side].1 } else { across[side].0 };
            let Some(lies) = Lies::of(&hers[side], &around, (inner, collar), 1.0, [0, 1].map(|k| arms[k].as_ref().map(|a| (a, carries[k][side])))) else { continue };
            for i in (0..goal.len()).filter(|&i| self.side[i] == side && self.soft[i] > 0.0) {
                // What hangs on the ribs stays there.
                let goes = lies.way(to(goal[i]), NEAR_OUTLINE.1).map(|v| v * ease(self.soft[i] / ROOT));
                goal[i] = add(add(add(goal[i], up, goes[0]), front, goes[1]), aside, goes[2]);
            }
            for i in (0..skin.len()).filter(|&i| usize::from(left[i]) == side && !self.skin[i].is_empty()) {
                // Skin at her ribs too goes out of the way of an arm.
                let p = to(skin[i]);
                let goes = lies.way(p, NEAR_OUTLINE.0).map(|v| v * ease(soft[i] / ROOT).max(lies.past(p)) * ease(soft[i] * 4.0));
                lain[i] = add(add(up.map(|v| v * goes[0]), front, goes[1]), aside, goes[2]);
            }
        }
        lain
    }
}

/// Points of half an outline: from her upper chest to the tip of the breast, and from there under it back to her ribs.
const HALF: usize = 17;
/// Forward and up.
type Flat = [f32; 2];
type Outline = [Flat; 2 * HALF];

/// One cut through a breast that an arm carries: how far the arms carry it here, its outline and how far that goes.
struct Cut {
    on: f32,
    /// The back of the arms and their top.
    behind: f32,
    top: f32,
    held: Outline,
    goes: Outline,
}

/// How a breast lies on arms.
struct Lies {
    cuts: Vec<Cut>,
    from: f32,
    apart: f32,
    inner: f32,
    /// From there to its outer edge, and how far that goes out.
    width: f32,
    wider: f32,
    /// An upper arm beside it: only in front of this there is room to the side.
    room: f32,
}

/// Right between her breasts skin lies on her breastbone: it slides up along it with them, but does not come forward as a web
/// from one to the other. So far from the middle (metres), and this share of it is left.
const VALLEY: f32 = 0.070;
const VALLEY_LEFT: f32 = 0.2;
/// And so much less far up it goes, right in the middle.
const VALLEY_STAYS: f32 = 0.2;

fn between(body: &Body, held: &[V], way: &mut [V], [up, front]: [V; 2]) {
    let at = |i: usize| body.level.places[i].0[0].abs();
    let mut line: Vec<Flat> = (0..held.len()).filter(|&i| at(i) < 0.005).map(|i| [dot(held[i], up), dot(held[i], front)]).collect();
    if line.len() < 4 {
        return;
    }
    line.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let bone = |z: f32| {
        let k = line.partition_point(|p| p[0] < z).clamp(1, line.len() - 1);
        let (a, b) = (line[k - 1], line[k]);
        a[1] + (b[1] - a[1]) * ((z - a[0]) / (b[0] - a[0]).max(1e-4)).clamp(0.0, 1.0)
    };
    for i in 0..way.len() {
        if at(i) >= VALLEY || way[i] == [0.0; 3] {
            continue;
        }
        let there = add(held[i], way[i], 1.0);
        // As far before the bone as it was where it came from.
        let own = (dot(held[i], front) - bone(dot(held[i], up))).max(0.0);
        let more = dot(there, front) - bone(dot(there, up)) - own;
        if more > 0.0 {
            way[i] = add(way[i], front, -more * (1.0 - VALLEY_LEFT) * ease(1.0 - at(i) / VALLEY));
        }
        // It slides up less far than they go.
        way[i] = add(way[i], up, -dot(way[i], up).max(0.0) * VALLEY_STAYS * ease(1.0 - 2.0 * at(i) / VALLEY));
    }
}

fn mix(a: Flat, b: Flat, t: f32) -> Flat {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn off(a: Flat, b: Flat) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Points of a round line from `a` to `d` that sets out to `b` and comes in from `c`.
fn round(a: Flat, b: Flat, c: Flat, d: Flat, many: usize, out: &mut Vec<Flat>) {
    for k in 1..=many {
        let t = k as f32 / many as f32;
        let (p, q, r) = (mix(a, b, t), mix(b, c, t), mix(c, d, t));
        out.push(mix(mix(p, q, t), mix(q, r, t), t));
    }
}

/// `HALF` points evenly along a line.
fn evenly(line: &[Flat], out: &mut [Flat]) {
    let whole: f32 = line.windows(2).map(|w| off(w[0], w[1])).sum();
    let (mut k, mut gone) = (0, 0.0);
    let last = out.len() - 1;
    for (n, o) in out.iter_mut().enumerate() {
        let at = whole * n as f32 / last as f32;
        while k + 2 < line.len() && gone + off(line[k], line[k + 1]) < at {
            gone += off(line[k], line[k + 1]);
            k += 1;
        }
        *o = mix(line[k], line[k + 1], ((at - gone) / off(line[k], line[k + 1]).max(1e-6)).clamp(0.0, 1.0));
    }
}

/// The area between an outline and a point behind it.
fn area(line: &[Flat], from: Flat) -> f32 {
    line.windows(2).map(|w| 0.5 * ((w[0][1] - from[1]) * (w[1][0] - from[0]) - (w[0][0] - from[0]) * (w[1][1] - from[1]))).sum()
}

/// The arms under one cut: the front of them (forward, up, how thick), their top, and how far they carry it.
struct Under {
    front: f32,
    up: f32,
    r: f32,
    top: f32,
    behind: f32,
    on: f32,
    /// Taken away from under it, 0 to 1: it falls as it is and does not hang over them any more.
    drops: f32,
}

impl Under {
    fn of(arms: &[Option<(&Arm, f32)>; 2], x: f32) -> Under {
        let all = arms.each_ref().map(|a| a.as_ref().filter(|a| a.1 > 0.0).map(|(arm, carries)| {
            let (at, r, past) = arm.at(x);
            (at, r + SKIN, carries * (1.0 - ease(past / ENDS)))
        }));
        let on = all.iter().flatten().map(|a| a.2).fold(0.0, f32::max);
        // The one in front counts, but none before it carries.
        let (mut u, mut sum) = (Under { front: 0.0, up: 0.0, r: 0.0, top: -9.0, behind: 9.0, on, drops: 0.0 }, 0.0);
        for (at, r, on) in all.iter().flatten() {
            let w = on.max(1e-4) * (at[1] / 0.012).exp();
            (u.front, u.up, u.r, sum) = (u.front + at[1] * w, u.up + at[0] * w, u.r + r * w, sum + w);
            u.top = u.top.max(at[0] + r - (1.0 - on) * 0.25);
            u.behind = u.behind.min(at[1] - r + (1.0 - on) * 0.1);
        }
        if sum > 0.0 { (u.front, u.up, u.r) = (u.front / sum, u.up / sum, u.r / sum); }
        u.top = u.top.max(u.up + u.r);
        u.drops = arms.iter().flatten().filter(|a| a.1 > 0.0).map(|(arm, _)| ease((arm.was(x) - arm.at(x).0[0] - DROPS.0) / DROPS.1)).fold(1.0, f32::min);
        u
    }

    /// The outline of a breast that lies on them, `full` of flesh (0..1; over 1 it only stands out further): a slope from her
    /// upper chest to a round front, which hangs down a little before the arm, over the arm, and back to her ribs.
    fn outline(&self, held: &Outline, full: f32, (ribs, out): (f32, f32), line: &mut Vec<Flat>, to: &mut Outline) {
        let (begins, ends) = (held[0], held[2 * HALF - 1]);
        let k = full.min(1.0);
        let hangs = HANGS.0 + HANGS.1 * k;
        let low = ribs + (out - ribs) * STANDS.0;
        let far = (low + (out + STANDS.1 - low) * k + (full - 1.0).max(0.0) * 0.1).max(self.front + self.r + 0.025);
        let arm = self.up + self.r;
        let tip = [far, (arm - 0.25 * hangs).min(begins[1] - 0.02)];
        let chest = { let d = [held[4][0] - begins[0], held[4][1] - begins[1]]; let l = d[0].hypot(d[1]).max(1e-6); [d[0] / l, d[1] / l] };
        let way = mix(chest, [1.0, -0.1], k * FULL);
        let by = SETS_OUT * off(tip, begins) / way[0].hypot(way[1]).max(1e-6);
        line.clear();
        line.push(begins);
        round(begins, [begins[0] + by * way[0], begins[1] + by * way[1]], [tip[0], tip[1] + (begins[1] - tip[1]) * (0.4 + STEEPER * k)], tip, 20, line);
        evenly(line, &mut to[..HALF]);
        line.clear();
        line.push(tip);
        let half = 0.5 * (far - self.front - self.r);
        let deep = [self.front + self.r + half, arm - hangs];
        round(tip, [tip[0], tip[1] - 0.55 * (tip[1] - deep[1])], [deep[0] + 0.55 * half, deep[1]], deep, 7, line);
        // Where it comes to the arm, from there around that and back.
        let turn = ((hangs - self.r) / self.r).clamp(-1.0, 0.5);
        let flat = (1.0 - turn * turn).sqrt();
        let on = [self.front + self.r * flat, self.up - self.r * turn];
        let by = 0.5 * (on[1] - deep[1]).max(0.0);
        round(deep, [deep[0] - 0.55 * half, deep[1]], [on[0] - turn * by, on[1] - flat * by], on, 7, line);
        let from = -turn.asin();
        for s in 1..=7 {
            let a = from + (0.25 * TAU - from) * s as f32 / 7.0;
            line.push([self.front + self.r * a.cos(), self.up + self.r * a.sin() + (self.top - arm) * s as f32 / 7.0]);
        }
        if self.front > ribs + 0.005 { line.push([ribs, self.top - 0.006]); }
        line.push(ends);
        evenly(line, &mut to[HALF..]);
    }

    /// The outline of a breast that lies on top of them as a whole, `full` of flesh (0..1): round from below her collarbone to
    /// its front, most so in the middle of the breast (`mid`, 0..1), and from there back to the arm it lies on, over whose
    /// front it only leans.
    fn on_top(&self, held: &Outline, full: f32, mid: f32, (ribs, out): (f32, f32), line: &mut Vec<Flat>, to: &mut Outline) {
        let (begins, ends) = (held[0], held[2 * HALF - 1]);
        let arm = self.up + self.r;
        let low = (arm - LEANS * full).min(begins[1] - 0.05);
        let far = out.max(self.front + self.r + 0.01);
        let tip = [far, low + TIP * (begins[1] - low)];
        let down = (begins[1] - tip[1]).atan2(tip[0] - begins[0]);
        let a = -(down - ROUND.0 - (ROUND.1 - ROUND.0) * mid).max(FLAT);
        let by = 0.45 * off(tip, begins);
        line.clear();
        line.push(begins);
        round(begins, [begins[0] + by * a.cos(), begins[1] + by * a.sin()], [far, tip[1] + 0.6 * (begins[1] - tip[1])], tip, 20, line);
        evenly(line, &mut to[..HALF]);
        line.clear();
        line.push(tip);
        // Where it comes to the arm, from there around that and back.
        let turn = ((arm - low - self.r) / self.r).clamp(-1.0, 0.5);
        let on = [self.front + self.r * (1.0 - turn * turn).sqrt(), self.up - self.r * turn];
        let corner = (1.1 * (tip[1] - low)).min(0.8 * (far - on[0])).max(0.0);
        let corner = if low < on[1] - 0.001 { corner.min(0.5 * (far - on[0])) } else { corner };
        let deep = [far - corner, low.min(on[1])];
        round(tip, [far, tip[1] - 0.6 * (tip[1] - low)], [far - 0.4 * corner, deep[1]], deep, 10, line);
        round(deep, [deep[0] - 0.55 * (deep[0] - on[0]), deep[1]], [on[0], on[1] - 0.5 * (on[1] - deep[1])], on, 5, line);
        let from = -turn.asin();
        for s in 1..=7 {
            let a = from + (0.25 * TAU - from) * s as f32 / 7.0;
            line.push([self.front + self.r * a.cos(), self.up + self.r * a.sin() + (self.top - arm) * s as f32 / 7.0]);
        }
        if self.front > ribs + 0.005 { line.push([ribs, self.top - 0.006]); }
        line.push(ends);
        evenly(line, &mut to[HALF..]);
    }
}

impl Lies {
    /// All seen up, forward and across. `skin`: hers on this breast and how much it is breast. `around`: the skin around it.
    /// `collar`: how far up her fat goes. `size`: how much more than it held it has to hold there to come out as large.
    fn of(skin: &[(V, f32)], around: &[V], (inner, collar): (f32, f32), size: f32, arms: [Option<(&Arm, f32)>; 2]) -> Option<Lies> {
        let edge = |k: usize| skin.iter().filter(|q| q.1 > 0.5).map(|q| q.0[k]).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        let (high, deep, across) = (edge(0), edge(1), edge(2));
        let (sum, many) = skin.iter().filter(|q| q.1 < 0.2).fold((0.0, 0.0f32), |a, q| (a.0 + q.0[1], a.1 + 1.0));
        let ribs = sum / many.max(1.0);
        if many < 5.0 || !(high.1 - high.0 > 0.02 && deep.1 - ribs > 0.02 && across.1 - across.0 > 0.02) {
            return None;
        }
        let apart = (across.1 - across.0) / (CUTS + 1) as f32;
        let from = across.0 + apart;
        let x = |c: usize| from + apart * c as f32;
        // Her upper chest as a plane: how far forward it is.
        let near: Vec<V> = around.iter().copied().filter(|q| q[0] > high.1 + 0.005 && q[0] < high.1 + 0.1 && q[1] > ribs - 0.1 && (across.0..across.1).contains(&q[2])).map(|q| [q[2], q[1], q[0]]).collect();
        let chest = if near.len() < 8 { [ribs - STEEP * high.1, 0.0, STEEP] } else { plane(&near) };
        let chest = if (-1.6..-0.4).contains(&chest[2]) { chest } else { [ribs - STEEP * high.1, 0.0, STEEP] };
        let collar = collar.max(high.1 + 0.02);

        // Seen from a place deep behind the breast its skin is around it like a fan: how far off it is in each direction.
        let behind = [ribs - 0.06, high.0 + 0.6 * (high.1 - high.0)];
        let seen: Vec<(f32, f32, f32)> = skin.iter().map(|(q, _)| { let d = [q[1] - behind[0], q[0] - behind[1]]; (d[0].hypot(d[1]), d[0].atan2(d[1]) / FAN, (q[2] - from) / apart) }).collect();
        let mut most = vec![0.0f32; CUTS * RAYS];
        let mut sums = vec![[0.0f32; 2]; CUTS * RAYS];
        let each = |take: &mut dyn FnMut(usize, f32, f32)| {
            let reach = COLUMN / apart;
            for (r, t, c) in &seen {
                for a in (c - reach).ceil().max(0.0) as usize..((c + reach).floor() + 1.0).clamp(0.0, CUTS as f32) as usize {
                    for b in (t - 1.0).ceil().max(0.0) as usize..((t + 1.0).floor() + 1.0).clamp(0.0, RAYS as f32) as usize {
                        let d = ((c - a as f32) / reach).powi(2) + (t - b as f32).powi(2);
                        if d < 1.0 { take(a * RAYS + b, *r, (1.0 - d).powi(2)); }
                    }
                }
            }
        };
        each(&mut |k, r, _| most[k] = most[k].max(r));
        each(&mut |k, r, w| { let w = w * ((r - most[k]) / LOWEST).exp(); sums[k] = [sums[k][0] + w * r, sums[k][1] + w]; });
        let mut line = Vec::with_capacity(48);
        let held: Vec<Outline> = sums.chunks_exact(RAYS).enumerate().map(|(c, s)| {
            line.clear();
            line.push([chest[0] + chest[1] * x(c) + chest[2] * collar, collar]);
            line.extend(s.iter().enumerate().filter(|(_, s)| s[1] > 1e-6).map(|(k, s)| { let (r, a) = (s[0] / s[1], FAN * k as f32); [behind[0] + r * a.sin(), behind[1] + r * a.cos()] }).filter(|p| p[1] < collar - 0.01));
            let tip = (0..line.len()).max_by(|a, b| line[*a][0].total_cmp(&line[*b][0])).unwrap_or(0);
            let mut out = [[0.0; 2]; 2 * HALF];
            if tip > 0 && tip + 1 < line.len() {
                evenly(&line[..=tip], &mut out[..HALF]);
                evenly(&line[tip..], &mut out[HALF..]);
            }
            out
        }).collect();
        if held.iter().any(|h| h[0] == [0.0; 2]) {
            return None;
        }

        // How much each cut holds, and how full of it what lies on the arms has to be.
        let under: Vec<Under> = (0..CUTS).map(|c| Under::of(&arms, x(c))).collect();
        let tops: Vec<f32> = under.iter().map(|u| ease(((u.up - high.0) / (high.1 - high.0) - ON_TOP.0) / (ON_TOP.1 - ON_TOP.0))).collect();
        let back = |h: &Outline| [[h[0][0] - 0.01, h[0][1]], [ribs - 0.01, behind[1]], [h[2 * HALF - 1][0] - 0.01, h[2 * HALF - 1][1]]];
        let wider = WIDER.0.min(WIDER.1 * (across.1 - across.0));
        let wide = 1.0 + 0.8 * wider / (across.1 - across.0);
        let wants: f32 = held.iter().zip(&under).map(|(h, u)| { let all = area(h, behind); u.on * (all + (all - area(&back(h), behind)) * (size / wide - 1.0)) }).sum();
        let mut lies = held.clone();
        let mut fill = |full: f32, line: &mut Vec<Flat>| -> f32 {
            (0..CUTS).filter(|&c| under[c].on > 0.0).map(|c| {
                let rib = ribs.max(held[c][2 * HALF - 1][0]).min(ribs + 0.06);
                let at = (rib, held[c][HALF][0]);
                if tops[c] < 1.0 { under[c].outline(&held[c], full, at, line, &mut lies[c]); }
                if tops[c] > 0.0 {
                    let mut top = held[c];
                    under[c].on_top(&held[c], full.min(1.0), (TAU / 2.0 * (c as f32 + 1.0) / (CUTS + 1) as f32).sin(), at, line, &mut top);
                    lies[c].iter_mut().zip(&top).for_each(|(l, t)| *l = if tops[c] < 1.0 { mix(*l, *t, tops[c]) } else { *t });
                }
                under[c].on * area(&lies[c], behind)
            }).sum()
        };
        let (mut lo, mut hi) = (0.0, if tops.iter().all(|t| *t >= 1.0) { 1.0 } else { 3.0 });
        for _ in 0..11 {
            let m = 0.5 * (lo + hi);
            if fill(m, &mut line) >= wants { hi = m } else { lo = m }
        }
        fill(hi, &mut line);
        #[cfg(test)]
        if std::env::var("CUTS").is_ok() { println!("CUTS from {from:.3} apart {apart:.3} inner {inner:.2} full {hi:.2} on {:.2?} up {:.2?} front {:.2?} r {:.3?} tops {tops:.2?}", under.iter().map(|u| u.on).collect::<Vec<_>>(), under.iter().map(|u| u.up).collect::<Vec<_>>(), under.iter().map(|u| u.front).collect::<Vec<_>>(), under.iter().map(|u| u.r).collect::<Vec<_>>()); }
        let cuts = (0..CUTS).map(|c| {
            let (h, u) = (held[c], &under[c]);
            // Hardly lifted it keeps its own shape and only stands higher.
            let lifted = h[HALF..].iter().filter(|p| (p[0] - u.front).abs() < u.r).map(|p| u.top - p[1]).fold(0.0f32, f32::max);
            let own = (1.0 - ease(lifted / LIFTED)).max(u.drops * DROPS_AS_IS);
            let goes = std::array::from_fn(|k| {
                let up = if k < HALF { ease(k as f32 / (HALF - 1) as f32) } else { 1.0 };
                let new = [lies[c][k][0] - h[k][0], lies[c][k][1] - h[k][1]];
                mix(new, [0.0, lifted * up], own)
            });
            Cut { on: u.on, behind: u.behind, top: u.top, held: h, goes }
        }).collect();
        let outer = if inner == across.0 { across.1 } else { across.0 };
        let room = arms.iter().flatten().filter(|a| a.1 > 0.0 && (a.0.at[0][2] - outer).abs() < 0.08).map(|a| a.0.at[0][1] + 0.01).fold(-9.0, f32::max);
        Some(Lies { cuts, from, apart, inner, width: outer - inner, wider, room })
    }

    /// Is this below the top of an arm and before its back?
    fn past(&self, p: V) -> f32 {
        let c = (p[2] - self.from) / self.apart;
        let k = (c.max(0.0) as usize).min(CUTS - 2);
        let t = (c - k as f32).clamp(0.0, 1.0);
        let of = |cut: &Cut| ease((p[1] - cut.behind) / 0.02) * ease((cut.top - p[0]) / 0.02) * ease(cut.on * 2.0);
        // Not at her side, nor between her breasts.
        (of(&self.cuts[k]) * (1.0 - t) + of(&self.cuts[k + 1]) * t) * ease((c + 0.5) / 1.5) * ease((CUTS as f32 - 0.5 - c) / 1.5)
    }

    /// How far a point goes: up, forward and across.
    fn way(&self, p: V, near: f32) -> V {
        let c = ((p[2] - self.from) / self.apart).clamp(0.0, CUTS as f32 - 1.0);
        let k = (c as usize).min(CUTS - 2);
        let mut goes = [0.0f32; 3];
        for (cut, share) in [(&self.cuts[k], 1.0 - (c - k as f32)), (&self.cuts[k + 1], c - k as f32)] {
            if cut.on * share <= 0.0 {
                continue;
            }
            let (mut sum, mut all) = ([0.0f32; 2], 0.0);
            for (h, g) in cut.held.iter().zip(&cut.goes) {
                let d = (h[0] - p[1]).powi(2) + (h[1] - p[0]).powi(2) + near * near;
                let w = 1.0 / (d * d);
                (sum, all) = ([sum[0] + g[0] * w, sum[1] + g[1] * w], all + w);
            }
            let (out, up, w) = (sum[0] / all, sum[1] / all, share * cut.on);
            goes[0] += w * up;
            goes[1] += w * out;
            // Furthest at the outer edge of the breast, and none of it at her side: there it only rests.
            let across = (p[2] - self.inner) / self.width;
            goes[2] += w * self.wider * self.width.signum() * across.clamp(0.0, 1.0) * (1.0 - ease((across - 1.0) * self.width.abs() / SIDE)) * ease((p[1] + out - self.room) / 0.05);
        }
        goes
    }
}
