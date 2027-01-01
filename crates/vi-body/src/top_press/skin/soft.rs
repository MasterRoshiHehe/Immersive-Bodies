//! Soft tissue: her breasts give way where a hand presses them, what goes in comes out around it, and they wobble after
//! her swing (`physics.json`, `soft_tissue`; 0: nothing of this runs).
//!
//! The bones still swing and push each breast as a whole. This is what the tissue does on top of that: every place of
//! her near mesh is a small weight on a spring to where the bones hold it, tied to the places around it. Like fat it
//! gives easily at first and gets firm the deeper it goes, and it cannot be squeezed together: what a hand presses in on
//! one breast comes out on the same breast, most of it beside the hand.
//!
//! In each frame the script thread takes where her bones and hands are; a thread of its own works out the tissue; the next
//! frame writes that into her meshes. The graphics card takes them along with the bones, so only the dent is a frame late.
//! Covered skin stays as it is, for the cloth over it would not follow.

use std::sync::atomic::AtomicBool;

use super::super::sits::{Now, Place, Rest};
use super::fat::{Fat, Flesh, Hand, from_line, over};
use super::*;
use crate::hand_contact::{HAND_TAGS, PER_SIDE, PER_SIDE_PIECES, PIECES};
use crate::rva::Vec3;

/// Every part of both hands (`PIECES`) and both upper arms: from where to where, and how thick.
type Arms = (Vec<Option<([V; 2], f32)>>, [Option<([V; 2], f32)>; 2]);
/// Her shoulders, left and right, and half as thick as an upper arm in a sleeve.
const SHOULDERS: [u32; 2] = [crate::bones::joaat32("SKEL_L_UpperArm"), crate::bones::joaat32("SKEL_R_UpperArm")];
const UPPER_ARM: f32 = 0.045;
/// The bones that swing.
pub(super) const SWINGING: [&str; 4] = ["SEC_L_Full_Breast", "SEC_L_Mid_Breast", "SEC_R_Full_Breast", "SEC_R_Mid_Breast"];
const RIBS: u32 = crate::bones::joaat32("SKEL_Spine3");
/// How freely fat moves above and beside the breast, of how freely the breast does.
pub(super) const CHEST: f32 = 0.6;
/// Behind this the skin at her side stays where it is (metres back, in the mesh as made), and before it a place counts as this
/// share of its way to there away from skin that stays: the few there that went along with a breast were a dent with corners.
/// Her side begins this far out, over this way.
const BACK: (f32, f32) = (-0.004, 0.6);
const HER_SIDE: (f32, f32) = (0.110, 0.030);
/// How far a hand can press the tissue in, for breasts as made and at most (metres).
const DEEP: f32 = 0.016;
const DEEPEST: f32 = 0.030;
/// The tissue swings so often in a second where it is thickest and where it is thin, and how soon it is still.
const THICK_HZ: f32 = 4.2;
const THIN_HZ: f32 = 9.0;
const STILL: f32 = 0.75;
/// How much firmer it is at its deepest than at first.
const FIRM: f32 = 3.0;
/// A dent draws the skin around it in over this way.
const TIED: f32 = 0.009;
/// A dent fills up again over this time (seconds), and what comes out beside it flows there over this one.
const FILLS: f32 = 0.09;
const FLOWS_S: f32 = 0.05;
/// Share of the swing that the skin feels on top of the flesh under it (`fat`).
const FEELS: f32 = 0.10;
const FEELS_OUT: f32 = 0.2;
const MOST_FELT: f32 = 40.0;
/// One step of the springs, and the longest time taken at once.
const STEP_S: f32 = 1.0 / 240.0;
const LONGEST_S: f32 = 0.05;
/// After a longer frame than this the game stood still: the tissue goes on from where it was on her.
const FROZEN_S: f32 = 0.1;
/// A hand presses in no faster than this (metres a second), and takes the skin along by this share.
const PRESSES: f32 = 1.2;
const GRIP: f32 = 0.5;
/// A hand further behind the skin than this is on the other side of her.
const BEHIND: f32 = 0.05;
/// So far skin is held back from a hand that is in it.
const CATCHES: f32 = 0.04;
const CAME: f32 = 0.03;
/// Times that skin is looked at again after it went out of a part of a hand.
const TIMES: usize = 3;
/// Skin on an arm that carries it keeps this far from it.
const CLEAR: f32 = 0.002;
/// A bone that goes further than this in a frame was put there.
const JUMP: f32 = 0.10;
/// Less than this is not seen (metres).
const UNSEEN: f32 = 0.00005;
/// How soon skin that a top lets go gets soft (seconds); share of a frame that a hand is taken ahead, and how far at most.
const FREES_S: f32 = 0.15;
const AHEAD: f32 = 0.8;
const MOST_AHEAD: f32 = 0.02;
/// How soon a carried breast makes up for what presses its skin (1/s).
const TAKEN: f32 = 3.0;
/// Rounds of evening out what is shown, and the farthest a place goes in the mesh as made.
const EVENS: usize = 3;
const EVENS_ARM: usize = 14;
const FARTHEST: f32 = 0.30;
/// Her forearms sink this far into her skin (metres): soft skin closes around them, and no gap shows.
const INTO: f32 = 0.005;
/// Under a top there is its cloth between her and her arms.
const CLOTH: f32 = 0.004;
/// Where her arms move a breast the cloth goes along, this far at most (metres): it is no wall to that.
const GOES_ALONG: f32 = 0.10;
/// The room ogc-cloth tells under a tight top: how far a place takes it from a point told about, how much room is left
/// where there is no top, the least there is, and how soon more room is believed (less is at once), in seconds.
const TOLD_REACH: f32 = 0.025;
const NO_TOP: f32 = 0.06;
const LEAST_ROOM: f32 = 0.001;
const OPENS_S: f32 = 0.15;
/// Only a top that holds at least this much is taken at its word: a tight one.
const TIGHT: f32 = 0.9;
/// The skin moves freely from so far beside the cloth on.
const BESIDE: (f32, f32) = (0.004, 0.024);
/// Under cloth her skin moves by this share of what it does bare: under a loose top, under one that holds it.
const UNDER_LOOSE: f32 = 0.85;
const UNDER_TIGHT: f32 = 0.2;
/// The cloth stretches by so much when she comes against it, and gives way: a loose one, a tight one. Beside its edge she
/// comes out over it by so much more for each metre.
const STRETCH: (f32, f32) = (0.015, 0.003);
const OVER: f32 = 1.5;

/// Cloth all over her breasts keeps this share of the swing of the bones it hangs on: a loose one, which then goes about as far
/// as the flesh in it, and a tight one.
const KEEPS_BACK: (f32, f32) = (0.5, 0.75);
/// A top holds them from below when this much of the lower front of a breast is under cloth: an open jacket alone does not.
const HELD_BELOW: (f32, f32) = (0.55, 0.80);
const LOWER: ((f32, f32), (f32, f32)) = ((0.03, 0.13), (0.19, 0.24));
/// Such a top leaves some of them bare.
const HELD_ALL: f32 = 1.3;
/// Cloth over her that ogc-cloth keeps outside her skin as it is now: it is told of every shape of that.
pub(super) fn told_there(cells: &[Cell]) -> bool {
    cells.iter().any(|c| c.holds >= 0.0 && c.height.is_some())
}

/// Flesh that is to go all of a way goes further than bones take her skin: by this share of it, it goes as far as bare.
const FLESH_GOES: f32 = 0.6;

/// How much is kept of it now, and how far each breast (left, right) would be further now without that (`f32` bits).
static HELD_BACK: AtomicU32 = AtomicU32::new(0);
static KEPT: [[AtomicU32; 3]; 2] = [const { [const { AtomicU32::new(0) }; 3] }; 2];
/// The whole swing of each breast, and how far what is bare above a top goes with it (`jiggle::TOPS_RANGE`).
static SWUNG: [[AtomicU32; 3]; 2] = [const { [const { AtomicU32::new(0) }; 3] }; 2];
static CLEAVAGE: AtomicU32 = AtomicU32::new(0x3F80_0000);
/// How much of what is kept back the flesh in a loose top still goes: less with the slider below 1.
static IN_TOP: AtomicU32 = AtomicU32::new(0x3F80_0000);
/// A top holds them in full from this much soft tissue on: less of that is a firmer breast, not a looser top.
const HOLDS_FROM: f32 = 0.5;
/// What a top leaves bare bounces this many times as far as without clothes: what it presses together has only that way to go. It is
/// drawn along further up her chest than bones alone take it, and next to cloth it stays so
/// far from its edge, and goes this much further for each metre from there.
const CLEAVAGE_MORE: f32 = 2.4;
const CLEAVAGE_EVENS: usize = 6;
const CLEAVAGE_ROOM: (f32, f32) = (0.002, 0.50);
/// A top that keeps back less than this of the swing leaves it as it is.
const HOLDS_SOME: f32 = 0.15;

/// Share of a breast's swing that its bones do not make.
pub(crate) fn held_back() -> f32 {
    f32::from_bits(HELD_BACK.load(Ordering::Relaxed))
}

/// The same with the slider for what is in the top, and how many times as far as bare all of it goes. 0: nothing moves, 1: as the top
/// holds it, 2: as bare, in every top alike, and from there on further. Times the share that a top leaves them, one that holds
/// firmly would hardly move at any setting.
pub(crate) fn kept_of(holds: f32, in_top: f32) -> (f32, f32) {
    let kept = if in_top < 1.0 { 1.0 - (1.0 - holds) * in_top.max(0.0) } else { holds * (2.0 - in_top).max(0.0) };
    let on = (holds / HOLDS_SOME).clamp(0.0, 1.0);
    (holds + (kept - holds) * on, 1.0 + (in_top - 2.0).max(0.0) * PAST_BARE * on)
}
/// So much further for each time the slider is past that.
const PAST_BARE: f32 = 0.5;

/// `jiggle` says how much that is now, in the space of her skeleton, the whole swing, and how far bare skin above a top goes.
pub(crate) fn keeps_back(breast: usize, way: V, all: V, cleavage: f32, in_top: f32) {
    IN_TOP.store(in_top.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    KEPT[breast].iter().zip(way).chain(SWUNG[breast].iter().zip(all)).for_each(|(k, w)| k.store(w.to_bits(), Ordering::Relaxed));
    CLEAVAGE.store(cleavage.to_bits(), Ordering::Relaxed);
}

/// Share of the swing that a top of this hold keeps back with so much soft tissue.
fn holds_with(holds: f32, amount: f32) -> f32 {
    holds * (amount / HOLDS_FROM).clamp(0.0, 1.0)
}

/// Cloth is always a moment behind her skin, and what swings under it came through. Nobody sees how deep covered skin lies: it
/// lies this much deeper (as shown) than what the clothes are laid over, so they keep her shape. At an edge of the cloth it is
/// the second, or the edge would be buried in what swells beside it, and the bare skin comes up from there to where it belongs.
/// `TUCKS`: how far in from the edge it is all of it, and how far out nothing.
const TUCK: (f32, f32) = (0.020, 0.008);
const TUCKS: (f32, f32) = (0.036, 0.020);

/// How much deeper a place lies in the mesh under this.
fn tuck(c: &Cell) -> f32 {
    let deep = if c.height.is_some() { TUCK.1 + (TUCK.0 - TUCK.1) * ease(c.edge / TUCKS.0) } else { TUCK.1 * (1.0 - ease(c.edge / TUCKS.1)) };
    deep / c.grows.clamp(0.5, 3.0)
}

/// The ways of a mesh with that.
pub(super) fn tucked(level: &Level, way: &[V], tucks: &[f32]) -> Vec<V> {
    way.iter().enumerate().map(|(i, w)| match tucks.get(i) { Some(t) if *t > 0.0 => add(*w, level.places[i].1, -t), _ => *w }).collect()
}

/// What ogc-cloth says of a tight top, brought to the places of her mesh.
#[derive(Default)]
struct Told {
    words: Vec<u32>,
    /// The outfit and the count of points `near` is for.
    of: (u32, usize),
    /// Of each place, the points told about around it, the nearest first, and how much each counts.
    near: Vec<Vec<(u32, f32)>>,
    /// The room over each place. Empty: nothing is told.
    room: Vec<f32>,
}

impl Told {
    /// `words`: as [`super::super::other::wall`] gives them. `places`: her mesh as made, and whether each place is soft.
    fn take(&mut self, places: &[(V, V)], soft: &[f32], seconds: f32) {
        let Some((id, points)) = self.words.split_first() else { return };
        let n = points.len() / 4;
        let point = |k: usize| -> V { std::array::from_fn(|e| f32::from_bits(points[4 * k + e])) };
        if self.of != (*id, n) || self.near.len() != places.len() {
            let all: Vec<V> = (0..n).map(point).collect();
            self.near = places.iter().zip(soft).map(|(p, s)| {
                if *s <= 0.0 { return Vec::new() }
                let mut near: Vec<(u32, f32)> = all.iter().enumerate().filter_map(|(k, a)| {
                    let d = long(sub(*a, p.0));
                    (d < TOLD_REACH).then_some((k as u32, d))
                }).collect();
                near.sort_by(|a, b| a.1.total_cmp(&b.1));
                near.truncate(4);
                near.into_iter().map(|(k, d)| (k, 1.0 / (d * d + 1e-6))).collect()
            }).collect();
            self.of = (*id, n);
            self.room.clear();
        }
        self.room.resize(places.len(), NO_TOP);
        let by = 1.0 - (-seconds / OPENS_S).exp();
        for (room, near) in self.room.iter_mut().zip(&self.near) {
            // A top lies over it when one lies over the nearest point.
            let at = |k: u32| f32::from_bits(points[4 * k as usize + 3]);
            let to = if near.first().is_some_and(|f| at(f.0) < NO_TOP) {
                let (all, by) = near.iter().filter(|f| at(f.0) < NO_TOP).fold((0.0, 0.0), |a, f| (a.0 + at(f.0) * f.1, a.1 + f.1));
                (all / by).max(LEAST_ROOM)
            } else {
                NO_TOP
            };
            *room = if to < *room { to } else { *room + (to - *room) * by };
        }
    }

    /// Asks again.
    fn ask(&mut self, places: &[(V, V)], soft: &[f32], seconds: f32) {
        if crate::jiggle::config().live_wall && super::super::other::wall(&mut self.words) {
            self.take(places, soft, seconds);
        } else {
            self.room.clear();
        }
    }

    /// How far out a place can go: `guess` from the top as made, and under a tight one no farther than what is told.
    fn over(&self, i: usize, guess: f32, holds: f32) -> f32 {
        match self.room.get(i) {
            Some(room) if *room < NO_TOP && holds >= TIGHT => guess.min(*room),
            _ => guess,
        }
    }
}

/// How far out a place can go before the cloth over it, or at the edge beside it, holds it. `out`: how far out the top has it already.
fn wall(c: &Cell, out: f32) -> f32 {
    #[cfg(test)]
    if std::env::var("NOWALL").is_ok() { return f32::MAX }
    if c.holds < 0.0 {
        return f32::MAX;
    }
    let stretch = STRETCH.0 + (STRETCH.1 - STRETCH.0) * c.holds;
    match c.height {
        Some(made) => stretch + if c.cover < 1.0 { c.cover / c.grows.max(0.2) - out } else { made }.max(0.0),
        None => stretch + c.rim.max(0.0) + c.edge * OVER,
    }
}

/// Of a way out by `out` what is left before a wall at `wall`: slowed from half of the way there on, and never past it.
fn held(out: f32, wall: f32) -> f32 {
    let from = wall * 0.5;
    if out <= from { out } else { from + from * (1.0 - (-(out - from) / from.max(1e-6)).exp()) }
}
const LOG_MS: u64 = 10_000;

/// Share of a press on a breast that the flesh takes (`f32` bits). Its bones feel the rest, see `hand_contact`.
static GIVES: AtomicU32 = AtomicU32::new(0);
// A test sets it for itself, not for those that run beside it.
#[cfg(test)]
thread_local!(static TESTED: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) });

#[cfg(test)]
pub(crate) fn set_gives(by: f32) {
    TESTED.set(Some(by));
}

pub(crate) fn gives() -> f32 {
    #[cfg(test)]
    if let Some(by) = TESTED.get() {
        return by;
    }
    f32::from_bits(GIVES.load(Ordering::Relaxed))
}

pub(super) fn add(a: V, b: V, by: f32) -> V {
    [a[0] + b[0] * by, a[1] + b[1] * by, a[2] + b[2] * by]
}

pub(super) fn long(v: V) -> f32 {
    dot(v, v).sqrt()
}

/// What never changes about her meshes: the near one, whose tissue is worked out, and those that follow it.
pub(super) struct Body {
    pub(super) level: Arc<Level>,
    /// The other meshes, and the places of the near one around each of theirs.
    others: Vec<(Arc<Level>, Vec<[(u32, f32); 4]>)>,
    pub(super) flesh: Flesh,
    bones: Vec<u32>,
    holds: Vec<[(u16, f32); 8]>,
    /// 0 on the ribs, 1 where the breast is thickest, and `soft` with the fat around it: up her chest and beside it.
    pub(super) breast: Vec<f32>,
    pub(super) soft: Vec<f32>,
    pub(super) left: Vec<bool>,
    /// How far each place is from skin that stays.
    stays: Vec<f32>,
    /// How much of each place the bones of each breast (left, right) take along.
    swings: Vec<[f32; 2]>,
}

impl Body {
    /// How far a place goes at most next to skin that stays (`Level::rooted`).
    pub(super) fn rooted(&self, i: usize, way: V) -> V {
        self.level.rooted(self.stays[i], way)
    }

    fn new(levels: &[Arc<Level>]) -> Option<Body> {
        let level = levels.iter().max_by_key(|l| l.places.len())?.clone();
        let mut bones = vec![RIBS];
        let mut number = |h: &super::super::sits::Hold| h.map(|(name, share)| {
            if share <= 0.0 {
                return (0, 0.0);
            }
            let at = bones.iter().position(|b| *b == name).unwrap_or_else(|| { bones.push(name); bones.len() - 1 });
            (at as u16, share)
        });
        let holds = level.holds.as_ref()?.iter().map(&mut number).collect();
        let around: Vec<(V, Vec<(u16, f32)>)> = levels.iter().find_map(|l| l.hang.as_ref()).into_iter().flatten().map(|(p, h)| (*p, number(h).into_iter().filter(|h| h.1 > 0.0).collect())).collect();
        let mut breast: Vec<f32> = level.held.iter().zip(&level.stays).map(|(h, stays)| ease(h.gives.max(h.swells)) * ease(stays / 0.02)).collect();
        level.even(&mut breast, 3, |_, v| v);
        let mut soft: Vec<f32> = breast.iter().zip(&level.places).map(|(s, p)| s.max(CHEST * super::super::shape::chest(p.0))).collect();
        for _ in 0..3 {
            let was = soft.clone();
            for (s, near) in soft.iter_mut().zip(&level.near).filter(|(_, n)| !n.is_empty()) {
                *s = 0.5 * *s + 0.5 * near.iter().map(|&k| was[k as usize]).sum::<f32>() / near.len() as f32;
            }
        }
        let others = levels.iter().filter(|l| l.points != level.points).map(|l| {
            let near = |p: &(V, V)| {
                let mut four = [(0u32, f32::MAX); 4];
                for (i, q) in level.places.iter().enumerate() {
                    let d = sub(q.0, p.0);
                    let d = dot(d, d);
                    if d < four[3].1 {
                        four[3] = (i as u32, d);
                        four.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
                    }
                }
                let shares = four.map(|f| 1.0 / (f.1 + 1e-8));
                let all: f32 = shares.iter().sum();
                std::array::from_fn(|k| (four[k].0, shares[k] / all))
            };
            (l.clone(), l.places.iter().map(near).collect())
        }).collect();
        let left: Vec<bool> = level.places.iter().map(|p| p.0[0] < 0.0).collect();
        let holds: Vec<[(u16, f32); 8]> = holds;
        let swings: Vec<bool> = bones.iter().map(|b| SWINGING.map(crate::bones::joaat32).contains(b)).collect();
        let mut flesh = Flesh::new(&level.places, [&soft, &breast], &left, &holds, &swings);
        flesh.around = around;
        let stays = level.places.iter().zip(&level.stays).map(|((p, _), stays)| {
            let side = ease((p[0].abs() - HER_SIDE.0) / HER_SIDE.1);
            stays + (stays.min((BACK.0 - p[1]).max(0.0) * BACK.1) - stays) * side
        }).collect();
        let of = |k: u16| SWINGING.iter().position(|s| crate::bones::joaat32(s) == bones[k as usize]).map(|at| at / 2);
        let swings = holds.iter().map(|h| h.iter().filter(|h| h.1 > 0.0).fold([0.0; 2], |mut a, (k, share)| { if let Some(side) = of(*k) { a[side] += share } a })).collect();
        Some(Body { level, others, flesh, bones, holds, breast, soft, left, stays, swings })
    }

    /// Her ribs under the breasts as a plane through the skin around them: how far forward, by across and up.
    pub(super) fn ribs(&self, skin: &[V], [up, front]: [V; 2]) -> V {
        let across = cross(up, front);
        super::fat::plane(&skin.iter().zip(&self.breast).filter(|(_, b)| (0.02..0.2).contains(*b)).map(|(p, _)| [dot(*p, across), dot(*p, front), dot(*p, up)]).collect::<Vec<V>>())
    }

    /// How much of her lies before that plane under the skin of each breast (cubic metres).
    pub(super) fn over(&self, ribs: V, skin: &[V], [up, front]: [V; 2]) -> [f32; 2] {
        let across = cross(up, front);
        let mut all = [0.0f32; 2];
        for f in self.level.faces.iter().filter(|f| f.iter().all(|i| (*i as usize) < skin.len()) && self.soft[f[0] as usize] > 0.0) {
            let [a, b, c] = f.map(|i| { let p = skin[i as usize]; [dot(p, across), dot(p, front), dot(p, up)] });
            let high = [a, b, c].iter().map(|p| p[1] - ribs[0] - ribs[1] * p[0] - ribs[2] * p[2]).sum::<f32>() / 3.0;
            all[usize::from(self.left[f[0] as usize])] += 0.5 * ((b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2])) * high;
        }
        // Whichever way round the faces go.
        let sign = (all[0] + all[1]).signum();
        all.map(|v| v * sign)
    }

    /// The middle of where her breasts hang on her ribs. Their size is seen from there: the skin around them moves a little
    /// too.
    pub(super) fn middle(&self, skin: &[V]) -> V {
        let (sum, many) = skin.iter().zip(&self.breast).filter(|(_, b)| (0.02..0.2).contains(*b)).fold(([0.0; 3], 0.0f32), |a, (p, _)| (add(a.0, *p, 1.0), a.1 + 1.0));
        sum.map(|v| v / many.max(1.0))
    }
}

/// What the script thread saw.
struct Look {
    seconds: f32,
    /// How each of `Body::bones` takes what hangs on it, seen from the ribs.
    bones: Vec<Place>,
    hands: Vec<Option<([V; 2], f32)>>,
    /// Her upper arms, from shoulder to elbow.
    uppers: [Option<([V; 2], f32)>; 2],
    amount: f32,
    /// How far each breast (left, right) would be further without the top that holds it.
    kept: [V; 2],
    /// Their whole swing, and how far what is bare above a top goes with it.
    swung: ([V; 2], f32),
    in_top: f32,
    /// What each mesh shows without this, the near one first, and what lies over the near one.
    still: Vec<Vec<V>>,
    cells: Arc<Vec<Cell>>,
    afresh: bool,
    /// Her skin without this has changed: it is shown again even if nothing moves.
    changed: bool,
    /// Covered skin may lie deeper than where it is said to be.
    tucks: bool,
    /// What is stuck on her, with how the bones it needs take what hangs on them.
    stuck: Vec<(Arc<Along>, Vec<Place>)>,
}

struct Made {
    points: usize,
    way: Vec<V>,
    /// How much deeper each place lies in `words`, under cloth.
    tucks: Vec<f32>,
    bent: Vec<Bent>,
    words: Words,
}

#[derive(Default)]
struct Result {
    /// As in [`Tissue`].
    holds: f32,
    /// Empty: nothing new to show.
    made: Vec<Made>,
    /// It came to rest: this is her skin without anything of this.
    rests: bool,
    deep: f32,
    out: f32,
    ms: f32,
    /// How far an arm carries them, 0 to 1.
    carried: f32,
    /// Share of the breasts that no cloth covers.
    bare: f32,
    stuck: Vec<(Arc<Along>, Words)>,
}

#[derive(Default)]
struct Tissue {
    /// Her skin as the bones hold it, how far the flesh under it goes, and both together.
    held: Vec<V>,
    fat: Fat,
    way: Vec<V>,
    x: Vec<V>,
    speed: Vec<V>,
    u: Vec<V>,
    v: Vec<V>,
    /// How far a place is held back from a hand that would still come through.
    caught: Vec<f32>,
    /// How far a place comes up out of an arm that carries it.
    lies: Vec<V>,
    /// How far each place comes out for what is pressed in elsewhere.
    out: Vec<f32>,
    face: Vec<V>,
    hands: Vec<Option<([V; 2], f32)>>,
    /// Where a hand is close, 1 under it.
    beside: Vec<f32>,
    free: Vec<f32>,
    /// What `free` becomes, over a moment.
    frees: Vec<f32>,
    /// How much of what a place does is shown, and what that becomes: nothing under cloth that does not follow it.
    shows: Vec<f32>,
    shown: Vec<f32>,
    /// How far out a place can go in the mesh as made before cloth holds it.
    wall: Vec<f32>,
    /// The same under a tight top as ogc-cloth draws it.
    told: Told,
    /// How much deeper each place lies, under cloth, what that becomes, and whether it is on its way there.
    tuck: Vec<f32>,
    tucks: Vec<f32>,
    tucking: bool,
    /// How much of the swing of her breast bones what she wears keeps back.
    holds: f32,
    /// Whether a top lies between them and her arms.
    topped: f32,
    /// The hands as the pose had them, `hands` has them where they will be when this is seen.
    seen: Vec<Option<([V; 2], f32)>>,
    of: Option<Arc<Vec<Cell>>>,
    moves: bool,
}

impl Tissue {
    /// One frame. `true`: something is to be seen.
    fn step(&mut self, body: &Body, look: &Look) -> (f32, f32) {
        let l = &body.level;
        let n = l.places.len();
        let still = &look.still[0];
        let mut x = vec![[0.0f32; 3]; n];
        for (i, x) in x.iter_mut().enumerate() {
            let p = add(l.places[i].0, still[i], 1.0);
            for (bone, share) in body.holds[i].iter().filter(|h| h.1 > 0.0) {
                *x = add(*x, look.bones[*bone as usize].point(p), *share);
            }
        }
        let jumped = self.x.len() != n || look.afresh || x.iter().zip(&self.held).step_by(37).any(|(a, b)| long(sub(*a, *b)) > JUMP);
        if jumped {
            *self = Tissue { of: self.of.take(), topped: self.topped, holds: self.holds, free: std::mem::take(&mut self.free), frees: std::mem::take(&mut self.frees), shows: std::mem::take(&mut self.shows), shown: std::mem::take(&mut self.shown), tuck: std::mem::take(&mut self.tuck), tucks: std::mem::take(&mut self.tucks), x: x.clone(), held: x.clone(), way: vec![[0.0; 3]; n], speed: vec![[0.0; 3]; n], u: vec![[0.0; 3]; n], v: vec![[0.0; 3]; n], out: vec![0.0; n], caught: vec![0.0; n], lies: vec![[0.0; 3]; n], beside: vec![0.0; n], ..Tissue::default() };
        }
        if self.of.as_ref().is_none_or(|c| !Arc::ptr_eq(c, &look.cells)) {
            (self.frees, self.shown) = if look.cells.len() == n {
                look.cells.iter().map(|c| {
                    let bare = if c.height.is_some() { 0.0 } else { ease((c.edge - BESIDE.0) / (BESIDE.1 - BESIDE.0)) };
                    if c.holds < 0.0 { return (bare, bare) }
                    let under = UNDER_LOOSE + (UNDER_TIGHT - UNDER_LOOSE) * c.holds;
                    (under + (1.0 - under) * bare, 1.0)
                }).unzip()
            } else {
                (vec![1.0; n], vec![1.0; n])
            };
            self.holds = if look.cells.len() == n {
                let (all, held) = look.cells.iter().zip(&body.soft).fold((0.0, 0.0), |a, (c, s)| (a.0 + s, a.1 + if c.height.is_some() && c.holds >= 0.0 { s * (KEEPS_BACK.0 + (KEEPS_BACK.1 - KEEPS_BACK.0) * c.holds) } else { 0.0 }));
                (held / f32::max(all, 1e-6) * HELD_ALL).min(KEEPS_BACK.1)
            } else {
                0.0
            };
            self.tucks = if look.cells.len() == n && look.tucks { look.cells.iter().zip(&body.soft).map(|(c, s)| if *s > 0.0 { tuck(c) } else { 0.0 }).collect() } else { vec![0.0; n] };
            self.topped = if look.cells.len() == n { let [a, b] = Self::under(body, &look.cells); a.max(b) } else { 0.0 };
            self.of = Some(look.cells.clone());
        }
        self.tuck.resize(n, 0.0);
        self.tucking = false;
        let by = 1.0 - (-look.seconds / FREES_S).exp();
        for (t, to) in self.tuck.iter_mut().zip(&self.tucks).filter(|(t, to)| t != to) {
            // Bare again: at once, a dent would be seen.
            *t = if *to == 0.0 || (to - *t).abs() < 0.0001 { *to } else { *t + (to - *t) * by };
            self.tucking = true;
        }
        // The edge of a top is read again and again, a little elsewhere each time.
        if self.free.len() != n {
            self.free.clone_from(&self.frees);
            self.shows.clone_from(&self.shown);
        }
        self.wall = if look.cells.len() == n { look.cells.iter().zip(still).zip(&l.places).map(|((c, w), p)| wall(c, dot(*w, p.1))).collect() } else { vec![f32::MAX; n] };
        self.told.ask(&l.places, &body.soft, look.seconds);
        let by = 1.0 - (-look.seconds / FREES_S).exp();
        self.free.iter_mut().zip(&self.frees).chain(self.shows.iter_mut().zip(&self.shown)).for_each(|(f, to)| *f = if (to - *f).abs() < 0.01 { *to } else { *f + (to - *f) * by });
        // What is worked out now is seen a frame later: the hands are taken where they will be by then.
        let ahead: Vec<Option<([V; 2], f32)>> = look.hands.iter().enumerate().map(|(k, h)| h.map(|(now, r)| {
            let was = self.seen.get(k).copied().flatten().map_or(now, |w| w.0);
            (std::array::from_fn(|e| {
                let goes = sub(now[e], was[e]);
                if long(goes) > JUMP { now[e] } else { add(now[e], goes, AHEAD * (MOST_AHEAD / long(goes).max(1e-6)).min(1.0)) }
            }), if PIECES[k % PER_SIDE_PIECES].forearm { r - INTO + (INTO + CLOTH) * self.topped } else { r + CLOTH * self.topped })
        })).collect();
        self.seen.clone_from(&look.hands);
        // The way her skin faces and how much of it goes with each place, as she is now.
        let mut face = vec![[0.0f32; 3]; n];
        for f in l.faces.iter().filter(|f| f.iter().all(|i| (*i as usize) < n)) {
            let c = face_normal(f.map(|i| x[i as usize]));
            f.iter().for_each(|&i| face[i as usize] = add(face[i as usize], c, 1.0));
        }
        let area: Vec<f32> = face.iter().map(|f| long(*f) / 6.0).collect();
        face.iter_mut().for_each(|f| *f = unit(*f));

        let frozen = !jumped && look.seconds > FROZEN_S;
        let seconds = if frozen { 1.0 / 30.0 } else { look.seconds.clamp(0.001, LONGEST_S) };
        if frozen {
            self.x.iter_mut().zip(&x).zip(&self.held).for_each(|((a, now), was)| *a = add(*a, sub(*now, *was), 1.0));
            self.held.clone_from(&x);
            self.fat.goes_on(body, &look.bones);
        }
        // The flesh first, her skin on it after that.
        let parts: Vec<Hand> = ahead.iter().enumerate().filter_map(|(part, now)| {
            let (now, r) = (*now)?;
            let before = self.hands.get(part).copied().flatten().map(|w| w.0);
            let was = before.filter(|w| long(sub(w[0], now[0])) < JUMP && long(sub(w[1], now[1])) < JUMP);
            Some(Hand { was: was.unwrap_or(now), now, r, part, leaps: before.is_some() && was.is_none() })
        }).collect();
        if self.fat.carried() > 0.0 && self.way.len() == n {
            // Slowly: while the arms are still on their way they press it for a moment only.
            let taken = self.taken(body);
            (0..2).for_each(|s| self.fat.taken[s] += (taken[s] - self.fat.taken[s]) * (1.0 - (-TAKEN * seconds).exp()));
        }
        let way = self.fat.step(body, &look.bones, (&parts, &look.uppers), [&x, &self.held], &face, (&self.free, &self.shows, &self.swings_on(look)), look.kept, look.amount, seconds, jumped);
        self.held.clone_from(&x);
        self.way = if way.is_empty() { vec![[0.0; 3]; n] } else { way.into_iter().enumerate().map(|(i, w)| body.rooted(i, w)).collect() };
        let bounces = self.bounces(body, look);
        self.way.iter_mut().zip(&bounces).enumerate().for_each(|(i, (w, b))| *w = body.rooted(i, add(*w, *b, 1.0)));
        x.iter_mut().zip(&self.way).for_each(|(x, w)| *x = add(*x, *w, 1.0));
        if self.fat.moves || !bounces.is_empty() {
            // The flesh turned the skin with it.
            face.iter_mut().for_each(|f| *f = [0.0; 3]);
            for f in l.faces.iter().filter(|f| f.iter().all(|i| (*i as usize) < n)) {
                let c = face_normal(f.map(|i| x[i as usize]));
                f.iter().for_each(|&i| face[i as usize] = add(face[i as usize], c, 1.0));
            }
            face.iter_mut().for_each(|f| *f = unit(*f));
        }
        let steps = (seconds / STEP_S).ceil().max(1.0) as usize;
        let h = seconds / steps as f32;
        let large = |i: usize| (area[i] / l.areas[i].max(1e-9)).sqrt().clamp(0.5, 3.0);
        let deep: Vec<f32> = (0..n).map(|i| (DEEP * large(i)).min(DEEPEST) * body.soft[i] * look.amount).collect();
        struct Spring { k: f32, c: f32, tied: f32, felt: V }
        let speed: Vec<V> = x.iter().zip(&self.x).map(|(a, b)| sub(*a, *b).map(|v| v / seconds)).collect();
        let springs: Vec<Spring> = (0..n).map(|i| {
            let hz = THIN_HZ + (THICK_HZ - THIN_HZ) * body.soft[i];
            let k = (hz * std::f32::consts::TAU).powi(2);
            let apart = l.near[i].iter().map(|&j| long(sub(x[i], x[j as usize]))).sum::<f32>() / l.near[i].len().max(1) as f32;
            let felt = sub(speed[i], self.speed[i]).map(|v| v / seconds);
            // Along her skin more than in and out of it, which would make her smaller and larger.
            let felt = add(felt, face[i], -dot(felt, face[i]) * (1.0 - FEELS_OUT));
            let most = (MOST_FELT / long(felt).max(1e-6)).min(1.0) * FEELS * look.amount;
            Spring { k, c: 2.0 * STILL * k.sqrt(), tied: 4.0 * k * (TIED / apart.max(0.002)).powi(2), felt: if jumped || frozen { [0.0; 3] } else { felt.map(|v| v * most) } }
        }).collect();
        let moving: Vec<usize> = (0..n).filter(|&i| deep[i] > 1e-4 && self.free[i] > 0.0).collect();

        // The places each part of a hand can come to in this frame.
        let mut hands: Vec<([V; 2], [V; 2], f32, [f32; 2], Vec<usize>)> = Vec::new();
        for (k, now) in ahead.iter().enumerate() {
            let Some((now, r)) = now else { continue };
            let was = self.hands.get(k).copied().flatten().map(|w| w.0).filter(|w| long(sub(w[0], now[0])) < JUMP && long(sub(w[1], now[1])) < JUMP).unwrap_or(*now);
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in now.iter().chain(&was) {
                (0..3).for_each(|c| (lo[c], hi[c]) = (lo[c].min(p[c] - r - CATCHES), hi[c].max(p[c] + r + CATCHES)));
            }
            let near: Vec<usize> = moving.iter().copied().filter(|&i| (0..3).all(|c| (lo[c]..hi[c]).contains(&x[i][c])) && !self.fat.behind(k, usize::from(body.left[i]), face[i]) && !self.fat.clears(k, usize::from(body.left[i]), i, *now, *r)).collect();
            if !near.is_empty() {
                hands.push((was, *now, *r, self.fat.leaves(k), near));
            }
        }

        let quiet = hands.is_empty() && !self.moves && !self.fat.moves && moving.iter().all(|&i| long(springs[i].felt) < 0.05);
        if quiet || moving.is_empty() {
            (self.x, self.speed, self.hands) = (x, if frozen { std::mem::take(&mut self.speed) } else { speed }, ahead);
            self.u.iter_mut().chain(&mut self.v).for_each(|v| *v = [0.0; 3]);
            self.out.iter_mut().chain(&mut self.caught).for_each(|o| *o = 0.0);
            self.lies.iter_mut().for_each(|v| *v = [0.0; 3]);
            self.moves = false;
            return (0.0, 0.0);
        }
        let mut hit = vec![false; n];
        let mut pressed = vec![0.0f32; n];
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            let (before, went) = (self.u.clone(), self.v.clone());
            for &i in &moving {
                let near = &l.near[i];
                let of = |all: &[V]| near.iter().fold([0.0; 3], |a, &j| add(a, all[j as usize], 1.0)).map(|v| v / near.len().max(1) as f32);
                let (mean, along) = (of(&before), of(&went));
                let (p, u) = (&springs[i], before[i]);
                let k = p.k * (1.0 + FIRM * dot(u, u) / (deep[i] * deep[i]).max(1e-8));
                let slow = p.tied * FILLS;
                let by = 1.0 / (1.0 + h * (p.c + slow) + h * h * (k + p.tied));
                self.v[i] = std::array::from_fn(|c| (self.v[i][c] + h * (p.tied * (mean[c] - u[c]) + slow * along[c] - k * u[c] - p.felt[c])) * by);
                self.u[i] = add(u, self.v[i], h);
            }
            hit.iter_mut().for_each(|h| *h = false);
            for (was, now, r, leaves, near) in &hands {
                let end = |k: usize, t: f32| add(was[k].map(|v| v * (1.0 - t)), now[k], t);
                let (a, b) = (end(0, t), end(1, t));
                let line = sub(b, a);
                let square = dot(line, line).max(1e-12);
                for &i in near {
                    let at = add(add(self.x[i].map(|v| v * (1.0 - t)), x[i], t), add(self.u[i], face[i], self.out[i]), 1.0);
                    let along = (dot(sub(at, a), line) / square).clamp(0.0, 1.0);
                    let to = sub(add(a, line, along), at);
                    let up = dot(to, face[i]);
                    let aside = dot(to, to) - up * up;
                    if aside >= r * r || up < -BEHIND {
                        continue;
                    }
                    let need = ((r * r - aside).sqrt() - up) * leaves[usize::from(body.left[i])];
                    if need <= 0.0 {
                        continue;
                    }
                    let goes = need.min(deep[i] + dot(self.u[i], face[i])).min(PRESSES * h).max(0.0);
                    self.u[i] = add(self.u[i], face[i], -goes);
                    let out = dot(self.v[i], face[i]);
                    if out > 0.0 {
                        self.v[i] = add(self.v[i], face[i], -out);
                    }
                    // Skin sticks to a hand that slides over it.
                    let hand: V = std::array::from_fn(|c| ((now[0][c] - was[0][c]) * (1.0 - along) + (now[1][c] - was[1][c]) * along) / steps as f32);
                    let skin = sub(x[i], self.x[i]).map(|v| v / steps as f32);
                    let slides = sub(hand, skin);
                    let slides = add(slides, face[i], -dot(slides, face[i]));
                    let moved = add(self.u[i], slides, GRIP);
                    let beside = add(moved, face[i], -dot(moved, face[i]));
                    if long(beside) < deep[i] {
                        self.u[i] = moved;
                    }
                    hit[i] = true;
                    pressed[i] = pressed[i].max((-dot(self.u[i], face[i]) / deep[i]).clamp(0.0, 1.0));
                }
            }
        }
        for (b, p) in self.beside.iter_mut().zip(&pressed) {
            *b = (*b * 0.8).max(*p);
        }
        for _ in 0..8 {
            let was = self.beside.clone();
            for &i in &moving {
                let near = &l.near[i];
                self.beside[i] = pressed[i].max(near.iter().map(|&j| was[j as usize]).sum::<f32>() / near.len().max(1) as f32 * 0.98);
            }
        }
        // What went in comes out on the same breast, most of it right beside the dent.
        // An arm that carries the breast moves it as a whole: no dent.
        let dents = self.fat.dents();
        let went: Vec<f32> = (0..n).map(|i| dot(self.u[i], face[i]) + dot(self.way[i], face[i]) * dents).collect();
        let most = moving.iter().map(|&i| -went[i]).fold(1e-4f32, f32::max);
        let flows = 1.0 - (-seconds / FLOWS_S).exp();
        for left in [false, true] {
            let mine = || moving.iter().copied().filter(|&i| body.left[i] == left);
            let gone: f32 = -mine().map(|i| area[i] * went[i]).sum::<f32>();
            let share: Vec<f32> = mine().map(|i| body.soft[i] * (0.0005 + self.beside[i].powf(1.5)) * (1.0 - ease(-went[i] / (0.3 * most).max(1e-3)))).collect();
            let all: f32 = mine().zip(&share).map(|(i, s)| area[i] * s).sum();
            for (i, s) in mine().zip(&share) {
                let goal = (gone * s / all.max(1e-6)).clamp(-0.5 * deep[i], 0.5 * deep[i]);
                self.out[i] += (goal - self.out[i]) * flows;
            }
        }
        // What is still in a hand is held back from it, with the skin around it, and comes out again over a moment.
        let mut back = vec![0.0f32; n];
        // Skin that faces along the hand gets out of one part of it into the next: a few times over.
        for _ in 0..TIMES {
            for (_, now, r, leaves, near) in hands.iter().filter(|h| h.3 != [0.0; 2]) {
                let line = sub(now[1], now[0]);
                for &i in near {
                    let at = add(add(x[i], self.u[i], 1.0), face[i], self.out[i] - back[i]);
                    let along = (dot(sub(at, now[0]), line) / dot(line, line).max(1e-12)).clamp(0.0, 1.0);
                    let to = sub(add(now[0], line, along), at);
                    let up = dot(to, face[i]);
                    let aside = dot(to, to) - up * up;
                    // Only from a hand that came in from the front of this skin, not one deep behind it.
                    if aside < r * r && up - back[i] + self.caught[i] > -CAME {
                        back[i] += (((r * r - aside).sqrt() - up) * leaves[usize::from(body.left[i])]).clamp(0.0, (CATCHES * body.soft[i] - back[i]).max(0.0));
                    }
                }
            }
        }
        for _ in 0..6 {
            let was = back.clone();
            for &i in &moving {
                let near = &l.near[i];
                back[i] = was[i].max(near.iter().map(|&j| was[j as usize]).sum::<f32>() / near.len().max(1) as f32 * 0.97);
            }
        }
        // What an arm carries lies on it: skin that is still in the arm comes up and out of it, with the skin around it.
        let up = body.flesh.axes(&look.bones[0])[0];
        let mut lies = vec![[0.0f32; 3]; n];
        for (_, now, r, leaves, near) in hands.iter().filter(|h| h.3 != [1.0; 2]) {
            for &i in near {
                let from = from_line(add(add(x[i], self.u[i], 1.0), face[i], self.out[i]), *now).0;
                let far = long(from);
                let goes = (r + CLEAR - far) * (1.0 - leaves[usize::from(body.left[i])]);
                if far > 1e-6 && goes > long(lies[i]) {
                    lies[i] = over(from, up).map(|v| v * goes / far);
                }
            }
        }
        if lies.iter().any(|l| *l != [0.0; 3]) {
            for _ in 0..4 {
                let was = lies.clone();
                for &i in &moving {
                    let near = &l.near[i];
                    let mean = near.iter().fold([0.0; 3], |a, &j| add(a, was[j as usize], 0.97 / near.len().max(1) as f32));
                    if long(mean) > long(was[i]) {
                        lies[i] = mean;
                    }
                }
            }
        }
        for (now, to) in self.lies.iter_mut().zip(&lies) {
            *now = add(*now, sub(*to, *now), flows);
        }
        let keeps = (-seconds / FILLS).exp();
        self.caught.iter_mut().zip(&back).for_each(|(c, b)| *c = b.max(*c * keeps));
        (self.x, self.speed, self.hands) = (x, speed, ahead);
        let (mut deepest, mut out, mut fastest) = (0.0f32, 0.0f32, 0.0f32);
        for &i in &moving {
            if !self.u[i].iter().chain(&self.v[i]).all(|v| v.is_finite()) {
                self.x.clear();
                return (0.0, 0.0);
            }
            let up = dot(self.u[i], face[i]) + self.out[i] - self.caught[i];
            (deepest, out, fastest) = (deepest.max(-up), out.max(up), fastest.max(long(self.v[i])));
        }
        self.face = face;
        self.moves = deepest.max(out) > UNSEEN || fastest > 0.002 || self.fat.moves || !bounces.is_empty() || !hands.is_empty();
        (deepest, out)
    }

    /// Six times how much larger each breast is by its flesh alone than with what presses its skin.
    fn taken(&self, body: &Body) -> [f32; 2] {
        let mut taken = [0.0; 2];
        let own = self.own(body);
        let flesh = |i: usize| add(self.held[i], self.way[i], 1.0);
        let shown = |i: usize| add(flesh(i), own[i], 1.0);
        let from = body.middle(&self.held);
        let six = |[a, b, c]: [V; 3]| dot(cross(sub(a, from), sub(b, from)), sub(c, from));
        for f in body.level.faces.iter().map(|f| f.map(|i| i as usize)).filter(|f| f.iter().all(|i| *i < self.way.len())) {
            taken[usize::from(body.left[f[0]])] += six(f.map(flesh)) - six(f.map(shown));
        }
        taken
    }

    /// How far each place goes on top of the flesh. The edge of a dent runs across the faces of the mesh: evened out, or each
    /// of them would show, and more so beside an arm, or skin on both sides of it would be torn apart.
    fn own(&self, body: &Body) -> Vec<V> {
        let n = self.u.len();
        let mut own: Vec<V> = (0..n).map(|i| add(add(self.u[i], self.lies[i], 1.0), self.face.get(i).copied().unwrap_or_default(), self.out[i] - self.caught[i])).collect();
        let who: Vec<(usize, &[u32], f32)> = body.level.near.iter().enumerate().take(n).filter(|(i, near)| body.soft[*i] > 0.0 && !near.is_empty()).map(|(i, near)| (i, &near[..], 0.5 / near.len() as f32)).collect();
        let mut next = own.clone();
        for _ in 0..if self.fat.whole() > 0.0 { EVENS_ARM } else { EVENS } {
            for (i, near, share) in &who {
                next[*i] = near.iter().fold(own[*i].map(|v| v * 0.5), |a, &j| add(a, own[j as usize], *share));
            }
            std::mem::swap(&mut own, &mut next);
        }
        own
    }

    /// How much of the lower front of each breast is under cloth that follows it, by `Body::left`.
    fn under(body: &Body, cells: &[Cell]) -> [f32; 2] {
        let mut all = [(0.0f32, 0.0f32); 2];
        for ((c, (p, n)), left) in cells.iter().zip(&body.level.places).zip(&body.left) {
            let ((from, to), (low, high)) = LOWER;
            if (from..to).contains(&p[0].abs()) && (low..high).contains(&p[2]) && n[1] < 0.0 {
                let a = &mut all[usize::from(*left)];
                *a = (a.0 + if c.height.is_some() && c.holds > 0.0 { 1.0 } else { 0.0 }, a.1 + 1.0);
            }
        }
        all.map(|(held, all)| ease((held / all.max(1.0) - HELD_BELOW.0) / (HELD_BELOW.1 - HELD_BELOW.0)))
    }

    /// How far the flesh goes with what is kept back: all the way (1) where the cloth hangs loose. What is bare: see `bounces`.
    fn swings_on(&self, look: &Look) -> Vec<f32> {
        let n = self.free.len();
        if look.cells.len() != n || look.kept == [[0.0; 3]; 2] { return vec![0.0; n] }
        look.cells.iter().map(|c| {
            let bare = if c.height.is_some() { 0.0 } else { ease((c.edge - BESIDE.0) / (BESIDE.1 - BESIDE.0)) };
            (1.0 - bare) * (1.0 - c.holds.clamp(0.0, 1.0)) * FLESH_GOES * look.in_top
        }).collect()
    }

    /// How far what is bare above a top goes on its own: the swing that the top keeps from it, and more. Empty: nothing swings, or
    /// no top holds them.
    fn bounces(&self, body: &Body, look: &Look) -> Vec<V> {
        let (all, cleavage) = look.swung;
        let kept = [0, 1].map(|s| long(look.kept[s]) / long(all[s]).max(1e-6));
        let on = (holds_with(self.holds, look.amount) / HOLDS_SOME).min(1.0);
        if look.cells.len() != self.free.len() || on < 0.01 || long(all[0]).max(long(all[1])) < UNSEEN { return Vec::new() }
        let below = Self::under(body, &look.cells);
        // The nearer to the cloth, the less it can go from it.
        let room = |c: &super::super::shape::Cell, way: V| {
            let far = long(way);
            way.map(|v| v * held(far, (CLEAVAGE_ROOM.1 * cleavage.clamp(1.0, 1.5) * (c.edge - CLEAVAGE_ROOM.0)).max(0.0)) / far.max(1e-9))
        };
        let mut goes: Vec<V> = look.cells.iter().zip(&body.swings).map(|(c, share)| {
            if c.height.is_some() || c.edge <= CLEAVAGE_ROOM.0 { return [0.0; 3] }
            // Its bones give the rest.
            let way = (0..2).fold([0.0; 3], |a, s| {
                let goes = share[s] + ((1.0 - (1.0 - share[s].min(1.0)).powi(2)) * CLEAVAGE_MORE - share[s]) * below[s];
                add(a, all[s], (goes * cleavage - share[s] * (1.0 - kept[s])) * on)
            });
            room(c, way)
        }).collect();
        for axis in 0..3 {
            let mut one: Vec<f32> = goes.iter().map(|g| g[axis]).collect();
            body.level.even(&mut one, CLEAVAGE_EVENS, |i, v| if look.cells[i].height.is_some() { 0.0 } else { v });
            goes.iter_mut().zip(one).for_each(|(g, v)| g[axis] = v);
        }
        goes.iter().zip(look.cells.iter()).map(|(g, c)| if c.height.is_some() { *g } else { room(c, *g) }).collect()
    }

    /// The way of each place in the mesh as made.
    fn ways(&self, body: &Body, bones: &[Place]) -> Vec<V> {
        let n = self.u.len();
        let own = self.own(body);
        let moved = self.fat.pressed();
        (0..n).map(|i| {
            if body.soft[i] <= 0.0 || self.shows[i] <= 0.0 {
                return [0.0; 3];
            }
            let mut place = Place([[0.0; 3]; 4]);
            body.holds[i].iter().filter(|h| h.1 > 0.0).for_each(|(b, share)| place.add(&bones[*b as usize], *share));
            let way = place.inverse().map_or([0.0; 3], |p| p.way(add(own[i], self.way[i], 1.0))).map(|v| v * self.shows[i]);
            let n = body.level.places[i].1;
            let way = add(way, n, held(dot(way, n), self.told.over(i, self.wall[i] + GOES_ALONG * moved, self.of.as_ref().and_then(|c| c.get(i)).map_or(-1.0, |c| c.holds))) - dot(way, n));
            if long(way) < FARTHEST { way } else { way.map(|v| v * FARTHEST / long(way)) }
        }).collect()
    }
}

fn work(body: &Body, looks: &mpsc::Receiver<Look>, send: &mpsc::Sender<Result>) {
    let mut tissue = Tissue::default();
    let mut shows = false;
    // What the meshes with something stuck on them show.
    let mut under: HashMap<usize, Vec<V>> = HashMap::new();
    while let Ok(look) = looks.recv() {
        let start = std::time::Instant::now();
        let (deep, out) = tissue.step(body, &look);
        let mut result = Result { deep, out, ..Result::default() };
        let (all, bare) = body.soft.iter().zip(&tissue.free).fold((0.0, 0.0), |a, (s, f)| (a.0 + s, a.1 + s * f));
        result.bare = bare / f32::max(all, 1e-6);
        result.holds = tissue.holds;
        result.carried = tissue.fat.carried();
        result.rests = !tissue.moves;
        let mut skin: Vec<Option<Vec<V>>> = vec![None; body.others.len() + 1];
        let tucks: Vec<Vec<f32>> = std::iter::once(tissue.tuck.clone()).chain(body.others.iter().map(|(_, from)| from.iter().map(|f| f.iter().map(|(i, share)| tissue.tuck[*i as usize] * share).sum()).collect())).collect();
        // The last one after it came to rest is her skin as it is without this.
        if tissue.moves || std::mem::replace(&mut shows, tissue.moves) || look.changed || tissue.tucking {
            shows = tissue.moves;
            let ways = if tissue.moves { tissue.ways(body, &look.bones) } else { vec![[0.0; 3]; body.level.places.len()] };
            for ((_, from), way) in body.others.iter().zip(&mut skin[1..]) {
                *way = Some(from.iter().map(|f| f.iter().fold([0.0; 3], |a, (i, share)| add(a, ways[*i as usize], *share))).collect());
            }
            skin[0] = Some(ways);
        }
        // Last the finest, as it is the one that is seen most.
        for (k, way) in skin.into_iter().enumerate().rev() {
            let level = if k == 0 { &body.level } else { &body.others[k - 1].0 };
            let on_it: Vec<_> = look.stuck.iter().filter(|s| s.0.under == level.points).collect();
            let was = under.remove(&level.points);
            if way.is_none() && on_it.is_empty() && was.is_none() {
                continue;
            }
            let new = way.is_some();
            let way: Vec<V> = match way {
                Some(way) => look.still[k].iter().zip(way).map(|(a, b)| add(*a, b, 1.0)).collect(),
                None => look.still[k].clone(),
            };
            let bent = level.bent(&way);
            // What is stuck on her goes in with her skin.
            let tucks = &tucks[k];
            let mut way = tucked(level, &way, tucks);
            if !on_it.is_empty() {
                result.stuck.extend(stuck::sit(&on_it, &mut way, &bent));
            }
            // At rest it changes only with how the piece stands on it.
            if !new && was.as_ref().is_some_and(|was| was.iter().zip(&way).all(|(a, b)| long(sub(*a, *b)) < UNSEEN)) {
                under.extend(was.filter(|_| !on_it.is_empty()).map(|was| (level.points, was)));
                continue;
            }
            if !on_it.is_empty() {
                under.insert(level.points, way.clone());
            }
            let words = level.shaped(&way, &bent);
            let way = way.iter().zip(tucks).zip(&level.places).map(|((w, t), p)| if *t > 0.0 { add(*w, p.1, *t) } else { *w }).collect();
            result.made.push(Made { points: level.points, way, tucks: tucks.clone(), bent, words });
        }
        result.ms = start.elapsed().as_secs_f32() * 1e3;
        if send.send(result).is_err() {
            return;
        }
    }
}

/// The script thread's side.
pub(super) struct Soft {
    body: Arc<Body>,
    looks: mpsc::Sender<Look>,
    results: mpsc::Receiver<Result>,
    skel: usize,
    /// Number of each bone in her skeleton, and what undoes its place as made.
    bones: Vec<Option<(i32, Place)>>,
    /// The same by name, for what is stuck on her.
    more: HashMap<u32, Option<(i32, Place)>>,
    rest: Rest,
    hands: [[Option<i32>; PER_SIDE]; 2],
    shoulders: [Option<i32>; 2],
    busy: bool,
    afresh: bool,
    last: f64,
    /// The usual time between two poses (0: not known), and the number of the last one.
    even: f32,
    count: u64,
    told: u64,
    sums: [f32; 7],
}

impl Drop for Soft {
    fn drop(&mut self) {
        crate::jiggle::POSE_WANTED.store(0, Ordering::Relaxed);
    }
}

static FAILED: AtomicBool = AtomicBool::new(false);

impl Soft {
    fn new(levels: &[Arc<Level>]) -> Option<Soft> {
        let body = Arc::new(Body::new(levels)?);
        let (looks, from) = mpsc::channel();
        let (send, results) = mpsc::channel();
        let its = body.clone();
        std::thread::Builder::new().name("vi_body soft tissue".into()).spawn(move || work(&its, &from, &send)).ok()?;
        tracing::info!("vi_body [soft tissue]: on, {} places on {} bones, {} meshes", body.level.places.len(), body.bones.len(), levels.len());
        Some(Soft { body, looks, results, skel: 0, bones: Vec::new(), more: HashMap::new(), rest: Rest::default(), hands: [[None; PER_SIDE]; 2], shoulders: [None; 2], busy: false, afresh: true, last: 0.0, even: 0.0, count: 0, told: 0, sums: [0.0; 7] })
    }

    pub(super) fn has(&self, level: &Level) -> bool {
        std::iter::once(&self.body.level).chain(self.body.others.iter().map(|o| &o.0)).any(|l| l.points == level.points)
    }

    fn of(&self, levels: &[Arc<Level>]) -> bool {
        levels.len() == self.body.others.len() + 1 && levels.iter().all(|l| l.points == self.body.level.points || self.body.others.iter().any(|o| o.0.points == l.points))
    }

    /// Where her bones and hands are, as posed last.
    /// The time since the last look is evened out: her pose is made for even frames, the clock here is not even. `None`:
    /// no new pose.
    fn look(&mut self, ped: usize) -> Option<(Vec<Place>, Arms, f32)> {
        let skel = rva::entity_skeleton(ped)?;
        let number = |tag: u32| rva::bone_index_from_tag(skel, tag).filter(|b| *b >= 0);
        if skel != self.skel || self.bones.is_empty() {
            let rest = Rest::read(skel)?;
            self.bones = self.body.bones.iter().map(|b| Some((number(*b)?, rest.0.get(b)?.inverse()?))).collect();
            self.bones[0]?;
            self.hands = HAND_TAGS.map(|h| h.map(number));
            self.shoulders = SHOULDERS.map(number);
            (self.skel, self.afresh, self.rest) = (skel, true, rest);
            self.more.clear();
        }
        let names = || self.body.bones.iter().zip(&self.bones).filter_map(|(name, b)| Some((*name, b.as_ref()?.0)));
        let hands = || HAND_TAGS.iter().flatten().chain(&SHOULDERS).zip(self.hands.iter().flatten().chain(&self.shoulders)).filter_map(|(name, b)| Some((*name, (*b)?)));
        crate::jiggle::POSE_WANTED.store(skel, Ordering::Relaxed);
        let (now, at) = {
            let kept = crate::jiggle::POSED.lock().unwrap_or_else(|e| e.into_inner());
            if kept.skel == skel && crate::jiggle::now_s() - kept.at < 0.25 {
                if kept.count == self.count {
                    return None;
                }
                self.count = kept.count;
                (Now::of(&unsafe { crate::jiggle::Pose::read(skel) }?, &kept.words, kept.slots, names().chain(hands()))?, kept.at)
            } else {
                (Now::read(skel, names().chain(hands()))?, crate::jiggle::now_s())
            }
        };
        let since = std::mem::replace(&mut self.last, at);
        let since = (at - since) as f32;
        self.even = if since > 0.0 && since < 0.5 { let even = if self.even > 0.0 { self.even } else { since }; even + (since.clamp(even * 0.4, even * 2.5) - even) * 0.15 } else { 0.0 };
        self.afresh |= self.even == 0.0;
        let seconds = if self.even > 0.0 { if since > 1.7 * self.even { since } else { self.even } } else { 1.0 / 30.0 };
        let ribs = now.0.get(&RIBS)?.after(&self.bones[0].as_ref()?.1);
        let bones = self.body.bones.iter().zip(&self.bones).map(|(name, b)| b.as_ref().and_then(|b| Some(now.0.get(name)?.after(&b.1))).unwrap_or(ribs)).collect();
        let cfg = crate::jiggle::config();
        let mut parts = Vec::new();
        for tags in HAND_TAGS.iter().filter(|_| cfg.hand_contact) {
            let at: [Option<Vec3>; PER_SIDE] = tags.map(|t| now.0.get(&t).map(|p| Vec3::new(p.0[3][0], p.0[3][1], p.0[3][2])));
            parts.extend(PIECES.iter().map(|p| {
                let (a, b) = (p.a.at(&at)?, p.b.at(&at)?);
                (cfg.forearm_contact || !p.forearm).then_some(([[a.x, a.y, a.z], [b.x, b.y, b.z]], p.r))
            }));
        }
        let place = |tag: u32| now.0.get(&tag).map(|p| p.0[3]);
        let uppers = [0, 1].map(|k| Some(([place(SHOULDERS[k])?, place(HAND_TAGS[k][0])?], UPPER_ARM)).filter(|_| cfg.hand_contact && cfg.forearm_contact));
        Some((bones, (parts, uppers), seconds))
    }

    /// How each of these bones takes what hangs on it, in the pose that is shown now. One she does not have goes with her ribs.
    fn stand(&mut self, names: &[u32]) -> Option<Vec<Place>> {
        let (skel, rest) = (self.skel, &self.rest);
        for name in names.iter().chain(&[RIBS]) {
            self.more.entry(*name).or_insert_with(|| Some((rva::bone_index_from_tag(skel, *name).filter(|b| *b >= 0)?, rest.0.get(name)?.inverse()?)));
        }
        let bones = || names.iter().chain(&[RIBS]).filter_map(|n| Some((*n, self.more.get(n)?.as_ref()?.0)));
        let kept = crate::jiggle::POSED.lock().unwrap_or_else(|e| e.into_inner());
        let now = if kept.skel == skel && crate::jiggle::now_s() - kept.at < 0.25 {
            Now::of(&unsafe { crate::jiggle::Pose::read(skel) }?, &kept.words, kept.slots, bones())?
        } else {
            Now::read(skel, bones())?
        };
        let one = |name: &u32| Some(now.0.get(name)?.after(&self.more.get(name)?.as_ref()?.1));
        let ribs = one(&RIBS)?;
        Some(names.iter().map(|n| one(n).unwrap_or(ribs)).collect())
    }
}

impl State {
    /// Script thread, every tick, after the meshes were looked over.
    pub(super) fn soft(&mut self, now: u64, base: usize) {
        let amount = crate::jiggle::config().soft_tissue;
        if self.soft.is_none() && (!(amount > 0.0) || FAILED.load(Ordering::Relaxed)) {
            return;
        }
        let Some(renderer) = self.renderer else { return };
        let levels: Vec<Arc<Level>> = self.shown.iter().filter(|m| m.level.places.len() > 500 && m.level.is_worn(&self.worn)).map(|m| m.level.clone()).collect();
        let busy = self.shown.iter().any(|m| (m.due || m.job.is_some()) && m.level.is_worn(&self.worn));
        // One that runs already goes on while a top shapes her: started again each time, her breasts would jerk.
        let on = amount > 0.0 && !levels.is_empty();
        if !on || (busy && self.soft.is_none()) || !self.soft.as_ref().is_none_or(|s| s.of(&levels)) {
            GIVES.store(0, Ordering::Relaxed);
            HELD_BACK.store(0, Ordering::Relaxed);
            if !busy {
                self.put_back(now, base, renderer);
            }
            match &mut self.soft {
                Some(s) if on && s.of(&levels) => s.afresh = true,
                _ => self.soft = None,
            }
            return;
        }
        if self.soft.is_none() {
            self.soft = Soft::new(&levels);
            if self.soft.is_none() {
                FAILED.store(true, Ordering::Relaxed);
                tracing::warn!("vi_body [soft tissue]: her body mesh cannot be used for it, it stays off");
                return;
            }
        }
        let Some(mut soft) = self.soft.take() else { return };
        let start = std::time::Instant::now();
        match soft.results.try_recv() {
            Ok(result) => {
                soft.busy = false;
                GIVES.store((amount * result.bare).clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
                HELD_BACK.store((held_back() + (holds_with(result.holds, amount) - held_back()) * 0.2).to_bits(), Ordering::Relaxed);
                // What was worked out before something else shaped her is of no use.
                if !soft.afresh {
                    self.put(&result, now, base, renderer);
                    for (mesh, words) in &result.stuck {
                        if let Some(r) = self.along.iter_mut().find(|r| r.mesh.points == mesh.points) && r.sticks(mesh, words, &self.worn, now) {
                            r.told.unseen = !face_mesh::show(renderer, base, mesh.points, mesh.len);
                        }
                    }
                }
                let cost = start.elapsed().as_secs_f32() * 1e3;
                let s = &mut soft.sums;
                *s = [s[0] + result.ms, s[1].max(result.ms), if result.made.is_empty() { s[2] } else { s[2] + 1.0 }, s[3].max(cost), s[4].max(result.deep), s[5].max(result.out), s[6].max(result.carried)];
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                FAILED.store(true, Ordering::Relaxed);
                GIVES.store(0, Ordering::Relaxed);
                HELD_BACK.store(0, Ordering::Relaxed);
                self.put_back(now, base, renderer);
                tracing::warn!("vi_body [soft tissue]: its thread stopped, it stays off");
                return;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
        if !soft.busy && let Some((bones, (hands, uppers), seconds)) = soft.look(self.ped) {
            let still = |points: usize| self.shown.iter().find(|m| m.level.points == points).map(|m| m.now.clone());
            let all: Option<Vec<Vec<V>>> = std::iter::once(&soft.body.level).chain(soft.body.others.iter().map(|o| &o.0)).map(|l| still(l.points)).collect();
            let cells = self.shown.iter().find(|m| m.level.points == soft.body.level.points).map(|m| m.all.clone());
            if let (Some(still), Some(cells)) = (all, cells) {
                let (afresh, changed) = (std::mem::take(&mut soft.afresh), std::mem::take(&mut self.reshaped));
                let on_her: Vec<Arc<Along>> = self.along.iter().filter(|r| r.mesh.stuck.is_some() && r.mesh.is_worn(&self.worn)).map(|r| r.mesh.clone()).collect();
                let stuck = on_her.into_iter().filter_map(|a| { let bones = soft.stand(&a.stuck.as_ref()?.bones)?; Some((a, bones)) }).collect();
                let all = |of: &[[AtomicU32; 3]; 2]| [0, 1].map(|b: usize| [0, 1, 2].map(|c: usize| f32::from_bits(of[b][c].load(Ordering::Relaxed))));
                soft.busy = soft.looks.send(Look { seconds, bones, hands, uppers, amount, kept: all(&KEPT), swung: (all(&SWUNG), f32::from_bits(CLEAVAGE.load(Ordering::Relaxed))), in_top: f32::from_bits(IN_TOP.load(Ordering::Relaxed)), still, cells, afresh, changed, tucks: super::super::other::knows_tucked(), stuck }).is_ok();
            }
        }
        if now >= soft.told {
            let [_, slowest, shown, cost, deep, out, carried] = std::mem::take(&mut soft.sums);
            if soft.told != 0 && shown > 0.0 {
                tracing::info!(
                    "vi_body [soft tissue]: {shown:.0} shapes in 10 s, {:.1} mm in and {:.1} mm out at most, worked out in {slowest:.1} ms at most on its own thread, written in {cost:.2} ms at most, carried by an arm {:.0} %",
                    deep * 1e3, out * 1e3, carried * 1e2,
                );
            }
            soft.told = now + LOG_MS;
        }
        self.soft = Some(soft);
    }

    fn put(&mut self, result: &Result, now: u64, base: usize, renderer: Renderer) {
        for made in &result.made {
            let Some(m) = self.shown.iter_mut().find(|m| m.level.points == made.points) else { continue };
            if !m.level.there() {
                continue;
            }
            // ogc-cloth keeps the clothes outside her skin as it is now.
            let follows = told_there(&m.cells);
            let under = m.level.middle && (follows || made.tucks.iter().chain(&m.tucks).any(|t| *t > 0.0));
            let wrote = if under { tell(self.ped, &m.level, if follows { &made.way } else { &m.now }, &made.tucks, || m.level.write(&made.words)) } else { m.level.write(&made.words) };
            if !wrote {
                continue;
            }
            m.left.clone_from(&made.words.points);
            m.tucks.clone_from(&made.tucks);
            (m.soft, m.bent, m.turn) = ((!result.rests).then(|| made.way.clone()), made.bent.clone(), m.turn.wrapping_add(1));
            if !face_mesh::show(renderer, base, m.level.points, m.level.len) {
                m.told.again(now);
            }
        }
        self.along_too(now, base, renderer);
    }

    /// Her skin as it is without this.
    fn put_back(&mut self, now: u64, base: usize, renderer: Renderer) {
        let mut any = false;
        let reshaped = std::mem::take(&mut self.reshaped);
        for m in self.shown.iter_mut().filter(|m| m.soft.is_some() || reshaped || !m.tucks.is_empty()) {
            m.soft = None;
            m.tucks.clear();
            if !m.level.there() {
                continue;
            }
            let bent = m.level.bent(&m.now);
            let words = m.level.shaped(&m.now, &bent);
            if if m.level.middle { tell(self.ped, &m.level, &m.now, &[], || m.level.write(&words)) } else { m.level.write(&words) } {
                (m.left, m.bent, m.turn) = (words.points, bent, m.turn.wrapping_add(1));
                m.told.again(now);
                any = true;
            }
        }
        if any {
            self.along_too(now, base, renderer);
        }
    }

    fn along_too(&mut self, now: u64, base: usize, renderer: Renderer) {
        for r in &mut self.along {
            if r.follow(&self.shown, &self.worn, now) {
                r.told.unseen = !face_mesh::show(renderer, base, r.mesh.points, r.mesh.len);
            }
        }
    }
}

/// The tissue without a game: bones and hands are given.
#[cfg(test)]
pub(super) struct Trial {
    body: Body,
    tissue: Tissue,
    cells: Arc<Vec<Cell>>,
    pub(super) amount: f32,
    pub(super) kept: [V; 2],
    pub(super) swung: ([V; 2], f32),
    pub(super) in_top: f32,
    /// What a top does to her skin in the near mesh.
    pub(super) still: Vec<V>,
    pub(super) uppers: [Option<([V; 2], f32)>; 2],
    pub(super) seconds: f32,
}

#[cfg(test)]
impl Trial {
    pub(super) fn new(levels: &[Arc<Level>], cells: Vec<Cell>) -> Trial {
        Trial { body: Body::new(levels).unwrap(), tissue: Tissue::default(), cells: Arc::new(cells), amount: 1.0, kept: [[0.0; 3]; 2], swung: ([[0.0; 3]; 2], 1.0), in_top: 1.0, still: Vec::new(), uppers: [None; 2], seconds: 1.0 / 30.0 }
    }

    pub(super) fn bones(&self, rest: &Rest, now: &Now) -> Vec<Place> {
        let one = |name: &u32| Some(now.0.get(name)?.after(&rest.0.get(name)?.inverse()?));
        let ribs = one(&RIBS).unwrap();
        self.body.bones.iter().map(|b| one(b).unwrap_or(ribs)).collect()
    }

    /// The numbers of the bones that swing.
    pub(super) fn swinging(&self) -> Vec<usize> {
        let tags = SWINGING.map(crate::bones::joaat32);
        (0..self.body.bones.len()).filter(|i| tags.contains(&self.body.bones[*i])).collect()
    }

    /// Where a place is, the way it faces there, how soft it is, and what the tissue does there.
    pub(super) fn at(&self, i: usize) -> (V, V, f32, V) {
        let x = &self.tissue.x;
        let n = self.body.level.faces.iter().filter(|f| f.contains(&(i as u32)) && f.iter().all(|k| (*k as usize) < x.len())).fold([0.0; 3], |a, f| add(a, face_normal(f.map(|k| x[k as usize])), 1.0));
        (x[i], unit(n), self.body.soft[i], add(add(self.tissue.u[i], unit(n), self.tissue.out[i] - self.tissue.caught[i]), self.tissue.way[i], 1.0))
    }

    /// One frame: how far in, how far out, and the ways in the near mesh.
    pub(super) fn frame(&mut self, bones: &[Place], hands: Vec<Option<([V; 2], f32)>>) -> (f32, f32, Vec<V>) {
        let mut still: Vec<Vec<V>> = std::iter::once(&self.body.level).chain(self.body.others.iter().map(|o| &o.0)).map(|l| vec![[0.0; 3]; l.places.len()]).collect();
        if !self.still.is_empty() { still[0].clone_from(&self.still) }
        let look = Look { seconds: self.seconds, bones: bones.to_vec(), hands, uppers: self.uppers, amount: self.amount, kept: self.kept, swung: self.swung, in_top: self.in_top.min(1.0), still, cells: self.cells.clone(), afresh: false, changed: false, tucks: false, stuck: Vec::new() };
        let (deep, out) = self.tissue.step(&self.body, &look);
        let ways = if self.tissue.moves { self.tissue.ways(&self.body, bones) } else { vec![[0.0; 3]; self.body.level.places.len()] };
        (deep, out, ways)
    }

    /// The tissue's own thread at rest, with these stuck on her for two frames and off again for two: how many words of theirs
    /// and shapes of her skin come of each frame, and how far the skin goes in those at most (metres).
    pub(super) fn at_rest(levels: &[Arc<Level>], bones: &[Place], stuck: &[(Arc<Along>, Vec<Place>)]) -> Vec<(usize, usize, f32)> {
        let body = Body::new(levels).unwrap();
        let still: Vec<Vec<V>> = std::iter::once(&body.level).chain(body.others.iter().map(|o| &o.0)).map(|l| vec![[0.0; 3]; l.places.len()]).collect();
        let ((ask, looks), (send, got)) = (mpsc::channel(), mpsc::channel());
        for stuck in [stuck, stuck, &[], &[]] {
            ask.send(Look { seconds: 1.0 / 30.0, bones: bones.to_vec(), hands: Vec::new(), uppers: [None; 2], amount: 1.0, kept: [[0.0; 3]; 2], swung: ([[0.0; 3]; 2], 1.0), in_top: 1.0, still: still.clone(), cells: Arc::default(), afresh: true, changed: false, tucks: false, stuck: stuck.to_vec() }).unwrap();
        }
        drop(ask);
        work(&body, &looks, &send);
        drop(send);
        got.iter().map(|r| (r.stuck.len(), r.made.len(), r.made.iter().flat_map(|m| &m.way).map(|w| long(*w)).fold(0.0, f32::max))).collect()
    }

    /// How thick the fat is around the ball of each breast, as it hangs (metres): below, in front, above and behind it.
    pub(super) fn fat_around(&self, bones: &[Place]) -> [[f32; 4]; 2] {
        self.body.flesh.fat_around(bones, &self.tissue.held, &self.body.breast, &self.body.left)
    }

    /// Share of the swing that her bones leave to the tissue, and the cells of the cloth over her.
    pub(super) fn keeps(&self) -> (f32, &[Cell]) { (holds_with(self.tissue.holds, self.amount), &self.cells) }

    pub(super) fn meets(&self) -> [[super::fat::Meets; 2]; 2] {
        self.tissue.fat.meets()
    }

    pub(super) fn pressed_way(&self, part: usize) -> [(V, f32); 2] {
        [0, 1].map(|side| self.tissue.fat.pressed_way(part, side))
    }

    pub(super) fn stays(&self, i: usize) -> f32 {
        self.body.level.stays[i]
    }

    pub(super) fn made(&self, i: usize) -> V {
        self.body.level.places[i].0
    }

    pub(super) fn squeezed(&self) -> [V; 2] {
        self.tissue.fat.squeezed()
    }

    pub(super) fn seen(&self) -> [[[f32; 5]; 2]; 2] {
        self.tissue.fat.seen
    }

    /// How far a place goes with the flesh (`at` has it in both the place and the way).
    pub(super) fn lain(&self, i: usize) -> V {
        self.tissue.way[i]
    }

    /// Where her skin is folded over 45 degrees as shown and was not as held: the middle of each such edge, shown and held.
    pub(super) fn creased(&self) -> Vec<(V, V)> {
        self.folded().into_iter().map(|f| (f.0, f.1)).collect()
    }

    /// How many of them there are, and how many of those are seen from the front.
    pub(super) fn creases(&self, front: V, from: f32) -> [usize; 2] {
        let all = self.folded();
        [all.len(), self.seen_creases(front, from).len()]
    }

    pub(super) fn seen_creases(&self, front: V, from: f32) -> Vec<V> {
        self.folded().iter().filter(|f| dot(f.0, front) > from && f.2.iter().any(|n| dot(*n, front) > 0.3)).map(|f| f.0).collect()
    }

    fn folded(&self) -> Vec<(V, V, [V; 2])> {
        let (l, t) = (&self.body.level, &self.tissue);
        let own = t.own(&self.body);
        let shown = |i: u32| add(add(t.held[i as usize], t.way[i as usize], 1.0), own[i as usize], 1.0);
        let held = |i: u32| t.held[i as usize];
        let mut edges: std::collections::HashMap<(u32, u32), (V, V)> = std::collections::HashMap::new();
        let mut all = Vec::new();
        for f in l.faces.iter().filter(|f| f.iter().all(|i| (*i as usize) < l.places.len() && self.body.soft[*i as usize] > 0.3)) {
            let n = (unit(face_normal(f.map(shown))), unit(face_normal(f.map(held))));
            for k in 0..3 {
                let (a, b) = (f[k], f[(k + 1) % 3]);
                if let Some(m) = edges.insert((a.min(b), a.max(b)), n) {
                    if dot(m.0, n.0) < 0.7 && dot(m.1, n.1) >= 0.7 {
                        all.push((shown(a), held(a), [m.0, n.0]));
                    }
                }
            }
        }
        all
    }

    /// Her skin as shown and as the bones hold it, how soft each place is and whose breast it is on, and its faces.
    pub(super) fn skins(&self) -> (Vec<V>, &[V], &[f32], &[bool], &[[u32; 3]]) {
        let t = &self.tissue;
        let own = t.own(&self.body);
        let shown = (0..t.held.len()).map(|i| add(add(t.held[i], t.way[i], 1.0), own[i], 1.0)).collect();
        (shown, &t.held, &self.body.breast, &self.body.left, &self.body.level.faces)
    }

    pub(super) fn flesh_holds(&self) -> [[f32; 2]; 2] {
        self.tissue.fat.holds(&self.body.flesh)
    }

    pub(super) fn shown(&self) -> Vec<V> {
        self.skins().0
    }

    pub(super) fn places(&self) -> usize { self.body.level.places.len() }

    pub(super) fn bone_name(&self, k: usize) -> u32 { self.body.bones[k] }

    /// Does this bone hold the breast that `left` is true for?
    pub(super) fn left_bone(&self, k: usize) -> bool {
        let of = |left: bool| self.body.holds.iter().zip(&self.body.left).filter(|(_, l)| **l == left).flat_map(|(h, _)| h).filter(|h| usize::from(h.0) == k).map(|h| h.1).sum::<f32>();
        of(true) > of(false)
    }

    /// How much larger each breast is than it was with this skin (cubic metres): what lies over her ribs, wherever it goes.
    pub(super) fn grown(&self, first: &[V], axes: [V; 2]) -> [f32; 2] {
        let ribs = self.body.ribs(first, axes);
        if std::env::var("PARTS").is_ok() {
            let t = &self.tissue;
            let of = |at: Vec<V>| self.body.over(ribs, &at, axes).iter().sum::<f32>();
            let was = of(first.to_vec());
            let with: Vec<V> = t.held.iter().zip(&t.way).map(|(a, b)| add(*a, *b, 1.0)).collect();
            println!("PARTS held {:+.1} flesh {:+.1} all {:+.1} % comes {:.1} mm whole {:+.1}", (of(t.held.clone()) / was - 1.0) * 100.0, (of(with) / was - 1.0) * 100.0, (of(self.shown()) / was - 1.0) * 100.0, t.fat.comes() * 1e3, (t.fat.wholes() / was - 1.0) * 100.0);
        }
        let (now, was) = (self.body.over(ribs, &self.shown(), axes), self.body.over(ribs, first, axes));
        [now[0] - was[0], now[1] - was[1]]
    }

    /// Her skin if the flesh were just where it belongs.
    pub(super) fn belongs(&self) -> Vec<V> {
        self.tissue.held.iter().zip(self.tissue.fat.belongs(&self.body.flesh)).map(|(a, b)| add(*a, b, 1.0)).collect()
    }

    /// Share of each breast, of what stands before the ribs, that is the heavy ball in it.
    pub(super) fn ball(&self) -> [f32; 2] {
        self.body.flesh.share_of_ball()
    }

    /// How far each ball is from where it belongs (up, forward, across), and how far each arm carries it.
    pub(super) fn balls(&self) -> ([V; 2], [[f32; 2]; 2]) {
        self.tissue.fat.balls()
    }

    /// The size of each breast as held (cubic metres).
    pub(super) fn whole(&self, bones: &[Place]) -> [f32; 2] {
        self.body.flesh.whole(bones)
    }

    pub(super) fn axes(&self, bones: &[Place]) -> [V; 2] {
        self.body.flesh.axes(&bones[0])
    }

    pub(super) fn points(&self, i: usize) -> String {
        self.tissue.fat.points(&self.body.flesh, i)
    }

    /// How firmly the top holds her, and what each place can do under it: how free it is and how far out it can go.
    pub(super) fn under(&self) -> (f32, &[f32], &[f32]) {
        (self.tissue.holds, &self.tissue.free, &self.tissue.wall)
    }

    pub(super) fn is_moving(&self) -> bool {
        self.tissue.moves
    }

    /// What is missing of each breast (cubic metres).
    pub(super) fn gone(&self) -> [f32; 2] {
        let (l, t) = (&self.body.level, &self.tissue);
        let own = t.own(&self.body);
        // Seen from the middle of her chest: the skin around them does not all stay where it is.
        let from = self.body.middle(&t.held);
        let shown = |i: u32| add(add(t.held[i as usize], t.way[i as usize], 1.0), own[i as usize], 1.0);
        let six = |[a, b, c]: [V; 3]| dot(cross(sub(a, from), sub(b, from)), sub(c, from));
        [false, true].map(|left| l.faces.iter().filter(|f| f.iter().all(|i| (*i as usize) < l.places.len()) && self.body.left[f[0] as usize] == left).map(|f| six(f.map(shown)) - six(f.map(|i| t.held[i as usize]))).sum::<f32>() / 6.0)
    }

    /// Edges between two of its faces that are turned more than this from each other (cosine), as the bones hold them
    /// and as shown.
    pub(super) fn size(&self) -> String {
        self.tissue.fat.size(&self.body.flesh)
    }

    pub(super) fn folds(&self, more: f32, seen: impl Fn(V) -> bool) -> [usize; 2] {
        let (l, t) = (&self.body.level, &self.tissue);
        let own = t.own(&self.body);
        let shown = |i: u32| add(add(t.held[i as usize], t.way[i as usize], 1.0), own[i as usize], 1.0);
        let count = |at: &dyn Fn(u32) -> V| {
            let mut edges = std::collections::HashMap::new();
            let mut folds = 0;
            for f in l.faces.iter().filter(|f| f.iter().all(|i| (*i as usize) < l.places.len() && self.body.soft[*i as usize] > 0.3)) {
                if !seen(at(f[0])) { continue; }
                let n = unit(face_normal(f.map(at)));
                for k in 0..3 {
                    let (a, b) = (f[k], f[(k + 1) % 3]);
                    if let Some(m) = edges.insert((a.min(b), a.max(b)), n) {
                        folds += usize::from(dot(m, n) < more);
                    }
                }
            }
            folds
        };
        [count(&|i| t.held[i as usize]), count(&shown)]
    }
}

#[cfg(test)]
mod tuck_tests {
    use super::*;

    #[test]
    fn covered_skin_lies_deep_its_edge_a_little_and_bare_skin_where_it_belongs() {
        let cell = |covered: bool, edge: f32, grows: f32| Cell { height: covered.then_some(0.003), edge, grows, holds: 1.0, ..super::super::super::shape::FREE };
        assert_eq!(tuck(&cell(true, 0.05, 1.0)), TUCK.0);
        assert!((tuck(&cell(true, 0.0, 1.0)) - TUCK.1).abs() < 1e-6 && (tuck(&cell(false, 0.0, 1.0)) - TUCK.1).abs() < 1e-6, "the same from both sides of the edge");
        assert_eq!(tuck(&cell(false, TUCKS.1, 1.0)), 0.0);
        assert_eq!(tuck(&super::super::super::shape::FREE), 0.0);
        assert!((tuck(&cell(true, 0.05, 2.0)) - TUCK.0 / 2.0).abs() < 1e-6, "as deep as shown, however much she has grown");
    }
}

#[cfg(test)]
mod told_tests {
    use super::*;

    #[test]
    fn a_tight_top_that_is_told_holds_the_skin() {
        let places = [([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]), ([0.5, 0.0, 0.0], [0.0, 0.0, 1.0])];
        let mut told = Told::default();
        let say = |room: f32| [7, 0.0f32.to_bits(), 0.0f32.to_bits(), 0.01f32.to_bits(), room.to_bits()].to_vec();
        told.words = say(0.005);
        told.take(&places, &[1.0, 1.0], 0.025);
        // Under the top: no farther than the cloth. Far from any point told: as guessed.
        assert_eq!((told.over(0, 0.013, 1.0), told.over(1, 0.013, 1.0), told.over(0, 0.002, 1.0)), (0.005, 0.013, 0.002));
        // Skin never gets past it, however hard it is thrown, and going in is as before.
        assert!(held(0.1, told.over(0, 0.013, 1.0)) <= 0.005);
        assert_eq!(held(-0.01, told.over(0, 0.013, 1.0)), -0.01);
        // A loose top is left to the guess.
        assert_eq!(told.over(0, 0.013, 0.65), 0.013);
        // Less room is taken at once, more over a moment.
        told.words = say(0.003);
        told.take(&places, &[1.0, 1.0], 0.025);
        assert_eq!(told.over(0, 0.013, 1.0), 0.003);
        told.words = say(0.009);
        told.take(&places, &[1.0, 1.0], 0.025);
        assert!(told.over(0, 0.013, 1.0) > 0.003 && told.over(0, 0.013, 1.0) < 0.009);
    }
}
