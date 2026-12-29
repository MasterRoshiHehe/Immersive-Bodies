//! The ball in each breast, the gland. An arm or a hand that does not carry a breast presses the fat over the ball first,
//! then it squeezes the ball together, against a wall where her ribs and her stomach are and against the other ball: what is
//! pressed flat one way gets wider the others. Only what the ball cannot take in that way moves the breast. The fat around
//! it goes along, and has a dent where something presses.

use super::fat::{Hand, Meets, from_line};
use super::soft::{Body, add, long};
use super::*;
use crate::hand_contact::PER_SIDE_PIECES;

/// A forearm, a hand and an upper arm. A hand is as thick as this, along each finger from palm to second joint.
const PARTS: usize = 3;
const HAND: f32 = 0.018;
const RAYS: [(usize, usize); 4] = [(2, 12), (1, 9), (3, 15), (4, 18)];
/// An upper arm counts from here on (share of the way from shoulder to elbow): above that her chest begins.
const BELOW_SHOULDER: f32 = 0.30;
/// A ball is pressed together to this share of its height at most, and gets there and back this soon (1/s).
const FLATTEST: f32 = 0.60;
/// One that lies on an arm rests there with all its weight and is round: the other arm presses it no flatter than this.
const FLATTEST_ON: f32 = 0.84;
const SQUEEZES: f32 = 18.0;
/// It gets no longer than this the other ways: what is pressed out of it past that goes into the fat around it.
const LONGEST: f32 = 1.25;
const LONGEST_ON: f32 = 1.10;
/// Above an arm in front of it nothing comes further forward: from its middle on up over this way (metres).
const ABOVE: f32 = 0.03;
/// The other breast can push it so far out to her side (metres).
const PUSHED: f32 = 0.030;
/// On an arm it is held: there it goes no further than this.
const PUSHED_ON: f32 = 0.015;
/// On two crossed arms nothing presses a breast from outside but the upper arm behind its front: before that it spreads out to
/// her side by up to the first (metres; none of it where the breasts meet), and lies less far forward by up to the second. So much
/// less far an upper arm presses into it, and so far before the middle of that arm (share of how thick it is, metres) there is room.
const SPREADS: (f32, f32) = (0.050, 0.040);
const SPREADS_ARM: f32 = 0.015;
const BEFORE_ARM: (f32, f32) = (0.2, 0.045);
/// Pressed together this much fat is left over it (metres).
const FAT_LEFT: f32 = 0.006;
/// Two balls beside each other touch at this share of their widths: they are soft where they meet.
const MEET: f32 = 0.95;
/// The underside of a breast goes down no further than this for an arm (metres).
const LOWER: f32 = 0.030;
/// Fat around the ball goes along with it, less and less over this share of its radius.
const AROUND: f32 = 0.9;
/// The ball goes home this soon (1/s) and no faster than this (metres a second), and never further away than this.
const HOME: f32 = 9.0;
const FASTEST: f32 = 1.6;
const FARTHEST: f32 = 0.09;
const TRIES: usize = 24;
/// An arm in front of it moves it down rather than up: by this share of its radius.
const SINKS: f32 = 0.45;
/// But not one so far below its middle (share of its radius): that is under it.
const LOW: f32 = 0.35;
/// To her side there is no more room than this (metres).
const TO_SIDE: f32 = 0.004;
/// Only an arm that carries it takes it further forward or up than this.
/// How much further up and forward one that lies on an arm goes for the other arm.
const ON_ARM: (f32, f32) = (0.010, 0.020);
const TO_TOP: f32 = 0.060;
const TO_ARM: f32 = 0.008;
/// How flat and how long the ball may get on an arm that carries it.
const SHAPE: (f32, f32) = (0.80, 1.18);
/// The wall: how far around a place skin tells where it is, and how close her fat can be pressed to it (metres).
const WALL: f32 = 0.030;
const FAT: f32 = 0.012;
const GRID: f32 = 0.020;
/// How soon a press comes and goes (seconds), and how soon it turns to a better way (1/s).
const COMES_S: f32 = 0.12;
const TURNS: f32 = 8.0;
/// An arm points straight at a breast when so little of the way to it goes aside.
const POINTS: f32 = 0.35;
/// Depth in steps along an arm (metres), and past its ends it presses less and less over this way.
const PIECE: f32 = 0.02;
const ENDS: f32 = 0.05;
/// A press this shallow is for the skin alone, from the second on it is all here (metres).
const TOUCH: (f32, f32) = (0.004, 0.016);
/// Flesh so far under the middle of an arm that carries it comes up onto it (metres).
const UNDER: f32 = 0.03;
/// A dent goes over into the skin beside the arm over this way: metres, and share of its depth.
const BESIDE: (f32, f32) = (0.020, 0.7);
/// What lies behind the dent goes along up to this far (metres; share of its depth).
const REACHES: (f32, f32) = (0.06, 2.6);
const AIR: f32 = 0.002;
/// What the dent takes the ball gives back, where nothing presses it: at most this much larger, on an arm and off it.
const GROWS: f32 = 0.25;
const GROWS_ON: f32 = 0.40;
/// Room around what presses, over this way (metres).
const FREE: f32 = 0.05;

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

/// One part of an arm that presses a breast.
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
    /// How far each ball is from where it belongs: up, forward, across.
    off: [V; 2],
    /// How each ball is squeezed (rows; up, forward, across; nothing: as it is).
    flat: [Option<[V; 3]>; 2],
    /// How far each place of her skin is from all that presses it, 0 to 1.
    pub(super) room: Vec<f32>,
}

/// The parts of each arm. The hand is one line along each finger, from its palm to the second joint: a flat hand is wide.
fn parts(hands: &[Hand], uppers: &[Option<([V; 2], f32)>; 2]) -> [[Vec<Part>; PARTS]; 2] {
    [0, 1].map(|arm| {
        let of = |k: usize| hands.iter().find(|h| h.part == arm * PER_SIDE_PIECES + k);
        let part = |a: V, b: V, r: f32| { let d = sub(b, a); let far = long(d); (far > 0.02).then(|| Part { at: a, line: d.map(|v| v / far), long: far, r }) };
        [
            of(0).and_then(|f| part(f.now[0], f.now[1], f.r)).into_iter().collect(),
            RAYS.iter().filter_map(|&(palm, finger)| part(of(palm)?.now[0], of(finger).or(of(palm)).map(|h| if h.part % PER_SIDE_PIECES == finger { h.now[0] } else { h.now[1] })?, HAND)).collect(),
            uppers[arm].and_then(|([a, b], r)| part(add(a, sub(b, a), BELOW_SHOULDER), b, r)).into_iter().collect(),
        ]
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

/// Her ribs and her stomach, how far forward they are at each place, up and across.
struct Wall {
    lo: [f32; 2],
    count: [usize; 2],
    at: Vec<f32>,
}

impl Wall {
    /// `rim`: skin around the breasts, `torso`: the rest of her front, all as up, forward, across.
    fn new(rim: &[V], torso: &[V]) -> Wall {
        let flat = super::fat::plane(&rim.iter().map(|p| [p[2], p[1], p[0]]).collect::<Vec<V>>());
        let edge = |k: usize| rim.iter().map(|p| p[k]).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        let (tall, wide) = (edge(0), edge(2));
        let lo = [tall.0 - 0.20, wide.0 - 0.06];
        let count = [((tall.1 + 0.06 - lo[0]) / GRID) as usize + 2, ((wide.1 + 0.06 - lo[1]) / GRID) as usize + 2];
        let mut sums = vec![[0.0f32; 2]; count[0] * count[1]];
        for p in rim.iter().chain(torso) {
            let at = [(p[0] - lo[0]) / GRID, (p[2] - lo[1]) / GRID];
            let reach = 2.0 * WALL / GRID;
            let span = |k: usize| (at[k] - reach).ceil().max(0.0) as usize..((at[k] + reach).floor() + 1.0).clamp(0.0, count[k] as f32) as usize;
            // How much it counts there: the same up and down in every column.
            let counts = |k: usize| span(k).map(|a| (a, (-0.5 * ((a as f32 - at[k]) * GRID / WALL).powi(2)).exp())).collect::<Vec<_>>();
            let beside = counts(1);
            for (a, u) in counts(0) {
                for (b, w) in &beside {
                    let w = u * w;
                    let s = &mut sums[a * count[1] + b];
                    *s = [s[0] + w * p[1], s[1] + w];
                }
            }
        }
        let at = sums.iter().enumerate().map(|(k, s)| {
            let plane = flat[0] + flat[1] * (lo[1] + GRID * (k % count[1]) as f32) + flat[2] * (lo[0] + GRID * (k / count[1]) as f32);
            (s[0] + plane) / (s[1] + 1.0)
        }).collect();
        Wall { lo, count, at }
    }

    /// How far forward it is behind a place (up, forward, across).
    fn front(&self, p: V) -> f32 {
        let at = |k: usize, v: f32| { let c = ((v - self.lo[k]) / GRID).clamp(0.0, self.count[k] as f32 - 1.001); (c as usize, c.fract()) };
        let ((a, s), (b, t)) = (at(0, p[0]), at(1, p[2]));
        let of = |a: usize, b: usize| self.at[a * self.count[1] + b];
        (of(a, b) * (1.0 - t) + of(a, b + 1) * t) * (1.0 - s) + (of(a + 1, b) * (1.0 - t) + of(a + 1, b + 1) * t) * s
    }
}

/// The ball of a breast: its middle and radius, and how much of a place there is ball.
#[derive(Clone, Copy)]
struct Ball {
    at: V,
    r: f32,
}

impl Ball {
    fn of(points: impl Iterator<Item = V> + Clone) -> Option<Ball> {
        let (sum, many) = points.clone().fold(([0.0; 3], 0.0f32), |a, p| (add(a.0, p, 1.0), a.1 + 1.0));
        if many < 20.0 {
            return None;
        }
        let at = sum.map(|v| v / many);
        Some(Ball { at, r: (points.map(|p| { let d = sub(p, at); dot(d, d) }).sum::<f32>() / many * 5.0 / 3.0).sqrt() })
    }

    fn share(&self, p: V) -> f32 {
        1.0 - ease((long(sub(p, self.at)) / self.r - 1.0) / AROUND)
    }
}

/// `f` (rows) no flatter and no longer than this in any way.
fn firm(f: [V; 3], (flattest, longest): (f32, f32)) -> [V; 3] {
    let mut m: [V; 3] = std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| f[k][r] * f[k][c]).sum()));
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0f32]];
    for (p, q) in (0..18).map(|k| [(0, 1), (0, 2), (1, 2)][k % 3]) {
        let (s, c) = (0.5 * (2.0 * m[p][q]).atan2(m[p][p] - m[q][q])).sin_cos();
        for row in m.iter_mut().chain(&mut v) { let (a, b) = (row[p], row[q]); (row[p], row[q]) = (c * a + s * b, c * b - s * a); }
        for k in 0..3 { let (a, b) = (m[p][k], m[q][k]); (m[p][k], m[q][k]) = (c * a + s * b, c * b - s * a); }
    }
    let by: V = std::array::from_fn(|k| { let s = m[k][k].max(1e-6).sqrt(); s.clamp(flattest, longest) / s });
    let back: [V; 3] = std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| v[r][k] * by[k] * v[c][k]).sum()));
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| f[r][k] * back[k][c]).sum()))
}

const SQUARE: [V; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn turned(f: &[V; 3], v: V) -> V {
    f.map(|row| dot(row, v))
}

/// How far a ball squeezed by `f` (symmetric) reaches this way, as a share of its radius.
fn reach(f: &[V; 3], way: V) -> f32 {
    long(turned(f, way))
}

/// `f` pressed to this share of itself along `way`, and as much wider the other ways: it holds as much as before.
fn squeeze(f: &mut [V; 3], way: V, to: f32) {
    let (a, b) = (to.sqrt(), to.powf(-0.25));
    let s: [V; 3] = std::array::from_fn(|r| std::array::from_fn(|c| (a - b) * way[r] * way[c] + if r == c { b } else { 0.0 }));
    let times = |p: &[V; 3], q: &[V; 3]| -> [V; 3] { std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| p[r][k] * q[k][c]).sum())) };
    *f = times(&times(&s, f), &s);
}

/// How points went from `x` to `y` as a whole: the middle of both and the turn and stretch between (rows).
fn went(points: impl Iterator<Item = (V, V)> + Clone) -> Option<(V, V, [V; 3])> {
    let (a, b, many) = points.clone().fold(([0.0; 3], [0.0; 3], 0.0f32), |s, (x, y)| (add(s.0, x, 1.0), add(s.1, y, 1.0), s.2 + 1.0));
    let (a, b) = (a.map(|v| v / many.max(1.0)), b.map(|v| v / many.max(1.0)));
    let (mut xx, mut yx) = ([[0.0f32; 3]; 3], [[0.0f32; 3]; 3]);
    for (x, y) in points {
        let (x, y) = (sub(x, a), sub(y, b));
        for (r, c) in (0..9).map(|k| (k / 3, k % 3)) {
            xx[r][c] += x[r] * x[c];
            yx[r][c] += y[r] * x[c];
        }
    }
    let [p, q, r] = xx;
    let whole = dot(p, cross(q, r));
    if many < 20.0 || !(whole.abs() > 1e-18) {
        return None;
    }
    let back = [cross(q, r), cross(r, p), cross(p, q)].map(|v| v.map(|v| v / whole));
    Some((a, b, std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| yx[r][k] * back[k][c]).sum()))))
}

impl Aside {
    /// `held`: her skin as the bones hold it, and the flesh. `carries`: how far each arm carries each breast, `swells`: how
    /// much more than it held one on an arm has to hold there to come out as large. Gives which breasts it moved.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn step(&mut self, body: &Body, hands: &[Hand], uppers: &[Option<([V; 2], f32)>; 2], (held, inside): (&[V], &[V]), m: &mut Moves, (carries, meets, swells): ([[f32; 2]; 2], [[Meets; 2]; 2], [f32; 2]), seconds: f32, [up, front]: [V; 2]) -> [bool; 2] {
        let parts = parts(hands, uppers);
        let across = cross(up, front);
        let to = |p: V| [dot(p, up), dot(p, front), dot(p, across)];
        let from = |v: V| add(add(up.map(|u| u * v[0]), front, v[1]), across, v[2]);
        let of = [0, 1].map(|side| (0..held.len()).filter(|&i| usize::from(body.left[i]) == side && m.free[0][i] > 0.0).collect::<Vec<usize>>());
        // The skin that an arm can be in: of the breast alone.
        let core = [0, 1].map(|side| of[side].iter().copied().filter(|&i| body.breast[i] > 0.25).collect::<Vec<usize>>());
        let lies = [0, 1].map(|side| carries[0][side].max(carries[1][side]) > 0.0);
        let crossed = [0, 1].map(|side| ease(carries[0][side].min(carries[1][side])));
        let in_ball = [0, 1].map(|side| (0..inside.len()).filter(|&i| m.side[i] == side && body.flesh.ball[i] > 0.5).collect::<Vec<usize>>());
        let near = |side: usize| parts.iter().flatten().flatten().any(|p| core[side].iter().step_by(3).any(|&i| p.off(m.skin[i]) < p.r + 0.03));
        let touched = [near(0), near(1)];
        if core.iter().any(|c| c.len() < 10) || (touched == [false; 2] && lies == [false; 2] && self.off.iter().all(|o| long(*o) < 1e-4)) {
            *self = Aside::default();
            return [false; 2];
        }
        let balls = |at: &[V]| [0, 1].map(|side| Ball::of(in_ball[side].iter().map(|&i| at[i])));
        let ([Some(a), Some(b)], [Some(c), Some(d)]) = (balls(inside), balls(m.flesh)) else { return [false; 2] };
        // As they hang, and as arms carry them.
        let (hung, laid) = ([a, b], [Ball { at: c.at, r: a.r }, Ball { at: d.at, r: b.r }]);
        let out = { let d = dot(sub(b.at, a.at), across); [-d.signum(), d.signum()] };
        let rim: Vec<V> = (0..held.len()).filter(|&i| (0.02..0.2).contains(&body.breast[i])).map(|i| to(held[i])).collect();
        let middle = to(add(a.at.map(|v| v * 0.5), b.at, 0.5));
        let torso: Vec<V> = (0..held.len()).filter(|&i| body.breast[i] <= 0.02).map(|i| to(held[i])).filter(|p| p[1] > middle[1] - 0.16 && (p[2] - middle[2]).abs() < 0.14).collect();
        let wall = Wall::new(&rim, &torso);

        // The balls first, each as one piece.
        let homes = laid.map(|b| to(b.at));
        let was = self.off;
        let mut at = homes;
        let lines: Vec<(usize, usize, Part)> = (0..2).flat_map(|arm| parts[arm].iter().enumerate().flat_map(move |(k, p)| p.iter().map(move |p| (arm, k, Part { at: to(p.at), line: to(p.line), ..*p })))).collect();
        let walls = [0, 1].map(|s| (homes[s][1] - wall.front(homes[s])).max(0.02));
        let apart = homes[0][2] - homes[1][2];
        let first = apart.signum();
        let mut flat = [SQUARE; 2];
        let mut pushed = [0.0f32; 2];
        let out_most = lies.map(|on| if on { PUSHED_ON } else { PUSHED });
        let most_of = lies.map(|on| if on { (FLATTEST_ON, LONGEST_ON) } else { (FLATTEST, LONGEST) });
        for _ in 0..TRIES {
            for side in 0..2 {
                let r = hung[side].r;
                for (arm, k, p) in &lines {
                    // An arm that carries it is under it already.
                    let on = if *k == 2 { 1.0 } else { 1.0 - ease(carries[*arm][side]) };
                    let d = sub(at[side], p.nearest(at[side]));
                    if on <= 0.0 || long(d) > p.r + 2.0 * r { continue; }
                    // One before it goes over it, never under.
                    let before = *k != 2 && meets[*arm][side] == Meets::Before;
                    let mut way = unit(if before && d[1] < 0.0 && d[0] < LOW * r { [d[0] - SINKS * r, d[1], d[2]] } else { d });
                    // Out to her side there is no room, and an upper arm only ever keeps it from there.
                    if *k == 2 { way = unit([0.3 * way[0], 0.5 * way[1].max(-0.2), way[2] - out[side]]); }
                    if way[2] * out[side] > 0.0 { way[2] = 0.0; way = unit(way); }
                    // One that the other pushes out goes against her upper arm.
                    let less = if *k == 2 { pushed[side].min(out_most[side]) + SPREADS_ARM * crossed[side] } else { 0.0 };
                    let need = (p.r + FAT_LEFT + reach(&flat[side], way) * r - less - long(d)) * on;
                    if need <= 0.0 { continue; }
                    // It is squeezed first: its far side stays where it is.
                    let tall = reach(&flat[side], way);
                    let by = (0.5 * need / (2.0 * r)).min(tall - most_of[side].0).max(0.0);
                    if by > 0.0 { squeeze(&mut flat[side], way, (tall - by) / tall); }
                    let rest = (need - 2.0 * r * by - 0.5 * need * f32::from(by > 0.0)).max(0.0);
                    at[side] = add(at[side], way, r * by + 0.5 * rest);
                }
                flat[side] = firm(flat[side], most_of[side]);
                let far = |way: V| reach(&flat[side], way) * r;
                let (tall, deep, wide) = (far([1.0, 0.0, 0.0]), far([0.0, 1.0, 0.0]), far([0.0, 0.0, 1.0]));
                at[side][1] = at[side][1].max(wall.front(at[side]) + walls[side] * (deep / r).min(1.0));
                at[side][1] = at[side][1].min(homes[side][1] + if lies[side] { ON_ARM.1 } else { TO_SIDE });
                let most = homes[side][2] * out[side] + r + TO_SIDE + pushed[side].min(out_most[side]) - wide;
                at[side][2] = (at[side][2] * out[side]).min(most.max(homes[side][2] * out[side] - 0.3 * r)) * out[side];
                // What an arm carries it cannot sink through.
                let low = if lies[side] { homes[side][0] - TO_ARM } else { homes[side][0] - r - LOWER + tall };
                at[side][0] = at[side][0].clamp(low.min(homes[side][0]), homes[side][0] + if lies[side] { ON_ARM.0 } else { TO_TOP });
            }
            // Beside each other neither gets through the other: both give way.
            let wide = [0, 1].map(|s| reach(&flat[s], [0.0, 0.0, 1.0]) * hung[s].r);
            let closer = apart.abs().min(MEET * (wide[0] + wide[1])) - (at[0][2] - at[1][2]) * first;
            if closer > 0.0 {
                // They press each other flatter first, as far as they can.
                let mut closer = closer;
                for side in 0..2 {
                    let share = wide[side] / hung[side].r;
                    let by = (0.25 * closer / hung[side].r).min(share - most_of[side].0).max(0.0);
                    if by > 0.0 { squeeze(&mut flat[side], [0.0, 0.0, 1.0], (share - by) / share); }
                    closer -= 0.5 * by * hung[side].r;
                }
                at[0][2] += 0.5 * closer * first;
                at[1][2] -= 0.5 * closer * first;
                // The one that an arm drives over the middle pushes the other out.
                for side in 0..2 { if (at[1 - side][2] - homes[1 - side][2]) * out[side] > (homes[side][2] - at[side][2]) * out[side] { pushed[side] += 0.5 * closer; } }
            }
        }
        let mut moved = [false; 2];
        for side in 0..2 {
            let goes = sub(at[side], homes[side]);
            let goes = goes.map(|v| v * (FARTHEST / long(goes).max(1e-6)).min(1.0));
            let step = sub(goes, was[side]);
            // Out of the way of an arm at once, back again slower.
            let by = if long(goes) < long(was[side]) { 1.0 - (-HOME * seconds).exp() } else { 1.0 };
            self.off[side] = add(was[side], step, (FASTEST * seconds / long(step).max(1e-6)).min(by));
            if long(self.off[side]) < 1e-5 { self.off[side] = [0.0; 3]; }
            let (now, by) = (self.flat[side].unwrap_or(SQUARE), 1.0 - (-SQUEEZES * seconds).exp());
            let now: [V; 3] = std::array::from_fn(|k| add(now[k], sub(flat[side][k], now[k]), by));
            self.flat[side] = (0..9).any(|k| (now[k / 3][k % 3] - SQUARE[k / 3][k % 3]).abs() > 1e-3).then_some(now);
            moved[side] = lies[side] || touched[side] || self.off[side] != [0.0; 3] || self.flat[side].is_some();
            if !moved[side] { continue; }
            // On an arm it is still a ball: then it goes and is squeezed as one piece.
            let Some((x, y, f)) = went(in_ball[side].iter().map(|&i| (inside[i], m.flesh[i]))) else { continue };
            let (f, y) = (firm(f, SHAPE), add(y, from(self.off[side]), 1.0));
            let press = self.flat[side].unwrap_or(SQUARE);
            let there = |p: V| { let d = sub(p, x); add(y, from(turned(&press, to([dot(f[0], d), dot(f[1], d), dot(f[2], d)]))), 1.0) };
            let way = from(self.off[side]);
            // Above an arm in front of it her skin stays as it is: it gets wider below that and beside it.
            let fronts: Vec<Part> = (0..2).filter(|&arm| meets[arm][side] == Meets::Before).flat_map(|arm| parts[arm][..2].iter().flatten()).copied().collect();
            let above = |p: V, goes: V| {
                let to = sub(goes, p);
                let ahead = dot(to, front);
                if ahead <= 0.0 { return goes; }
                let over = fronts.iter().map(|q| { let n = q.nearest(p); let d = sub(p, n); ease(dot(d, up) / ABOVE) * (1.0 - ease((long(add(d, up, -dot(d, up))) - 0.08) / 0.05)) }).fold(0.0f32, f32::max);
                add(goes, front, -ahead * over)
            };
            let goes = |p: V, now: V, free: f32| {
                let w = hung[side].share(p) * free;
                let now = add(now, way, laid[side].share(now) * free * (1.0 - w));
                above(p, add(now, sub(there(p), now), w))
            };
            for &i in &of[side] { m.skin[i] = goes(held[i], m.skin[i], m.free[0][i]); }
            for i in (0..inside.len()).filter(|&i| m.side[i] == side) { m.flesh[i] = goes(inside[i], m.flesh[i], m.free[1][i]); }
        }

        // What an arm is in after that has a dent there.
        let mut pushes: [Vec<Push>; 2] = Default::default();
        for (arm, k) in [(0, 2), (1, 2), (0, 0), (1, 0), (0, 1), (1, 1)] {
            for side in 0..2 {
                let s = &mut self.sides[arm][k][side];
                let on = if k == 2 { 1.0 } else { 1.0 - ease(carries[arm][side]) };
                // A hand that came from the front is still there when it is so deep that no skin is near it.
                let went_in = (k == 1 && long(s.way) > 0.2 && dot(s.way, front) < -0.3).then_some(s.way);
                let near: Vec<Part> = parts[arm][k].iter().copied().filter(|p| on > 0.0 && (core[side].iter().any(|&i| p.off(m.skin[i]) < p.r + 0.02) || went_in.is_some_and(|way| p.deep(way, f32::MAX, &core[side], body, m.skin).iter().any(|d| *d > 0.0)))).collect();
                let Some(part) = near.first() else {
                    *s = Side::default();
                    continue;
                };
                // Toward the middle of the flesh there: from the top of the breast on her ribs down to its ball.
                let ball = add(laid[side].at, from(self.off[side]), 1.0);
                let root = { let p = add(homes[side], [2.0 * hung[side].r, 0.0, 0.0], 1.0); from([p[0], wall.front(p) + FAT, p[2]]) };
                let (a, b) = (part.at, add(part.at, part.line, part.long));
                let (p, q) = closest([root, ball], [a, b]);
                let mut d = sub(p, q);
                if k == 2 { d = add(d, across, -out[side] * 0.05); }
                let was = add(s.way, part.line, -dot(s.way, part.line));
                let best = {
                    let v = add(d, part.line, -dot(d, part.line));
                    // One that points straight at it has no side of its own: it stays on the one it is on.
                    if long(was) > 0.2 && long(v) < POINTS * long(d) { unit(was) } else if long(v) > 1e-4 { unit(v) } else { front.map(|v| -v) }
                };
                let mut comes = 1.0;
                if s.on <= 0.0 || long(was) < 0.2 {
                    s.way = best;
                } else if k == 1 && dot(was, front) < -0.3 && dot(best, front) > -0.3 {
                    // A hand that came from the front stays before her skin, however deep it is.
                    s.way = unit(was);
                } else if dot(was, best) < -0.3 {
                    // To the far side it does not turn: the arm is let through, and it goes there afresh.
                    (s.way, comes) = (unit(was), 0.0);
                } else {
                    s.way = unit(add(was, sub(best, was), 1.0 - (-TURNS * seconds).exp()));
                }
                let way = s.way;
                let deepest = near.iter().flat_map(|p| p.deep(way, f32::MAX, &core[side], body, m.skin)).fold(0.0f32, f32::max);
                comes *= ease((deepest - TOUCH.0) / (TOUCH.1 - TOUCH.0));
                s.on = (s.on + (comes * on - s.on).clamp(-seconds / COMES_S, seconds / COMES_S)).min(on);
                if s.on <= 0.0 { continue; }
                // All of a hand presses at once: each place goes as far as the finger that presses it most.
                let all: Vec<Push> = near.iter().map(|&part| Push { part, way, deep: part.deep(way, f32::MAX, &core[side], body, m.skin), on: s.on }).filter(|p| p.deep.iter().any(|d| *d > 0.0)).collect();
                if !all.is_empty() {
                    m.all(&of[side], side, |p, free| {
                        let goes = add(p, way, all.iter().map(|q| q.far(p) * free).fold(0.0, f32::max));
                        // Up against the wall it is as flat as it gets. Under a hand it goes on, or it would be seen through it.
                        let (before, after) = (dot(p, front), dot(goes, front));
                        let least = if k == 1 { after } else { (wall.front(to(goes)) + FAT).min(before) };
                        add(goes, front, (least - after).max(0.0))
                    });
                }
                moved[side] |= !all.is_empty();
                pushes[side].extend(all);
            }
        }
        // On crossed arms it lies broad, not far out before her.
        for side in (0..2).filter(|&s| crossed[s] > 0.0) {
            let span = core[side].iter().map(|&i| m.skin[i]).fold([9.0f32, -9.0, -9.0], |a, p| { let o = dot(p, across) * out[side]; [a[0].min(o), a[1].max(o), a[2].max(dot(p, front))] });
            let uppers: Vec<Part> = (0..2).flat_map(|arm| parts[arm][2].first()).copied().collect();
            let back = wall.front(homes[side]) + FAT;
            let (by, deep) = (crossed[side], (span[2] - back).max(0.02));
            m.all(&of[side], side, |p, free| {
                let far = (dot(p, across) * out[side] - span[0]) / (span[1] - span[0]).max(0.02);
                let near = uppers.iter().min_by(|a, b| a.off(p).total_cmp(&b.off(p)));
                let room = near.map_or(1.0, |a| ease((dot(sub(p, a.nearest(p)), front) - BEFORE_ARM.0 * a.r) / BEFORE_ARM.1));
                let ahead = ((dot(p, front) - back) / deep).clamp(0.0, 1.0);
                add(add(p, across, out[side] * SPREADS.0 * by * free * far.clamp(0.0, 1.0) * room), front, -SPREADS.1 * by * free * ahead * ahead)
            });
        }
        // What lies on an arm is over it.
        for (arm, k, side) in (0..8).map(|n| (n & 1, n >> 1 & 1, n >> 2)) {
            let on = ease(carries[arm][side]);
            let Some(&part) = parts[arm][k].first().filter(|p| on > 0.0 && dot(p.line, up).abs() < 0.8) else { continue };
            let way = unit(add(up, part.line, -dot(up, part.line)));
            let push = Push { part, way, deep: part.deep(way, UNDER, &core[side], body, m.skin), on };
            if push.deep.iter().any(|d| *d > 0.0) { m.all(&of[side], side, |p, free| push.goes(p, free)); }
        }
        (0..held.len()).filter(|&i| moved[usize::from(body.left[i])] && m.free[0][i] > 0.0).for_each(|i| m.skin[i] = add(held[i], body.rooted(i, sub(m.skin[i], held[i])), 1.0));
        self.room.clear();
        self.room.resize(held.len(), 1.0);
        // As large as before: seen from between them, where they meet neither gains what the other loses.
        let between = body.middle(held);
        for side in (0..2).filter(|&s| moved[s]) {
            let on_arms: Vec<(Part, f32)> = (0..2).flat_map(|arm| parts[arm][..2].iter().flat_map(|p| p.first()).map(move |p| (*p, ease(carries[arm][side])))).filter(|p| p.1 > 0.0).collect();
            // Where one goes over the middle alone, the other has as much less room.
            let faces: Vec<[usize; 3]> = body.level.faces.iter().map(|f| f.map(|i| i as usize)).filter(|f| f.iter().all(|i| *i < held.len()) && (usize::from(body.left[f[0]]) == side || !moved[1 - side]) && f.iter().any(|&i| m.free[0][i] > 0.0)).collect();
            let six = |f: &[usize; 3], at: &dyn Fn(usize) -> V| { let [a, b, c] = f.map(|i| sub(at(i), between)); dot(cross(a, b), c) };
            let before: f32 = faces.iter().map(|f| six(f, &|i| held[i])).sum();
            let ball = Ball { at: add(laid[side].at, from(self.off[side]), 1.0), r: hung[side].r };
            let grow = |p: V, free: f32| {
                let room = pushes[side].iter().map(|q| q.room(p)).fold(1.0f32, f32::min);
                let room = on_arms.iter().map(|(q, on)| 1.0 - on * (1.0 - ease((q.off(p) - q.r) / FREE))).fold(room, f32::min);
                let way = sub(p, ball.at);
                // Not out to her side, there is no room.
                let aside = dot(way, across) * out[side];
                add(way, across, -out[side] * aside.max(0.0)).map(|v| v * room * free * ball.share(p))
            };
            let mut goes = vec![[0.0f32; 3]; held.len()];
            of[side].iter().for_each(|&i| goes[i] = grow(m.skin[i], m.free[0][i]));
            let keeps = if lies[side] { swells[side] * before.abs() * if moved[1 - side] { 1.0 } else { 0.5 } } else { 0.0 };
            let sign = before.signum();
            // What it holds as it grows, worked out once for every share of the way.
            let grows = faces.iter().fold([0.0f32; 4], |s, f| {
                let ([a, b, c], [p, q, r]) = (f.map(|i| sub(m.skin[i], between)), f.map(|i| goes[i]));
                let (ab, pq) = (cross(a, b), cross(p, q));
                let mixed = add(cross(a, q), cross(p, b), 1.0);
                [s[0] + dot(ab, c), s[1] + dot(ab, r) + dot(mixed, c), s[2] + dot(mixed, r) + dot(pq, c), s[3] + dot(pq, r)]
            });
            let size = |by: f32| grows[0] + by * (grows[1] + by * (grows[2] + by * grows[3])) - before - keeps * sign;
            let (mut lo, mut hi) = (-0.1f32, if lies[side] { GROWS_ON } else { GROWS });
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

    /// How tall, deep and wide each ball is, as shares of how it hangs.
    #[cfg(test)]
    pub(super) fn squeezed(&self) -> [V; 2] {
        self.flat.map(|f| f.map_or([1.0; 3], |f| [0, 1, 2].map(|k| reach(&f, SQUARE[k]))))
    }

    /// How far each ball is from where it belongs.
    #[cfg(test)]
    pub(super) fn off(&self) -> [V; 2] {
        self.off
    }

    /// The way a breast goes from this part of a hand.
    pub(super) fn way(&self, part: usize, side: usize) -> (V, f32) {
        let s = &self.sides[part / PER_SIDE_PIECES][usize::from(part % PER_SIDE_PIECES != 0)][side];
        (s.way, s.on)
    }
}

/// Where two lines come closest to each other.
fn closest(one: [V; 2], two: [V; 2]) -> (V, V) {
    (0..=10).map(|k| { let p = add(one[0], sub(one[1], one[0]), k as f32 / 10.0); let d = from_line(p, two).0; (p, sub(p, d), dot(d, d)) }).min_by(|a, b| a.2.total_cmp(&b.2)).map(|c| (c.0, c.1)).unwrap()
}

impl Moves<'_> {
    fn all(&mut self, skin: &[usize], side: usize, goes: impl Fn(V, f32) -> V) {
        skin.iter().for_each(|&i| self.skin[i] = goes(self.skin[i], self.free[0][i]));
        (0..self.flesh.len()).filter(|&i| self.side[i] == side).for_each(|i| self.flesh[i] = goes(self.flesh[i], self.free[1][i]));
    }
}

impl Part {
    /// The nearest place on its middle line, and how far off that is.
    fn nearest(&self, p: V) -> V {
        add(self.at, self.line, dot(sub(p, self.at), self.line).clamp(0.0, self.long))
    }

    fn off(&self, p: V) -> f32 {
        long(sub(p, self.nearest(p)))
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
