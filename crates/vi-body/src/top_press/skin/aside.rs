//! An arm or hand that is in a breast without carrying it (`fat`): the whole breast gives way to one side of it, the side
//! it has the shortest way to, and stays there until the arm is out or has gone past it. Nothing of it is ever drawn around
//! the arm or taken along when that goes away, and as every point goes the same way, by less the further off it is, none
//! gets past another one: it cannot fold. What it loses of its size there it gets back where nothing presses it.

use std::f32::consts::TAU;

use super::fat::Hand;
use super::soft::{Body, add, long};
use super::*;
use crate::hand_contact::PER_SIDE_PIECES;

/// Of each arm its forearm, and its hand from the wrist to the middle finger: how thick (metres).
const PARTS: usize = 2;
const HAND: f32 = 0.018;
const RAYS: [(usize, usize); 4] = [(2, 12), (1, 9), (3, 15), (4, 18)];
/// How soon a breast goes aside from an arm that comes into it, or is let through (seconds), and how soon the side turns
/// with an arm (1/s).
const COMES_S: f32 = 0.12;
const TURNS: f32 = 8.0;
/// Ways it could go that are looked at, and how much shorter one has to be to be taken instead of the one it goes.
const WAYS: usize = 16;
const BETTER: f32 = 0.93;
/// The same for one on the other side of the arm: it is let through only when it is well past.
const THROUGH: f32 = 0.4;
/// How much further a way counts out to her side, forward off her chest, back into it and down, up counts as it is.
const OUTWARD: f32 = 2.0;
const FORWARD: f32 = 0.8;
/// Skin before an arm that is in her chest has not got out of it: straight forward counts as this deep as well (metres).
const WITHIN: f32 = 0.25;
const BACK: f32 = 0.1;
/// Into her chest there is little way to go: that counts so much more for each metre.
const RIBS: f32 = 3.0;
const DOWN: f32 = 0.3;
/// The same down onto an arm that carries it.
const DOWN_ON: f32 = 1.5;
/// Ways along an arm that are looked at on their own (metres), and how far past its ends it still presses.
const PIECE: f32 = 0.02;
const ENDS: f32 = 0.06;
/// A touch dents a breast (`soft`): it goes aside as a whole from what would be deeper in it, from the first to the second
/// (metres).
const TOUCH: (f32, f32) = (0.016, 0.040);
/// What is further below the middle of an arm that carries it than this is not over it.
const UNDER: f32 = 0.03;
/// It presses the skin beside it along over this way, and so much further for what it is deep.
const BESIDE: (f32, f32) = (0.045, 1.0);
/// The flesh behind goes along over this way, and never less than so many times how deep it is.
const REACHES: (f32, f32) = (0.10, 2.6);
/// Air between.
const AIR: f32 = 0.002;
/// Room to grow begins at what presses it and is all there from here on (metres).
const FREE: f32 = 0.05;
/// It grows by no more than this share, and out to her side by so much of that.
const GROWS: f32 = 0.9;
/// The same for one on an arm, which another may press as well.
const GROWS_ON: f32 = 0.4;
const GROWS_OUT: f32 = 0.35;
const GROWS_DOWN: f32 = 0.6;
/// The middle of a breast seen from where it grows is so far in front of the point it grows from (metres).
const FROM: f32 = 0.06;

#[derive(Clone, Copy, Default)]
struct Side {
    way: V,
    on: f32,
}

/// One part of an arm as it is now.
#[derive(Clone, Copy)]
struct Part {
    at: V,
    line: V,
    long: f32,
    r: f32,
}

/// Something that presses a breast: one part of an arm, or (without a line) the other breast.
struct Push {
    part: Part,
    way: V,
    /// Along the arm: how deep it would be in the breast.
    deep: Vec<f32>,
    on: f32,
}

#[derive(Default)]
pub(super) struct Aside {
    sides: [[[Side; 2]; PARTS]; 2],
    /// How far each place of her skin is from all that presses it, 0 to 1.
    pub(super) room: Vec<f32>,
}

/// The hand as one line along each finger, from its palm to the second joint: a flat hand is wide.
fn parts(hands: &[Hand]) -> [[Vec<Part>; PARTS]; 2] {
    [0, 1].map(|arm| {
        let of = |k: usize| hands.iter().find(|h| h.part == arm * PER_SIDE_PIECES + k);
        let part = |a: V, b: V, r: f32| { let d = sub(b, a); let far = long(d); (far > 0.02).then(|| Part { at: a, line: d.map(|v| v / far), long: far, r }) };
        [of(0).and_then(|f| part(f.now[0], f.now[1], f.r)).into_iter().collect(), RAYS.iter().filter_map(|&(palm, finger)| part(of(palm)?.now[0], of(finger).or(of(palm)).map(|h| if h.part % PER_SIDE_PIECES == finger { h.now[0] } else { h.now[1] })?, HAND)).collect()]
    })
}

/// What `Aside::step` moves: every place of her skin and every point of the flesh, where they belong so far.
pub(super) struct Moves<'a> {
    pub(super) skin: &'a mut [V],
    pub(super) flesh: &'a mut [V],
    /// How freely each of them moves, 0 to 1, and the breast of each point of the flesh.
    pub(super) free: [&'a [f32]; 2],
    pub(super) side: &'a [usize],
}

impl Aside {
    /// `held`: her skin as the bones hold it. `carries`: how far each arm carries each breast, `swells`: how
    /// much more than it held one on an arm has to hold there to come out as large. Gives which breasts it moved.
    pub(super) fn step(&mut self, body: &Body, hands: &[Hand], held: &[V], m: &mut Moves, (carries, swells): ([[f32; 2]; 2], [f32; 2]), seconds: f32, [up, front]: [V; 2]) -> [bool; 2] {
        let parts = parts(hands);
        let across = cross(up, front);
        let of = [0, 1].map(|side| (0..held.len()).filter(|&i| usize::from(body.left[i]) == side && m.free[0][i] > 0.0).collect::<Vec<usize>>());
        // The skin that an arm can be in: of the breast alone.
        let core = [0, 1].map(|side| of[side].iter().copied().filter(|&i| body.breast[i] > 0.25).collect::<Vec<usize>>());
        if core.iter().any(|c| c.len() < 10) {
            return [false; 2];
        }
        let middle = |side: usize, at: &[V]| { let c = &core[side]; c.iter().fold([0.0; 3], |a, &i| add(a, at[i], 1.0 / c.len() as f32)) };
        let out = { let d = dot(sub(middle(1, held), middle(0, held)), across); [-d.signum(), d.signum()] };
        let mut pushes: [Vec<Push>; 2] = Default::default();
        // Is it pressed by an arm that does not carry it?
        let mut other = [false; 2];
        for (arm, k) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            for side in 0..2 {
                let whole = self.sides[arm][0][side];
                let s = &mut self.sides[arm][k][side];
                let on = 1.0 - ease(carries[arm][side]);
                let near: Vec<Part> = parts[arm][k].iter().copied().filter(|p| on > 0.0 && core[side].iter().any(|&i| p.near(m.skin[i]))).collect();
                let Some(part) = near.first() else {
                    *s = Side::default();
                    continue;
                };
                let deepest = |way: V, skin: &[V]| near.iter().flat_map(|p| p.deep(way, f32::MAX, &core[side], body, skin)).fold(0.0f32, f32::max);
                let down = if carries[1 - arm][side] > 0.0 { DOWN_ON } else { DOWN };
                let deep = |way: V| deepest(way, m.skin);
                let cost = |way: V| {
                    let [u, f, a] = [dot(way, up), dot(way, front), dot(way, across) * out[side]];
                    let deep = deep(way);
                    (deep + 0.005) * (1.0 + OUTWARD * a.max(0.0) + FORWARD * f.max(0.0) + (BACK + RIBS * deep) * (-f).max(0.0) + down * (-u).max(0.0)) + WITHIN * (f - 0.4).max(0.0)
                };
                let one = unit(cross(part.line, if dot(part.line, up).abs() < 0.8 { up } else { front }));
                let two = cross(part.line, one);
                let (best, short) = (0..WAYS).map(|k| { let (b, a) = (TAU * k as f32 / WAYS as f32).sin_cos(); let way = add(one.map(|v| v * a), two, b); (way, cost(way)) }).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
                let was = add(s.way, part.line, -dot(s.way, part.line));
                let mut to = 1.0;
                // One arm presses one way: the hand goes with the forearm that is in there too.
                let with = add(whole.way, part.line, -dot(whole.way, part.line));
                if k == 1 && whole.on > 0.0 && long(with) > 0.3 {
                    s.way = unit(with);
                } else if s.on <= 0.0 || long(was) < 0.2 {
                    s.way = best;
                } else {
                    s.way = unit(was);
                    let far = dot(s.way, best) < -0.3;
                    if short < if far { THROUGH } else { BETTER } * cost(s.way) {
                        // To the far side it does not turn: the arm is let through, and it goes there afresh.
                        if far { to = 0.0; } else { s.way = unit(add(s.way, best, 1.0 - (-TURNS * seconds).exp())); }
                    }
                }
                to *= ease((deepest(s.way, m.skin) - TOUCH.0) / (TOUCH.1 - TOUCH.0));
                s.on = (s.on + (to * on - s.on).clamp(-seconds / COMES_S, seconds / COMES_S)).min(on);
                if s.on <= 0.0 { continue; }
                // All of a hand presses at once: each place goes as far as the finger that presses it most.
                let all: Vec<Push> = near.iter().map(|&part| Push { part, way: s.way, deep: part.deep(s.way, f32::MAX, &core[side], body, m.skin), on: s.on }).filter(|p| p.deep.iter().any(|d| *d > 0.0)).collect();
                let goes = |p: V, free: f32| add(p, s.way, all.iter().map(|q| q.far(p) * free).fold(0.0, f32::max));
                if !all.is_empty() { m.all(&of[side], side, goes); }
                other[side] |= !all.is_empty() && carries[arm][side] == 0.0;
                pushes[side].extend(all);
            }
        }
        let lies = [0, 1].map(|side| carries[0][side].max(carries[1][side]) > 0.0);
        if pushes.iter().all(|p| p.is_empty()) && lies == [false; 2] {
            return [false; 2];
        }
        // Where one breast comes further to the middle than it hung it meets the other: each gives way by half.
        let inner = |side: usize, at: &[V]| core[side].iter().map(|&i| -dot(at[i], across) * out[side]).fold(f32::MIN, f32::max);
        let closer = (inner(0, m.skin) - inner(0, held) + inner(1, m.skin) - inner(1, held)).max(0.0);
        let mut moved = [0, 1].map(|s| !pushes[s].is_empty());
        if closer > 0.001 && lies == [false; 2] {
            for side in 0..2 {
                let edge = inner(side, m.skin);
                let way = across.map(|v| v * out[side]);
                let push = Push { part: Part { at: way.map(|v| v * -(edge - 0.5 * closer)), line: [0.0; 3], long: 0.0, r: 0.0 }, way, deep: vec![0.5 * closer; 2], on: 1.0 };
                m.all(&of[side], side, |p, free| push.goes(p, free));
                pushes[side].push(push);
                moved[side] = true;
            }
        }
        // What lies on an arm is over it.
        for (arm, k, side) in (0..8).map(|n| (n & 1, n >> 1 & 1, n >> 2)) {
            let on = ease(carries[arm][side]);
            let Some(&part) = parts[arm][k].first().filter(|p| on > 0.0 && dot(p.line, up).abs() < 0.8) else { continue };
            let way = unit(add(up, part.line, -dot(up, part.line)));
            let push = Push { part, way, deep: part.deep(way, UNDER, &core[side], body, m.skin), on };
            if push.deep.iter().any(|d| *d > 0.0) { m.all(&of[side], side, |p, free| push.goes(p, free)); }
        }
        self.room.clear();
        self.room.resize(held.len(), 1.0);
        // As large as before.
        let between = [0, 1].iter().fold([0.0; 3], |a, &s| add(a, middle(s, held), 0.5));
        let between = add(between, front, -0.1);
        for side in 0..2 {
            moved[side] |= lies[side];
            if !moved[side] { continue; }
            let on_arms: Vec<(Part, f32)> = (0..2).flat_map(|arm| parts[arm].iter().flat_map(|p| p.first()).map(move |p| (*p, ease(carries[arm][side])))).filter(|p| p.1 > 0.0).collect();
            let faces: Vec<[usize; 3]> = body.level.faces.iter().map(|f| f.map(|i| i as usize)).filter(|f| f.iter().all(|i| *i < held.len()) && usize::from(body.left[f[0]]) == side && f.iter().any(|&i| m.free[0][i] > 0.0)).collect();
            let middle = middle(side, m.skin);
            // Seen from between them: where they meet neither gains what the other loses.
            let six = |f: &[usize; 3], at: &dyn Fn(usize) -> V| { let [a, b, c] = f.map(|i| sub(at(i), between)); dot(cross(a, b), c) };
            let before: f32 = faces.iter().map(|f| six(f, &|i| held[i])).sum();
            let from = add(middle, front, -FROM);
            let grow = |p: V, free: f32| {
                let room = pushes[side].iter().map(|q| q.room(p)).fold(1.0f32, f32::min);
                let room = on_arms.iter().map(|(q, on)| 1.0 - on * (1.0 - ease((q.off(p) - q.r) / FREE))).fold(room, f32::min);
                let way = sub(p, from);
                // What lies on an arm does not hang down over it for that.
                let way = if lies[side] { add(way, up, (1.0 - GROWS_DOWN) * -dot(way, up).min(0.0)) } else { way };
                let aside = dot(way, across) * out[side];
                add(way, across, -out[side] * aside.max(0.0) * (1.0 - GROWS_OUT)).map(|v| v * room * free)
            };
            let mut goes = vec![[0.0f32; 3]; held.len()];
            of[side].iter().for_each(|&i| goes[i] = grow(m.skin[i], m.free[0][i] * body.breast[i].sqrt()));
            let keeps = if lies[side] { swells[side] * before.abs() } else { 0.0 };
            let size = |by: f32| faces.iter().map(|f| six(f, &|i| add(m.skin[i], goes[i], by))).sum::<f32>() - before - keeps * before.signum();
            let sign = before.signum();
            let (mut lo, mut hi) = (-0.2f32, if lies[side] && other[side] { GROWS_ON } else { GROWS });
            for _ in 0..7 {
                let mid = 0.5 * (lo + hi);
                if size(mid) * sign < 0.0 { lo = mid } else { hi = mid }
            }
            let by = 0.5 * (lo + hi);
            for i in (0..m.flesh.len()).filter(|&i| m.side[i] == side) {
                m.flesh[i] = add(m.flesh[i], grow(m.flesh[i], m.free[1][i]), by);
            }
            of[side].iter().for_each(|&i| {
                m.skin[i] = add(m.skin[i], goes[i], by);
                self.room[i] = pushes[side].iter().map(|q| q.room(m.skin[i])).fold(1.0f32, f32::min);
            });
        }
        moved
    }

    /// The way a breast goes from this part of a hand.
    pub(super) fn way(&self, part: usize, side: usize) -> (V, f32) {
        let s = &self.sides[part / PER_SIDE_PIECES][usize::from(part % PER_SIDE_PIECES != 0)][side];
        (s.way, s.on)
    }
}

impl Moves<'_> {
    fn all(&mut self, skin: &[usize], side: usize, goes: impl Fn(V, f32) -> V) {
        skin.iter().for_each(|&i| self.skin[i] = goes(self.skin[i], self.free[0][i]));
        (0..self.flesh.len()).filter(|&i| self.side[i] == side).for_each(|i| self.flesh[i] = goes(self.flesh[i], self.free[1][i]));
    }
}

impl Part {
    /// How far off its middle line that is.
    fn off(&self, p: V) -> f32 {
        let from = sub(p, self.at);
        long(add(from, self.line, -dot(from, self.line).clamp(0.0, self.long)))
    }

    fn near(&self, p: V) -> bool {
        self.off(p) < self.r + 0.02
    }

    /// How deep it is, piece by piece along it, in what is to be on that side of it.
    fn deep(&self, way: V, under: f32, core: &[usize], body: &Body, at: &[V]) -> Vec<f32> {
        let aside = cross(self.line, way);
        let r = self.r + AIR;
        let many = (self.long / PIECE).ceil() as usize + 1;
        let mut deep = vec![0.0f32; many];
        for &i in core {
            let from = sub(at[i], self.at);
            let l = dot(from, aside);
            if l.abs() >= r || dot(from, way) < -under { continue; }
            let t = dot(from, self.line);
            if t > -PIECE && t < self.long + PIECE {
                let need = ((r * r - l * l).sqrt() - dot(from, way)) * ease(body.breast[i] / 0.5);
                let k = ((t / PIECE).round().max(0.0) as usize).min(many - 1);
                deep[k] = deep[k].max(need);
            }
        }
        // Along the arm it goes over from one depth into the next.
        for _ in 0..3 {
            let was = deep.clone();
            let at = |k: isize| was[k.clamp(0, many as isize - 1) as usize];
            deep.iter_mut().zip(0isize..).for_each(|(d, k)| *d = (0.5 * at(k) + 0.25 * (at(k - 1) + at(k + 1))).max(at(k) * 0.97));
        }
        deep
    }
}

impl Push {
    /// How deep it is here, how far beside it that is, and how much of it still presses past its ends.
    fn here(&self, p: V) -> (f32, f32, f32) {
        let from = sub(p, self.part.at);
        if self.part.long == 0.0 {
            return (self.deep[0], 0.0, 1.0);
        }
        let t = dot(from, self.part.line);
        let past = (-t).max(t - self.part.long).max(0.0);
        let c = (t / PIECE).clamp(0.0, (self.deep.len() - 1) as f32);
        let k = (c as usize).min(self.deep.len() - 2);
        (self.deep[k] + (self.deep[k + 1] - self.deep[k]) * (c - k as f32), dot(from, cross(self.part.line, self.way)).abs(), 1.0 - ease(past / ENDS))
    }

    fn goes(&self, p: V, free: f32) -> V {
        add(p, self.way, self.far(p) * free)
    }

    /// How far what is here goes.
    fn far(&self, p: V) -> f32 {
        let (deep, l, on) = self.here(p);
        if on <= 0.0 || deep <= 0.0 {
            return 0.0;
        }
        let beside = 1.0 - ease((l - 0.5 * self.part.r) / (BESIDE.0 + BESIDE.1 * deep));
        let behind = ((dot(sub(p, self.part.at), self.way) - (self.part.r + AIR - deep)) / REACHES.0.max(REACHES.1 * deep)).clamp(0.0, 1.0);
        deep * (1.0 - behind).powi(2) * beside * on * self.on
    }

    /// How much room there is here, 0 at what presses and 1 away from it.
    fn room(&self, p: V) -> f32 {
        let (_, l, on) = self.here(p);
        let off = (dot(sub(p, self.part.at), self.way) - self.part.r).max(0.0).hypot((l - self.part.r).max(0.0));
        1.0 - on * self.on * (1.0 - ease(off / FREE))
    }
}
