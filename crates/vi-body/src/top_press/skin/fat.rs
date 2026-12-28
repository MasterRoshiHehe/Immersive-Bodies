//! The flesh under the skin of her breasts, for `soft`: a coarse body of points from the skin down to the ribs, tied to
//! each other and kept at its size. A touch goes into it as a push and comes out elsewhere as a wave, it swings as one
//! heavy mass, and a forearm that lies across it lifts it up instead of going through it.

use std::f32::consts::TAU;

use super::super::sits::Place;
use super::soft::{Body, add, long};
use super::*;
use crate::hand_contact::PER_SIDE_PIECES;

/// Way between two points in the mesh as made (metres), and how far a point holds the skin around it, in those ways.
const APART: f32 = 0.0125;
const HOLDS: f32 = 2.3;
/// The flesh swings so often in a second on its own, and firmer by this towards the ribs.
const HEAVY_HZ: f32 = 2.1;
const RIBS_HZ: f32 = 9.0;
/// On an arm that carries it, it swings so much faster and less far.
const HELD_HZ: f32 = 6.0;
/// How hard a point pulls the next one along (1/s2): a touch crosses a breast in about a fifth of a second.
const PULLS: f32 = 400.0;
/// How soon the swing dies (1/s), and how much points beside each other take on each other's speed (1/s): that is the
/// thickness of fat, small shivers go first and the big slow swing last.
const DIES: f32 = 2.2;
const THICK: f32 = 8.0;
/// How soon the rest of a breast swells by what is pressed together in it (1/s), and by how much at most.
const SWELLS: f32 = 5.0;
const MOST_SWELL: (f32, f32) = (-0.15, 0.35);
/// Share of the swing of her bones that it feels.
const FEELS: f32 = 0.5;
/// Further from its place than this (metres) it is drawn back by this much more for each metre (1/s).
const LOOSE: f32 = 0.035;
const DRAWS: f32 = 250.0;
/// Without an arm that carries it, only one that has lost more than this share of itself does.
const PRESSED: f32 = 0.02;
/// The same for a carried one: how soon it is given more room to come out as large as it is, and how much more at most.
const CARRIED_SWELLS: (f32, f32) = (12.0, 0.8);
/// How small and how large a part of a carried breast becomes, of what it is as held.
const PARTS: (f32, f32) = (0.3, 3.0);
const STEP_S: f32 = 1.0 / 240.0;
/// Times in each step that the cells are brought back to their size.
const ROUNDS: usize = 2;
/// A hand moves it no faster than this (metres a second).
const PRESSES: f32 = 1.2;
const BEHIND: f32 = 0.05;
/// An arm carries a breast that lies over it: one across her, about level (share of up in its way: none from the second
/// on), not flung at it (metres a second), not above the breast, and so far behind its front (share of the breast's depth; an arm less deep than that
/// presses it from the front). Fully after this time (seconds).
const LEVEL: (f32, f32) = (0.42, 0.62);
const SLOW: f32 = 2.5;
const BENEATH: (f32, f32) = (0.76, 0.92);
const BEHIND_FRONT: (f32, f32) = (0.25, 0.40);
/// With another arm beneath the breast already, one in front of that carries it too from here on.
const BOTH: (f32, f32) = (0.12, 0.22);
const CARRIES_S: f32 = 0.22;
/// The underside of a carried breast lies on the arm and hangs down in front of it by this share of the way further out.
const HANGS: f32 = 0.55;
/// What an arm pushes up fills her upper chest first, up to this far over where the breast began (metres), then goes out to
/// the side, by so many times its width at most, and only what is left goes forward, this far at most. Its front would stay
/// at this share of how far it stands out.
const RISES: f32 = 0.105;
const WIDER: f32 = 1.25;
const FORWARD: f32 = 0.09;
const KEEPS: f32 = 0.95;
/// Lifted by less than this it keeps its own shape.
const LIFTED: f32 = 0.06;
/// How steeply it comes up again behind and before an arm that is in its way.
const AROUND: f32 = 5.0;
/// How round its top is, and how high its front is above the arm (share of its height there).
const ROUND: i32 = 3;
const TIP: f32 = 0.3;
/// So far around the ribs beneath and beside it nothing goes along: only from the top it goes up her chest.
const ROOT: f32 = 0.030;
/// How steep her upper chest goes back where that is not known.
const STEEP: f32 = -1.4;
/// Cuts across a breast, and how fine each is looked at (metres): as held, and as it lies.
const CUTS: usize = 11;
const FINE: (f32, f32) = (0.005, 0.004);
/// How near points stand under each other (metres), and how sharp the lowest of them counts.
const COLUMN: f32 = 0.022;
const LOWEST: f32 = 0.010;
/// Past its ends an arm carries less and less over this way.
const ENDS: f32 = 0.06;
/// Half as thick as a hand that carries.
const PALM: f32 = 0.020;
/// Skin above the breast, which its bones hardly move, goes along with its swing by this share, over this time at most.
const UPPER: f32 = 0.5;
const HANGS_S: f32 = 1.0;
const MOST_UPPER: f32 = 0.04;
/// What touches a hand keeps this share of its speed in each step: fat does not spring off.
const STICKS: f32 = 0.7;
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
}

/// What never changes about it.
pub(super) struct Flesh {
    made: Vec<V>,
    holds: Vec<Vec<(u16, f32)>>,
    /// 0 on the ribs, 1 in front.
    soft: Vec<f32>,
    /// The breast of each point, and by how much it goes along with the swing of the breast below it.
    side: Vec<usize>,
    rides: Vec<f32>,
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
    pub(super) fn new(places: &[(V, V)], soft: &[f32], left: &[bool], hangs: &[[(u16, f32); 8]], swings: &[bool]) -> Flesh {
        let mut f = Flesh { made: Vec::new(), holds: Vec::new(), soft: Vec::new(), side: Vec::new(), rides: Vec::new(), nearest: Vec::new(), ties: Vec::new(), cells: Vec::new(), sides: Vec::new(), skin: vec![Vec::new(); places.len()], around: Vec::new(), front: 1.0 };
        f.front = places.iter().zip(soft).map(|(p, s)| p.1[1] * s).sum::<f32>().signum();
        for side in [false, true] {
            let mine: Vec<usize> = (0..places.len()).filter(|&i| left[i] == side && soft[i] > 0.02).collect();
            // The ribs under the breast, as a plane through the skin around it.
            let rim: Vec<V> = mine.iter().filter(|&&i| soft[i] < 0.2).map(|&i| places[i].0).collect();
            if mine.len() < 50 || rim.len() < 10 {
                continue;
            }
            let ribs = plane(&rim);
            let height = |p: V| (p[1] - (ribs[0] + ribs[1] * p[0] + ribs[2] * p[2])) * f.front;
            let top = mine.iter().map(|&i| height(places[i].0)).fold(0.01f32, f32::max);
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
                if dot(sub(p, q), n) > 0.25 * APART || high < -1.2 * APART {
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
                let height = (p[2] - lo[2]) / (hi[2] - lo[2]);
                f.rides.push((1.0 - follows).clamp(0.0, 1.0) * ease((height - 0.4) / 0.3) * ease(soft[near[0].1] / 0.3));
                f.side.push(usize::from(side));
                f.made.push(p);
                f.holds.push(hold);
                f.soft.push(ease(high / (0.45 * top)) * ease(soft[near[0].1] / 0.5));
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
fn plane(points: &[V]) -> V {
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

#[derive(Default)]
pub(super) struct Fat {
    at: Vec<V>,
    speed: Vec<V>,
    goal: Vec<V>,
    /// Where the bones hold the points, without what an arm lifts and what goes along with the swing.
    held: Vec<V>,
    /// Where each breast hangs, evened out over time.
    hangs: [Option<V>; 2],
    /// How far each arm carries each breast, 0 to 1.
    carries: [[f32; 2]; 2],
    /// By how much each breast swells for what is pressed together in it.
    swells: [f32; 2],
    /// Six times what the skin on top of the flesh took from each breast in the last frame.
    pub(super) taken: [f32; 2],
    pub(super) moves: bool,
}

impl Fat {
    /// One frame. `x`: her skin as the bones hold it, now and in the last frame. Gives how far each place goes with the
    /// flesh (empty: nowhere).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn step(&mut self, body: &Body, bones: &[Place], hands: &[Hand], x: [&[V]; 2], face: &[V], free: &[f32], amount: f32, seconds: f32, afresh: bool) -> Vec<V> {
        let f = &body.flesh;
        let n = f.made.len();
        let goal: Vec<V> = f.made.iter().zip(&f.holds).map(|(p, h)| h.iter().fold([0.0; 3], |a, (b, s)| add(a, bones[*b as usize].point(*p), *s))).collect();
        if afresh || self.at.len() != n {
            *self = Fat { at: goal.clone(), speed: vec![[0.0; 3]; n], goal: goal.clone(), held: goal.clone(), hangs: [None; 2], carries: [[0.0; 2]; 2], swells: [0.0; 2], taken: [0.0; 2], moves: false };
        }
        let held_was = std::mem::replace(&mut self.held, goal.clone());
        let held = goal;
        // Her own up and forward, in the space of her ribs: that bone does not stand upright.
        let [up, front] = f.axes(&bones[0]);
        let arms = [0, 1].map(|arm| Arm::of(hands, arm, up, front));
        self.lift(f, &held, &arms, seconds, [up, front]);
        let mut goal = held.clone();
        self.upper(f, &mut goal, seconds);
        let carried = self.carries.map(|c| c.map(ease));
        f.carry(&mut goal, (x[0], &body.soft, &body.left), bones, &arms, (carried, self.swells), [up, front]);
        let was = std::mem::replace(&mut self.goal, goal.clone());
        let steps = (seconds / STEP_S).ceil().max(1.0) as usize;
        let h = seconds / steps as f32;
        let soft: Vec<f32> = (0..n).map(|i| f.soft[i] * free[f.nearest[i] as usize]).collect();
        let swings = was.iter().zip(&goal).any(|(a, b)| long(sub(*a, *b)) > 0.0004);

        // Skin that a hand can come to in this frame.
        let mut close: Vec<(usize, Vec<usize>)> = Vec::new();
        for i in (0..x[0].len()).filter(|&i| !f.skin[i].is_empty() && free[i] > 0.0) {
            let near: Vec<usize> = hands.iter().enumerate().filter(|(_, a)| {
                [a.was, a.now].iter().any(|e| { let (to, _) = from_line(x[0][i], *e); dot(to, to) < (a.r + 0.09).powi(2) })
            }).map(|a| a.0).collect();
            if !near.is_empty() {
                close.push((i, near));
            }
        }
        if !swings && !self.moves && close.is_empty() && self.carries == [[0.0; 2]; 2] {
            return Vec::new();
        }

        // What it is held by: its place, the points around it, and its size.
        let rest: Vec<f32> = f.ties.iter().map(|t| long(sub(goal[t[0] as usize], goal[t[1] as usize]))).collect();
        let size: Vec<f32> = f.cells.iter().map(|c| { let [a, b, c, d] = c.map(|i| held[i as usize]); six(a, b, c, d) }).collect();
        let lifted = self.carried();
        // Carried it belongs in another shape: each part of it is then as large as it is there.
        let wants: Vec<f32> = f.cells.iter().zip(&f.sides).zip(&size).map(|((c, side), size)| {
            let on = carried[0][*side].max(carried[1][*side]);
            let [a, b, c, d] = c.map(|i| goal[i as usize]);
            let there = (six(a, b, c, d) / size).clamp(PARTS.0, PARTS.1);
            size * (1.0 + self.swells[*side]) * (1.0 - on + there * on)
        }).collect();
        let light: Vec<f32> = soft.iter().map(|s| if *s > 0.02 { 1.0 } else { 0.0 }).collect();
        let back: Vec<f32> = soft.iter().map(|s| { let hz = HEAVY_HZ + (RIBS_HZ - HEAVY_HZ) * (1.0 - s).powi(3) + HELD_HZ * lifted; 1.0 / (1.0 + 1.0 / ((hz * TAU).powi(2) * h * h)) }).collect();
        let give = 1.0 / (PULLS * h * h);
        let (dies, thick) = ((-DIES * h).exp(), 1.0 - (-THICK * h).exp());
        let feels = 1.0 - FEELS * amount;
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
            let before: Vec<V> = (0..n).map(|i| add(self.at[i], went[i], feels)).collect();
            for i in 0..n {
                self.at[i] = if light[i] > 0.0 { add(before[i], self.speed[i], h) } else { place(i) };
                // Far off it is drawn back harder, or flesh that got tangled would stay so.
                let off = sub(place(i), self.at[i]);
                let far = (long(off) - LOOSE).max(0.0);
                self.at[i] = add(self.at[i], off, back[i].max(1.0 - (-far * DRAWS * h).exp()));
            }
            for (tie, rest) in f.ties.iter().zip(&rest) {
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
                    let ways = [cross(sub(s, q), sub(r, q)), cross(sub(r, p), sub(s, p)), cross(sub(s, p), sub(q, p)), cross(sub(q, p), sub(r, p))];
                    let has = six(p, q, r, s);
                    if has < 0.0 && size > 0.0 {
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
                // Arms in it: out of them, and up onto one that carries it.
                for a in hands {
                    let on = carried[a.part / PER_SIDE_PIECES][f.side[i]];
                    // One that carries it holds it through where its points belong: it has to come past the arm first.
                    let share = if on > 0.0 { ((on - 0.8) / 0.2).max(0.0) } else if a.part % PER_SIDE_PIECES == 0 { 1.0 } else { 0.0 };
                    if share <= 0.0 {
                        continue;
                    }
                    let ends = [0, 1].map(|e| add(a.was[e].map(|v| v * (1.0 - t)), a.now[e], t));
                    if let Some(w) = out_of(self.at[i], ends, a.r + OVER).map(|w| if on > 0.0 { over(w, up) } else { w }.map(|v| v * share)) {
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
                self.speed[i] = sub(self.at[i], before[i]).map(|v| v / h * light[i] * dies * if touched[i] { STICKS } else { 1.0 });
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
        let way: Vec<V> = f.skin.iter().map(|h| h.iter().fold([0.0; 3], |a, (k, w)| add(a, sub(self.at[*k as usize], held[*k as usize]), *w))).collect();
        // What an arm presses together in one part of a breast swells the rest of it: she keeps her size.
        let mut whole = [1e-6f32; 2];
        size.iter().zip(&f.sides).for_each(|(s, side)| whole[*side] += s);
        let mut lost = if self.carried() > 0.0 { self.taken } else { [0.0; 2] };
        for face in body.level.faces.iter().filter(|c| c.iter().all(|i| (*i as usize) < way.len())) {
            let [a, b, c] = face.map(|i| x[0][i as usize]);
            let [p, q, r] = face.map(|i| add(x[0][i as usize], way[i as usize], 1.0));
            lost[usize::from(body.left[face[0] as usize])] += dot(cross(a, b), c) - dot(cross(p, q), r);
        }
        let carried = self.carried();
        let (soon, most) = if carried > 0.0 { CARRIED_SWELLS } else { (SWELLS, MOST_SWELL.1) };
        for (side, swell) in self.swells.iter_mut().enumerate() {
            *swell = if carried > 0.0 || lost[side] > PRESSED * whole[side] { (*swell + soon * seconds * lost[side] / whole[side]).clamp(MOST_SWELL.0, most) } else { *swell * (-6.0 * seconds).exp() };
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
        f.skin.iter().map(|h| h.iter().fold([0.0; 3], |a, (k, w)| add(a, sub(self.goal[*k as usize], self.held[*k as usize]), *w))).collect()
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

    /// Which arms lie beneath which breast, and for how long.
    fn lift(&mut self, f: &Flesh, held: &[V], arms: &[Option<Arm>; 2], seconds: f32, axes: [V; 2]) {
        for side in 0..2 {
            let Some(b) = f.breast(held, side, axes) else { continue };
            // How deep each arm is behind the front of the breast, and how far it can carry it from its way and height.
            let seen = [0, 1].map(|k| arms[k].as_ref().map_or((0.0, 0.0), |arm| {
                let slow = if arm.fast / seconds < SLOW { 1.0 } else { 0.0 };
                (1..6).map(|x| b.across.0 + (b.across.1 - b.across.0) * x as f32 / 6.0).fold((0.0f32, 0.0f32), |best, x| {
                    let (at, r, past) = arm.at(x);
                    let high = (at[0] - b.up.0) / (b.up.1 - b.up.0);
                    let deep = (b.front - at[1]) / (b.front - b.ribs);
                    let can = (1.0 - ease(past / 0.02)) * (1.0 - ease((high - BENEATH.0) / (BENEATH.1 - BENEATH.0))) * ease((at[0] + r - b.up.0) / 0.02) * arm.level * slow;
                    if can * deep > best.0 * best.1 { (deep, can) } else { best }
                })
            }));
            let from = |deep: f32, r: (f32, f32)| ease((deep - r.0) / (r.1 - r.0));
            let own = seen.map(|(deep, can)| from(deep, BEHIND_FRONT) * can);
            for k in 0..2 {
                let to = own[k].max(from(seen[k].0, BOTH) * seen[k].1 * own[1 - k]);
                let c = &mut self.carries[k][side];
                *c += (to - *c).clamp(-seconds / CARRIES_S, seconds / CARRIES_S);
            }
        }
    }
}

/// An arm from the elbow over the wrist to the fingers, up, forward and across her.
struct Arm {
    at: [V; 3],
    /// How level it is, 0 to 1, and how far it went in this frame.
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
        let fingers = part(11).map_or(fore.now[1], |h| h.now[1]);
        let line = unit(sub(fore.now[1], fore.now[0]));
        let aside = cross(up, front);
        let level = (1.0 - ease((dot(line, up).abs() - LEVEL.0) / (LEVEL.1 - LEVEL.0))) * ease((dot(line, aside).abs() - 0.4) / 0.2);
        let fast = [0, 1].map(|e| long(sub(fore.now[e], fore.was[e]))).into_iter().fold(0.0, f32::max);
        Some(Arm { at: [fore.now[0], fore.now[1], fingers].map(|p| [dot(p, up), dot(p, front), dot(p, aside)]), level, fast })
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

/// The way out of an arm for a point of the flesh.
fn out_of(p: V, ends: [V; 2], r: f32) -> Option<V> {
    let from = from_line(p, ends).0;
    let far = long(from);
    (far < r && far > 1e-6).then(|| from.map(|v| v * (r / far - 1.0)))
}

/// The way out of an arm that carries: never down.
pub(super) fn over(way: V, up: V) -> V {
    add(way, up, -2.0 * dot(way, up).min(0.0))
}

impl Fat {
    /// The skin above a breast is moved by the breast that hangs on it, less than the breast itself.
    fn upper(&mut self, f: &Flesh, goal: &mut [V], seconds: f32) {
        for side in 0..2 {
            let (sum, many) = (0..goal.len()).filter(|&i| f.side[i] == side && f.soft[i] > 0.8).fold(([0.0; 3], 0.0), |a, i| (add(a.0, goal[i], 1.0), a.1 + 1.0));
            if many < 1.0 {
                continue;
            }
            let now = sum.map(|v| v / many);
            let hangs = self.hangs[side].get_or_insert(now);
            *hangs = add(*hangs, sub(now, *hangs), 1.0 - (-seconds / HANGS_S).exp());
            let swing = sub(now, *hangs);
            let swing = swing.map(|v| v * UPPER * (MOST_UPPER / long(swing).max(1e-6)).min(1.0));
            (0..goal.len()).filter(|&i| f.side[i] == side).for_each(|i| goal[i] = add(goal[i], swing, f.rides[i]));
        }
    }
}

impl Flesh {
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
        let edge = |way: V, soft: f32| (0..at.len()).filter(|&i| self.side[i] == side && self.soft[i] > soft).map(|i| dot(at[i], way)).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        let (sum, many) = (0..at.len()).filter(|&i| self.side[i] == side && self.soft[i] < 0.1).fold((0.0, 0.0f32), |a, i| (a.0 + dot(at[i], front), a.1 + 1.0));
        let b = Breast { up: edge(up, 0.5), across: edge(aside, 0.5), front: edge(front, 0.5).1, ribs: sum / many.max(1.0) };
        (many > 0.0 && b.up.0 < b.up.1 && b.ribs < b.front).then_some(b)
    }

    /// Where the points of a breast belong while arms carry it. Seen as columns that stand beside each other in cuts across
    /// her: each stands on the arm, or on the line that hangs down in front of it, and reaches up to a round line that begins
    /// on her upper chest. The columns move back or forward until each cut holds as much as it did, so she keeps her size.
    fn carry(&self, goal: &mut [V], (skin, soft, left): (&[V], &[f32], &[bool]), bones: &[Place], arms: &[Option<Arm>; 2], (carries, swells): ([[f32; 2]; 2], [f32; 2]), [up, front]: [V; 2]) {
        if carries == [[0.0; 2]; 2] {
            return;
        }
        let aside = cross(up, front);
        let to = |p: V| [dot(p, up), dot(p, front), dot(p, aside)];
        let around: Vec<V> = self.around.iter().map(|(p, h)| to(h.iter().fold([0.0; 3], |a, (b, s)| add(a, bones[*b as usize].point(*p), *s)))).collect();
        let hers: [Vec<(V, f32)>; 2] = [0, 1].map(|side| (0..skin.len()).filter(|&k| usize::from(left[k]) == side && !self.skin[k].is_empty()).map(|k| (to(skin[k]), soft[k])).collect());
        let across = [0, 1].map(|s| hers[s].iter().filter(|q| q.1 > 0.5).map(|q| q.0[2]).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v))));
        for side in (0..2).filter(|&s| carries[0][s].max(carries[1][s]) > 0.0 && !hers[s].is_empty()) {
            let Some(b) = self.breast(goal, side, [up, front]) else { continue };
            let other = if hers[1 - side].is_empty() { b.across } else { across[1 - side] };
            let inner = if across[side].0 + across[side].1 < other.0 + other.1 { across[side].1 } else { across[side].0 };
            let Some(lies) = Lies::of(&hers[side], &around, (b.ribs, inner), 1.0 + swells[side], [0, 1].map(|k| arms[k].as_ref().map(|a| (a, carries[k][side])))) else { continue };
            for i in (0..goal.len()).filter(|&i| self.side[i] == side && self.soft[i] > 0.0) {
                let p = to(goal[i]);
                if let Some((q, on)) = lies.to(p) {
                    // What hangs on the ribs stays there, but not what an arm is in the way of.
                    let share = on * ease(self.soft[i] / 0.2).max(lies.past(p)) * ease((p[1] - b.ribs + ROOT) / ROOT).max(ease((p[0] - lies.high) / ROOT + 2.0));
                    let goes = sub(q, p).map(|v| v * share);
                    goal[i] = add(add(add(goal[i], up, goes[0]), front, goes[1]), aside, goes[2]);
                }
            }
        }
    }
}

/// One cut through a breast that an arm carries.
struct Cut {
    /// How far the arms carry it here, and how far it keeps its own shape.
    on: f32,
    own: f32,
    /// Its underside and its top as held, and where each column goes, from the ribs forward.
    held: Vec<(f32, f32)>,
    goes: Vec<f32>,
    /// Its underside and its top as it lies, from [`Lies::back`] forward, and the ground alone.
    lies: Vec<(f32, f32)>,
    ground: Vec<f32>,
}

/// How a breast lies on arms.
struct Lies {
    cuts: Vec<Cut>,
    from: f32,
    apart: f32,
    ribs: f32,
    high: f32,
    back: f32,
    inner: f32,
    wide: f32,
    /// The back of the arms at each cut.
    behind: Vec<f32>,
}

/// The value between the entries of a table.
fn between(all: &[f32], at: f32) -> f32 {
    let at = at.clamp(0.0, all.len() as f32 - 1.0);
    let k = (at as usize).min(all.len().saturating_sub(2));
    let t = at - k as f32;
    all[k] * (1.0 - t) + all[(k + 1).min(all.len() - 1)] * t
}

fn between2(all: &[(f32, f32)], at: f32) -> (f32, f32) {
    let at = at.clamp(0.0, all.len() as f32 - 1.0);
    let k = (at as usize).min(all.len().saturating_sub(2));
    let (t, a, b) = (at - k as f32, all[k], all[(k + 1).min(all.len() - 1)]);
    (a.0 * (1.0 - t) + b.0 * t, a.1 * (1.0 - t) + b.1 * t)
}

impl Lies {
    /// All seen up, forward and across. `size`: how much more than it held it has to hold there to come out as large. `skin`: hers on this breast and how soft it is. `around`: the skin around that stays.
    fn of(skin: &[(V, f32)], around: &[V], (ribs, inner): (f32, f32), size: f32, arms: [Option<(&Arm, f32)>; 2]) -> Option<Lies> {
        let edge = |k: usize| skin.iter().filter(|q| q.1 > 0.5).map(|q| q.0[k]).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        let (high, deep, across) = (edge(0), edge(1), edge(2));
        if !(high.1 - high.0 > 0.02 && deep.1 - ribs > 0.02 && across.1 - across.0 > 0.02) {
            return None;
        }
        let apart = (across.1 - across.0) / (CUTS + 1) as f32;
        let from = across.0 + apart;
        let x = |c: usize| from + apart * c as f32;
        // Her upper chest as a plane: how far forward it is.
        let near: Vec<V> = around.iter().copied().filter(|q| q[0] > high.1 + 0.005 && q[0] < high.1 + 0.1 && q[1] > ribs - 0.1 && (across.0..across.1).contains(&q[2])).map(|q| [q[2], q[1], q[0]]).collect();
        let chest = if near.len() < 8 { [ribs - STEEP * high.1, 0.0, STEEP] } else { plane(&near) };
        let chest = if (-4.0..-0.4).contains(&chest[2]) { chest } else { [ribs - STEEP * high.1, 0.0, STEEP] };

        // Her skin as held under and over each column.
        let many = ((deep.1 - ribs) / FINE.0) as usize + 1;
        let mut sums = vec![[0.0f32; 4]; CUTS * many];
        for (q, _) in skin {
            let low = q[0] < 0.5 * (high.0 + high.1);
            let edge = if low { (-(q[0] - high.0) / LOWEST).exp() } else { ((q[0] - high.1) / LOWEST).exp() };
            let (c, y) = ((q[2] - from) / apart, (q[1] - ribs) / FINE.0);
            let (dc, dy) = (COLUMN / apart, COLUMN / FINE.0);
            for c in (c - dc).ceil().max(0.0) as usize..((c + dc).floor() + 1.0).clamp(0.0, CUTS as f32) as usize {
                for y in (y - dy).ceil().max(0.0) as usize..((y + dy).floor() + 1.0).clamp(0.0, many as f32) as usize {
                    let d = ((q[1] - ribs - FINE.0 * y as f32).powi(2) + (q[2] - x(c)).powi(2)) / (COLUMN * COLUMN);
                    if d < 1.0 {
                        let w = (1.0 - d).powi(2) * edge;
                        let s = &mut sums[c * many + y];
                        let k = if low { 0 } else { 2 };
                        (s[k], s[k + 1]) = (s[k] + w * q[0], s[k + 1] + w);
                    }
                }
            }
        }
        let mut held: Vec<(Vec<(f32, f32)>, Vec<f32>)> = sums.chunks_exact(many).map(|s| {
            let known: Vec<usize> = (0..many).filter(|&y| s[y][1] > 1e-12 && s[y][3] > 1e-12).collect();
            let at = |y: usize| (s[y][0] / s[y][1], s[y][2] / s[y][3]);
            let ends: Vec<(f32, f32)> = (0..many).map(|y| {
                let k = known.partition_point(|k| *k < y);
                match (known.get(k), k.checked_sub(1).map(|k| known[k])) {
                    (Some(&b), _) if b == y => at(y),
                    (Some(&b), Some(a)) => { let (t, a, b) = ((y - a) as f32 / (b - a) as f32, at(a), at(b)); (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t) }
                    (Some(&k), None) | (None, Some(k)) => at(k),
                    _ => (0.0, 0.0),
                }
            }).collect();
            let mut sum = 0.0;
            let full = (0..many).map(|y| { if s[y][1] > 1e-12 && s[y][3] > 1e-12 { sum += (ends[y].1 - ends[y].0).max(0.0) * FINE.0; } sum }).collect();
            (ends, full)
        }).collect();
        let holds: Vec<f32> = held.iter().map(|h| *h.1.last().unwrap_or(&0.0) * size).collect();
        let mut most = holds.clone();
        most.sort_unstable_by(|a, b| b.total_cmp(a));
        let most = most[..4].iter().sum::<f32>() / 4.0;
        if most <= 1e-5 {
            return None;
        }

        // What each cut can stand on.
        let highest = high.1 + RISES;
        let back = ribs.min(chest[0] + chest[2] * highest) - 0.03;
        let fine = ((deep.1 + FORWARD - back) / FINE.1) as usize + 2;
        let y = |k: usize| back + FINE.1 * k as f32;
        // Where a cut stands once the breast is as wide as `wide`.
        let there = |c: usize, wide: f32| inner + (x(c) - inner) * wide;
        type Ground = (f32, Vec<f32>, Vec<f32>, f32);
        let stand = |wide: f32| -> Vec<Ground> { (0..CUTS).map(|c| {
            let (was, x) = (x(c), there(c, wide));
            // One that does not carry it is in its way: nothing of it reaches up through that one, but behind and before it.
            let bars: Vec<(V, f32, f32)> = arms.iter().flatten().filter(|a| a.1 < 1.0).map(|(arm, carries)| { let (at, r, past) = arm.at(x); (at, r + SKIN, 1.0 - (1.0 - carries) * (1.0 - ease(past / ENDS))) }).collect();
            let roofs = (0..fine).map(|k| bars.iter().map(|(at, r, free)| {
                let d = (y(k) - at[1]).abs();
                at[0] + free * 0.3 + if d < *r { -(r * r - d * d).sqrt() } else { AROUND * (d - r) }
            }).fold(9.0, f32::min)).collect();
            let under = arms.map(|a| a.filter(|a| a.1 > 0.0).map(|(arm, carries)| { let (at, r, _) = arm.at(x); (at, r + SKIN, carries * (1.0 - ease(arm.at(was).2 / ENDS))) }));
            let behind = under.iter().flatten().filter(|u| u.2 > 0.0).map(|u| u.0[1] - u.1).fold(9.0, f32::min);
            let last = under.iter().flatten().map(|u| u.0[1]).fold(f32::MAX, f32::min);
            let on = under.iter().flatten().map(|u| u.2).fold(0.0, f32::max);
            // One that carries less here lies lower by that.
            let top = |u: &(V, f32, f32)| u.0[0] + u.1 - (1.0 - u.2) * 0.25;
            (on, (0..fine).map(|k| {
                let e = under.each_ref().map(|u| u.as_ref().map_or(-9.0, |u| {
                    let d = y(k) - u.0[1];
                    top(u) - if d > 0.0 { HANGS * ((d * d + u.1 * u.1).sqrt() - u.1) } else { 0.3 * d.abs().min(u.0[1] - last) }
                }));
                // Both, one running over into the other.
                let (hi, lo) = (e[0].max(e[1]), e[0].min(e[1]));
                hi + 0.25 * (0.02 - (hi - lo)).max(0.0).powi(2) / 0.02
            }).collect(), roofs, behind)
        }).collect() };
        // The cut as it lies if its front is `front` and the highest cut reaches up to `up`: how much it holds.
        let shape = |(grounds, wide): (&[Ground], f32), c: usize, front: f32, up: f32, out: Option<&mut Vec<(f32, f32)>>| -> (f32, f32) {
            let ground = &grounds[c].1;
            let at = |v: f32| between(ground, (v - back) / FINE.1);
            let base = at(ribs + 0.4 * (deep.1 - ribs));
            let top = base + (up - base).max(0.02) * (holds[c] / most).clamp(0.02, 1.0).powf(0.3);
            let begins = ribs.min(chest[0] + chest[1] * there(c, wide) + chest[2] * top).max(back);
            let foot = at(front);
            let tip = foot + TIP * (top - foot);
            let mut all = 0.0;
            let mut lies = out;
            for k in 0..fine {
                let v = y(k);
                let u = ((v - begins) / (front - begins)).clamp(0.0, 1.0);
                let rounds = ((v - front) / 0.045 + 1.0).clamp(0.0, 1.0);
                let floor = if v < ribs { ground[k].max((v - chest[0] - chest[1] * there(c, wide)) / chest[2]) } else { ground[k] };
                let floor = floor + (tip - floor) * (1.0 - (1.0 - rounds * rounds).sqrt());
                let roof = (tip + (top - tip) * (1.0 - u.powi(ROUND)).max(0.0).sqrt()).min(grounds[c].2[k]).max(floor);
                let inside = v >= begins && v <= front;
                all += if inside { (roof - floor) * FINE.1 } else { 0.0 };
                if let Some(l) = lies.as_deref_mut() {
                    l.push((floor, if inside { roof } else { floor }));
                }
            }
            (all, begins)
        };
        let half = |mut lo: f32, mut hi: f32, enough: &dyn Fn(f32) -> bool| {
            for _ in 0..10 {
                let m = 0.5 * (lo + hi);
                if enough(m) { hi = m } else { lo = m }
            }
            hi
        };
        // Up first, then to the side, then forward. How wide it is changes what it stands on.
        let aim = ribs + KEEPS * (deep.1 - ribs);
        let (mut grounds, mut up, mut wide) = (stand(1.0), high.1, 1.0f32);
        for _ in 0..3 {
            let carried: Vec<usize> = (0..CUTS).filter(|&c| grounds[c].0 > 0.0 && holds[c] > 0.7 * most).collect();
            if carried.is_empty() {
                return None;
            }
            let need: f32 = carried.iter().map(|c| holds[*c]).sum();
            let room = |up: f32| carried.iter().map(|&c| shape((&grounds, wide), c, aim, up, None).0).sum::<f32>();
            up = half(high.1, highest, &|up| room(up) >= need);
            wide = (need / room(up).max(1e-6)).clamp(1.0, WIDER);
            grounds = stand(wide);
        }
        let behind = grounds.iter().map(|g| g.3).collect();
        let cuts = (0..CUTS).map(|c| {
            let (ends, full) = std::mem::take(&mut held[c]);
            let (on, ground, ..) = &grounds[c];
            if *on <= 0.0 || holds[c] <= 1e-6 {
                return Cut { on: 0.0, own: 1.0, held: ends, goes: Vec::new(), lies: Vec::new(), ground: Vec::new() };
            }
            let want = holds[c] / wide;
            let front = half(ribs + 0.02, deep.1 + FORWARD, &|front| shape((&grounds, wide), c, front, up, None).0 >= want);
            let mut lies = Vec::with_capacity(fine);
            let (all, begins) = shape((&grounds, wide), c, front, up, Some(&mut lies));
            // Each column goes where as much is behind it as before.
            let (mut k, mut sum) = (0, 0.0);
            let goes = full.iter().map(|f| {
                let want = f * size / holds[c] * all;
                while k + 1 < fine {
                    let here = (lies[k].1 - lies[k].0) * FINE.1;
                    if sum + here >= want { break; }
                    (sum, k) = (sum + here, k + 1);
                }
                let here = (lies[k].1 - lies[k].0) * FINE.1;
                (y(k) + FINE.1 * if here > 1e-9 { ((want - sum) / here).clamp(0.0, 1.0) - 0.5 } else { 0.0 }).clamp(begins, front)
            }).collect();
            let lifted = (0..many).filter(|y| *y % 4 == 0).map(|k| between(ground, (ribs + FINE.0 * k as f32 - back) / FINE.1) - ends[k].0).fold(f32::MIN, f32::max);
            Cut { on: *on, own: 1.0 - ease(lifted / LIFTED), held: ends, goes, lies, ground: ground.clone() }
        }).collect();
        Some(Lies { cuts, from, apart, ribs, high: high.1, back, inner, wide, behind })
    }

    /// Where a point goes, and how far the arms carry it.
    fn to(&self, p: V) -> Option<(V, f32)> {
        let c = ((p[2] - self.from) / self.apart).clamp(0.0, CUTS as f32 - 1.0);
        let k = (c as usize).min(CUTS - 2);
        let (mut goes, mut on) = ([0.0f32; 2], 0.0);
        for (cut, share) in [(&self.cuts[k], 1.0 - (c - k as f32)), (&self.cuts[k + 1], c - k as f32)] {
            if cut.on * share <= 0.0 {
                continue;
            }
            let column = (p[1] - self.ribs) / FINE.0;
            let (low, high) = between2(&cut.held, column);
            let deep = between(&cut.goes, column);
            let (floor, roof) = between2(&cut.lies, (deep - self.back) / FINE.1);
            let up = floor + ((p[0] - low) / (high - low).max(0.008)).clamp(0.0, 1.0) * (roof - floor);
            // Hardly lifted it only stands higher.
            let stands = between(&cut.ground, (p[1] - self.back) / FINE.1) + (p[0] - low).max(0.0);
            let w = share * cut.on;
            goes[0] += w * (up + (stands - up) * cut.own);
            goes[1] += w * (deep + (p[1] - deep) * cut.own);
            on += w;
        }
        (on > 0.0).then(|| ([goes[0] / on, goes[1] / on, self.inner + (p[2] - self.inner) * self.wide], on))
    }

    /// Is this in front of the back of an arm?
    fn past(&self, p: V) -> f32 {
        ease((p[1] - between(&self.behind, (p[2] - self.from) / self.apart)) / 0.02)
    }
}
