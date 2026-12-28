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
/// Its top comes up by this much at most (metres), what has no room over the arm goes forward, over this way in front of
/// the arm less and less, and by so many times at most.
const RISES: f32 = 0.055;
const FORWARD: f32 = 2.2;
const LESS: f32 = 0.05;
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
    front: f32,
}

fn six(a: V, b: V, c: V, d: V) -> f32 {
    dot(cross(sub(b, a), sub(c, a)), sub(d, a))
}

impl Flesh {
    pub(super) fn new(places: &[(V, V)], soft: &[f32], left: &[bool], hangs: &[[(u16, f32); 8]], swings: &[bool]) -> Flesh {
        let mut f = Flesh { made: Vec::new(), holds: Vec::new(), soft: Vec::new(), side: Vec::new(), rides: Vec::new(), nearest: Vec::new(), ties: Vec::new(), cells: Vec::new(), sides: Vec::new(), skin: vec![Vec::new(); places.len()], front: 1.0 };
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
            *self = Fat { at: goal.clone(), speed: vec![[0.0; 3]; n], goal: goal.clone(), held: goal.clone(), hangs: [None; 2], carries: [[0.0; 2]; 2], swells: [0.0; 2], moves: false };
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
        f.carry(&mut goal, (x[0], &body.left), &arms, carried, [up, front]);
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
                for ((cell, size), side) in f.cells.iter().zip(&size).zip(&f.sides) {
                    let size = size * (1.0 + self.swells[*side]);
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
        let mut lost = [0.0f32; 2];
        for face in body.level.faces.iter().filter(|c| c.iter().all(|i| (*i as usize) < way.len())) {
            let [a, b, c] = face.map(|i| x[0][i as usize]);
            let [p, q, r] = face.map(|i| add(x[0][i as usize], way[i as usize], 1.0));
            lost[usize::from(body.left[face[0] as usize])] += dot(cross(a, b), c) - dot(cross(p, q), r);
        }
        let carried = self.carried();
        for (side, swell) in self.swells.iter_mut().enumerate() {
            *swell = if carried > 0.0 || lost[side] > PRESSED * whole[side] { (*swell + SWELLS * seconds * lost[side] / whole[side]).clamp(MOST_SWELL.0, MOST_SWELL.1) } else { *swell * (-6.0 * seconds).exp() };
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

    /// Where the points of a breast belong while arms carry it. Seen as columns that stand beside each other: each is
    /// lifted until its foot is on the arm, or on the line that hangs down in front of it. Where there is not room enough
    /// for it above the arm it gets lower and by as much wider, to the front, so that the breast keeps its size.
    fn carry(&self, goal: &mut [V], (skin, left): (&[V], &[bool]), arms: &[Option<Arm>; 2], carries: [[f32; 2]; 2], [up, front]: [V; 2]) {
        let aside = cross(up, front);
        for side in (0..2).filter(|&s| carries[0][s].max(carries[1][s]) > 0.0) {
            let Some(b) = self.breast(goal, side, [up, front]) else { continue };
            let mine: Vec<(usize, V)> = (0..goal.len()).filter(|&i| self.side[i] == side).map(|i| (i, [dot(goal[i], up), dot(goal[i], front), dot(goal[i], aside)])).collect();
            // Her skin under each column is what comes to lie on the arm.
            let mut low: Vec<(V, f32)> = (0..skin.len()).filter(|&k| usize::from(left[k]) == side && !self.skin[k].is_empty()).map(|k| [dot(skin[k], up), dot(skin[k], front), dot(skin[k], aside)]).filter(|q| q[0] < 0.5 * (b.up.0 + b.up.1)).map(|q| (q, (-(q[0] - b.up.0) / LOWEST).exp())).collect();
            low.sort_unstable_by(|a, b| a.0[2].total_cmp(&b.0[2]));
            for &(i, p) in mine.iter().filter(|m| self.soft[m.0] > 0.0) {
                // The arms where they cross this column, each as far as it carries here.
                let under = [0, 1].map(|k| arms[k].as_ref().filter(|_| carries[k][side] > 0.0).map(|arm| {
                    let (at, r, past) = arm.at(p[2]);
                    (at, r + SKIN, carries[k][side] * (1.0 - ease(past / ENDS)))
                }));
                let on = under.iter().flatten().map(|u| u.2).fold(0.0, f32::max);
                if on <= 0.0 {
                    continue;
                }
                let near = low.partition_point(|q| q.0[2] < p[2] - COLUMN)..low.partition_point(|q| q.0[2] < p[2] + COLUMN);
                let (sum, all) = low[near].iter().fold((0.0f32, 0.0f32), |a, (q, low)| {
                    let d = ((q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2)) / (COLUMN * COLUMN);
                    if d < 1.0 { let w = (1.0 - d).powi(2) * low; (a.0 + w * q[0], a.1 + w) } else { a }
                });
                let foot = if all > 0.0 { sum / all } else { p[0] };
                let back = under.iter().flatten().map(|u| u.0[1]).fold(f32::MAX, f32::min);
                // One that carries less here lies lower by that.
                let top = |u: &(V, f32, f32)| u.0[0] + u.1 - (1.0 - u.2) * 0.25;
                let ground = |deep: f32| {
                    let e = under.each_ref().map(|u| u.as_ref().map_or(-9.0, |u| {
                        let d = deep - u.0[1];
                        top(u) - if d > 0.0 { HANGS * ((d * d + u.1 * u.1).sqrt() - u.1) } else { 0.3 * d.abs().min(u.0[1] - back) }
                    }));
                    // Both, one running over into the other.
                    let (hi, lo) = (e[0].max(e[1]), e[0].min(e[1]));
                    hi + 0.25 * (0.02 - (hi - lo)).max(0.0).powi(2) / 0.02
                };
                let high = under.iter().flatten().map(top).fold(f32::MIN, f32::max);
                let until = under.iter().flatten().map(|u| u.0[1] + u.1 - (1.0 - u.2) * 0.1).fold(f32::MIN, f32::max);
                let wide = ((b.up.1 - b.up.0) / (b.up.1 + RISES - high).max(0.01)).clamp(1.0, FORWARD);
                // Forward from the ribs, as wide as the columns get there.
                let (mut deep, mut left, mut by) = (p[1].min(b.ribs), (p[1] - b.ribs).max(0.0), if p[1] > b.ribs { wide } else { 1.0 });
                while left > 0.0 {
                    by = 1.0 + (wide - 1.0) * (1.0 - ease((deep - until) / LESS));
                    let step = left.min(0.004);
                    (deep, left) = (deep + step * by, left - step);
                }
                let goes = [ground(deep) + (p[0] - foot).max(0.0) / by - p[0], deep - p[1]];
                // What hangs on the ribs stays there, but not what an arm is in the way of.
                let past = under.iter().flatten().map(|u| ease((p[1] - (u.0[1] - u.1)) / 0.02)).fold(0.0, f32::max);
                let share = on * ease(self.soft[i] / 0.2).max(past);
                goal[i] = add(add(goal[i], up, goes[0] * share), front, goes[1] * share);
            }
        }
    }
}
