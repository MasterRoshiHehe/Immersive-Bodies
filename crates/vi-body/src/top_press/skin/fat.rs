//! The flesh under the skin of her breasts, for `soft`: a coarse body of points from the skin down to the ribs, tied to
//! each other and kept at its size. A touch goes into it as a push and comes out elsewhere as a wave, it swings as one
//! heavy mass, and a forearm that lies across it lifts it up instead of going through it.

use super::super::sits::Place;
use super::soft::{Body, add, long};
use super::*;
use crate::hand_contact::PER_SIDE_PIECES;

/// Way between two points in the mesh as made (metres), and how far a point holds the skin around it, in those ways.
const APART: f32 = 0.0125;
const HOLDS: f32 = 2.3;
/// The flesh swings so often in a second on its own, and firmer by this towards the ribs.
const HEAVY_HZ: f32 = 2.1;
const RIBS_HZ: f32 = 12.0;
/// How hard a point pulls the next one along (1/s2): a touch crosses a breast in about a fifth of a second.
const PULLS: f32 = 250.0;
/// How soon the swing dies (1/s), and how much points beside each other take on each other's speed (1/s): that is the
/// thickness of fat, small shivers go first and the big slow swing last.
const DIES: f32 = 2.2;
const THICK: f32 = 8.0;
/// How soon the rest of a breast swells by what is pressed together in it (1/s), and by how much at most.
const SWELLS: f32 = 5.0;
const MOST_SWELL: f32 = 0.6;
/// Share of the swing of her bones that it feels.
const FEELS: f32 = 0.5;
const STEP_S: f32 = 1.0 / 240.0;
/// Times in each step that the cells are brought back to their size.
const ROUNDS: usize = 2;
/// A hand moves it no faster than this (metres a second).
const PRESSES: f32 = 1.2;
const BEHIND: f32 = 0.05;
/// A forearm that lies across a breast as level and slow as this carries it, fully after this time (seconds).
const LEVEL: f32 = 0.65;
const SLOW: f32 = 0.45;
const CARRIES_S: f32 = 0.4;
/// So far below and before the arm it takes the flesh along, and so much rather up than in.
const TAKES: f32 = 0.22;
const RATHER_UP: f32 = 0.45;
/// What touches a hand keeps this share of its speed in each step: fat does not spring off.
const STICKS: f32 = 0.7;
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
    pub(super) fn new(places: &[(V, V)], soft: &[f32], left: &[bool], hangs: &[[(u16, f32); 8]]) -> Flesh {
        let mut f = Flesh { made: Vec::new(), holds: Vec::new(), soft: Vec::new(), nearest: Vec::new(), ties: Vec::new(), cells: Vec::new(), sides: Vec::new(), skin: vec![Vec::new(); places.len()], front: 1.0 };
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
                f.made.push(p);
                f.holds.push(hold);
                f.soft.push(ease(high / (0.6 * top)) * ease(soft[near[0].1] / 0.5));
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
    /// How far each forearm carries what lies on it, 0 to 1.
    carries: [f32; 2],
    /// Which way out of each forearm a point took: 1 up, -1 in, 0 none yet.
    took: [Vec<i8>; 2],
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
            *self = Fat { at: goal.clone(), speed: vec![[0.0; 3]; n], goal: goal.clone(), carries: [0.0; 2], took: [vec![0; n], vec![0; n]], swells: [0.0; 2], moves: false };
        }
        let was = std::mem::replace(&mut self.goal, goal.clone());
        let steps = (seconds / STEP_S).ceil().max(1.0) as usize;
        let h = seconds / steps as f32;
        let soft: Vec<f32> = (0..n).map(|i| f.soft[i] * free[f.nearest[i] as usize]).collect();
        let swings = was.iter().zip(&goal).any(|(a, b)| long(sub(*a, *b)) > 0.0004);
        self.lift(f, &goal, hands, seconds);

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
        if !swings && !self.moves && close.is_empty() && self.carries == [0.0; 2] {
            return Vec::new();
        }

        // What it is held by: its place, the points around it, and its size.
        let rest: Vec<f32> = f.ties.iter().map(|t| long(sub(goal[t[0] as usize], goal[t[1] as usize]))).collect();
        let size: Vec<f32> = f.cells.iter().map(|c| { let [a, b, c, d] = c.map(|i| goal[i as usize]); six(a, b, c, d) }).collect();
        let light: Vec<f32> = soft.iter().map(|s| if *s > 0.02 { 1.0 } else { 0.0 }).collect();
        let back: Vec<f32> = soft.iter().map(|s| { let hz = HEAVY_HZ + (RIBS_HZ - HEAVY_HZ) * (1.0 - s).powi(3); 1.0 / (1.0 + 1.0 / ((hz * std::f32::consts::TAU).powi(2) * h * h)) }).collect();
        let give = 1.0 / (PULLS * h * h);
        let (dies, thick) = ((-DIES * h).exp(), 1.0 - (-THICK * h).exp());
        let feels = 1.0 - FEELS * amount;
        let carried = self.carries.map(ease);
        for (took, _) in self.took.iter_mut().zip(carried).filter(|(_, c)| *c <= 0.0) {
            took.fill(0);
        }
        let mut touched = vec![false; n];
        let mut total = vec![1e-6f32; n];
        f.skin.iter().flatten().for_each(|(k, w)| total[*k as usize] += w);
        let (mut push, mut hit, mut mean, mut many) = (vec![[0.0f32; 3]; n], vec![0.0f32; n], vec![[0.0f32; 3]; n], vec![0.0f32; n]);
        f.ties.iter().flatten().for_each(|i| many[*i as usize] += 1.0);
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let place = |i: usize| add(was[i].map(|v| v * (1.0 - t)), goal[i], t);
            let went: Vec<V> = (0..n).map(|i| sub(goal[i], was[i]).map(|v| v / steps as f32)).collect();
            let before: Vec<V> = (0..n).map(|i| add(self.at[i], went[i], feels)).collect();
            for i in 0..n {
                self.at[i] = if light[i] > 0.0 { add(before[i], self.speed[i], h) } else { place(i) };
                self.at[i] = add(self.at[i], sub(place(i), self.at[i]), back[i]);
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
                    let all: f32 = ways.iter().zip(&c).map(|(g, i)| light[*i] * dot(*g, *g)).sum();
                    // Never more than a share of the cell at once: a cell pressed flat has no way out.
                    let by = 0.6 * (size - six(p, q, r, s)) / all.max(0.05 * size.abs().powf(4.0 / 3.0)).max(1e-14);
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
                    add(a, sub(self.at[k], place(k)), *w)
                });
                let mut need = 0.0f32;
                for a in near.iter().map(|a| &hands[*a]) {
                    let ends = [0, 1].map(|e| add(a.was[e].map(|v| v * (1.0 - t)), a.now[e], t));
                    let to = from_line(skin, ends).0.map(|v| -v);
                    let up = dot(to, face[*i]);
                    let aside = dot(to, to) - up * up;
                    if aside < a.r * a.r && up > -BEHIND {
                        let whole = if a.part % PER_SIDE_PIECES == 0 { 1.0 - carried[a.part / PER_SIDE_PIECES] } else { 1.0 };
                        need = need.max(((a.r * a.r - aside).sqrt() - up) * whole);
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
                let mut by = if hit[i] > 0.0 { push[i].map(|v| v / hit[i] * (1.6 * hit[i] / total[i]).min(1.0)) } else { [0.0; 3] };
                // Arms in it: out of them, and up onto one that carries it.
                for a in hands.iter().filter(|a| a.part % PER_SIDE_PIECES == 0) {
                    let arm = a.part / PER_SIDE_PIECES;
                    let ends = [0, 1].map(|e| add(a.was[e].map(|v| v * (1.0 - t)), a.now[e], t));
                    if let Some(w) = f.out_of(self.at[i], ends, a.r + OVER, carried[arm], &mut self.took[arm][i]) {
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
        self.moves = fastest > RESTS.0 || farthest > RESTS.1;
        if !self.moves {
            self.at = goal.clone();
            self.speed.iter_mut().for_each(|v| *v = [0.0; 3]);
            return Vec::new();
        }
        let way: Vec<V> = f.skin.iter().map(|h| h.iter().fold([0.0; 3], |a, (k, w)| add(a, sub(self.at[*k as usize], goal[*k as usize]), *w))).collect();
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
            *swell = if carried > 0.0 { (*swell + SWELLS * seconds * lost[side] / whole[side]).clamp(0.0, MOST_SWELL) } else { *swell * (-6.0 * seconds).exp() };
        }
        way
    }

    #[cfg(test)]
    pub(super) fn size(&self, f: &Flesh) -> String {
        let all = |at: &[V]| { let mut v = [0.0f32; 2]; let mut turned = 0; f.cells.iter().zip(&f.sides).for_each(|(c, s)| { let [a, b, c, d] = c.map(|i| at[i as usize]); let k = six(a, b, c, d); v[*s] += k / 6e-6; turned += usize::from(k < 0.0); }); (v.map(|v| v.round()), turned) };
        format!("{} points {} ties {} cells, as held {:?} now {:?} swells {:?}", f.made.len(), f.ties.len(), f.cells.len(), all(&self.goal), all(&self.at), self.swells)
    }

    /// How far an arm carries a breast, 0 to 1.
    pub(super) fn carried(&self) -> f32 {
        ease(self.carries[0].max(self.carries[1]))
    }

    /// How much of a press this part of a hand leaves to the skin: none for an arm that carries the breast.
    pub(super) fn leaves(&self, part: usize) -> f32 {
        if part % PER_SIDE_PIECES == 0 { 1.0 - ease(self.carries[part / PER_SIDE_PIECES]) } else { 1.0 }
    }

    /// Whether each forearm lies across a breast, level and slow, and for how long.
    fn lift(&mut self, f: &Flesh, goal: &[V], hands: &[Hand], seconds: f32) {
        for (side, carries) in self.carries.iter_mut().enumerate() {
            let lies = hands.iter().find(|a| a.part == side * PER_SIDE_PIECES).is_some_and(|a| {
                let line = unit(sub(a.now[1], a.now[0]));
                let fast = [0, 1].map(|e| long(sub(a.now[e], a.was[e])) / seconds).into_iter().fold(0.0, f32::max);
                line[2].abs() < LEVEL && fast < SLOW && goal.iter().zip(&f.soft).filter(|(g, s)| **s > 0.3 && { let d = from_line(**g, a.now).0; dot(d, d) < a.r * a.r }).count() > 2
            });
            *carries = if lies { (*carries + seconds / CARRIES_S).min(1.0) } else { (*carries - seconds / CARRIES_S).max(0.0) };
        }
    }
}

/// From the nearest point of a line to `p`, and where along it that is.
fn from_line(p: V, ends: [V; 2]) -> (V, f32) {
    let line = sub(ends[1], ends[0]);
    let t = (dot(sub(p, ends[0]), line) / dot(line, line).max(1e-12)).clamp(0.0, 1.0);
    (sub(p, add(ends[0], line, t)), t)
}

impl Flesh {
    /// The way out of an arm for a point of the flesh, and up onto it or in behind it as far as it carries.
    fn out_of(&self, p: V, ends: [V; 2], r: f32, carries: f32, took: &mut i8) -> Option<V> {
        let (from, t) = from_line(p, ends);
        let far = long(from);
        if carries <= 0.0 {
            return (far < r && far > 1e-6).then(|| from.map(|v| v * (r / far - 1.0)));
        }
        let line = unit(sub(ends[1], ends[0]));
        // Past its ends it holds nothing.
        if (t <= 0.0 || t >= 1.0) && dot(from, line).abs() > r {
            return None;
        }
        let before = unit(cross(line, [0.0, 0.0, 1.0]));
        let before = if before[1] * self.front < 0.0 { before.map(|v| -v) } else { before };
        let up = cross(before, line);
        let up = if up[2] < 0.0 { up.map(|v| -v) } else { up };
        let (out, high) = (dot(from, before), dot(from, up));
        let takes = r + TAKES * carries;
        if high >= r || out <= -r || high < -takes || out > takes {
            return None;
        }
        let (rises, goes) = (r - high, out + r);
        // It stays with the way it took, unless the other is a good deal shorter.
        let rather = RATHER_UP * match took { 1 => 0.5, -1 => 2.0, _ => 1.0 };
        *took = if rises * rather < goes { 1 } else { -1 };
        Some(if *took > 0 { up.map(|v| v * rises) } else { before.map(|v| v * -goes) })
    }
}
