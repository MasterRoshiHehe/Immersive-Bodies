//! Where the clothes sit on her. Skin and clothes hang on different bones, and a body of another size moves those apart:
//! the edge of a top that was made to lie on the breast comes to lie centimetres beside that place. So the top is posed
//! as the game does it, and every point of it is taken back to where it would lie over her skin as made. What [`shape`]
//! finds out from that fits what is seen.
//!
//! [`shape`]: super::shape

use std::collections::HashMap;

use super::pointer;
use super::shape::{Mesh, V};
use super::skin::Level;
use crate::bones::joaat32;
use crate::face_mesh::read_words;
use crate::jiggle::Pose;
use crate::wardrobe_studio::read_safe;

/// Bones of a point by name, with their shares.
pub type Hold = [(u32, f32); 8];

/// Several of them, each with its share.
pub fn mixed(of: &[Hold], shares: &[f32]) -> Hold {
    let mut all: Vec<(u32, f32)> = Vec::new();
    for (&(name, by), share) in of.iter().zip(shares).flat_map(|(h, s)| h.iter().map(move |b| (b, *s))) {
        if by * share > 0.0 {
            match all.iter_mut().find(|b| b.0 == name) {
                Some(b) => b.1 += by * share,
                None => all.push((name, by * share)),
            }
        }
    }
    all.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
    all.truncate(8);
    let sum: f32 = all.iter().map(|b| b.1).sum();
    let mut out = [(0, 0.0); 8];
    out.iter_mut().zip(&all).for_each(|(o, b)| *o = (b.0, b.1 / sum.max(1e-6)));
    out
}

/// Columns of a 3x3 matrix, and a move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place(pub [V; 4]);

fn sum(a: V, b: V, by: f32) -> V {
    [a[0] + b[0] * by, a[1] + b[1] * by, a[2] + b[2] * by]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(v: V) -> V {
    v.map(|c| c / dot(v, v).sqrt().max(1e-12))
}

/// The spot of a face closest to `p`, as shares of its corners.
fn nearest_on([a, b, c]: [V; 3], p: V) -> V {
    let n = cross(sum(b, a, -1.0), sum(c, a, -1.0));
    let to = sum(p, a, -1.0);
    let all = dot(n, n).max(1e-20);
    let (v, w) = (dot(cross(to, sum(c, a, -1.0)), n) / all, dot(cross(sum(b, a, -1.0), to), n) / all);
    let by = [1.0 - v - w, v, w];
    if by.iter().all(|s| *s >= 0.0) {
        return by;
    }
    // Beside the face: on one of its sides.
    let corners = [a, b, c];
    (0..3).map(|k| {
        let l = (k + 1) % 3;
        let side = sum(corners[l], corners[k], -1.0);
        let on = (dot(sum(p, corners[k], -1.0), side) / dot(side, side).max(1e-20)).clamp(0.0, 1.0);
        let mut by = [0.0; 3];
        (by[k], by[l]) = (1.0 - on, on);
        (far(sum(corners[k], side, on), p), by)
    }).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(by, |s| s.1)
}

fn far(a: V, b: V) -> f32 {
    let d = sum(a, b, -1.0);
    dot(d, d)
}

impl Place {
    const NONE: Place = Place([[0.0; 3]; 4]);

    fn new(q: [f32; 4], t: V, s: V) -> Option<Place> {
        let n: f32 = q.iter().map(|v| v * v).sum();
        if !(0.9..1.1).contains(&n) || !t.iter().chain(&s).all(|v| v.is_finite() && v.abs() < 100.0) {
            return None;
        }
        let ([x, y, z, w], n) = (q, 2.0 / n);
        let turn = [
            [1.0 - n * (y * y + z * z), n * (x * y + z * w), n * (x * z - y * w)],
            [n * (x * y - z * w), 1.0 - n * (x * x + z * z), n * (y * z + x * w)],
            [n * (x * z + y * w), n * (y * z - x * w), 1.0 - n * (x * x + y * y)],
        ];
        Some(Place([turn[0].map(|v| v * s[0]), turn[1].map(|v| v * s[1]), turn[2].map(|v| v * s[2]), t]))
    }

    pub(super) fn way(&self, p: V) -> V {
        sum(sum(self.0[0].map(|v| v * p[0]), self.0[1], p[1]), self.0[2], p[2])
    }

    pub(super) fn point(&self, p: V) -> V {
        sum(self.way(p), self.0[3], 1.0)
    }

    /// First `o`, then this.
    pub(super) fn after(&self, o: &Place) -> Place {
        Place([self.way(o.0[0]), self.way(o.0[1]), self.way(o.0[2]), self.point(o.0[3])])
    }

    pub(super) fn add(&mut self, o: &Place, by: f32) {
        (0..4).for_each(|k| self.0[k] = sum(self.0[k], o.0[k], by));
    }

    /// `None` when it flattens what it moves.
    pub(super) fn inverse(&self) -> Option<Place> {
        let [a, b, c, t] = self.0;
        let d = dot(a, cross(b, c));
        if !(d.abs() > 1e-6) {
            return None;
        }
        let rows = [cross(b, c), cross(c, a), cross(a, b)].map(|r| r.map(|v| v / d));
        let turned = Place([[rows[0][0], rows[1][0], rows[2][0]], [rows[0][1], rows[1][1], rows[2][1]], [rows[0][2], rows[1][2], rows[2][2]], [0.0; 3]]);
        let t = turned.way(t);
        Some(Place([turned.0[0], turned.0[1], turned.0[2], t.map(|v| -v)]))
    }

    /// How many times as large it makes things.
    fn large(&self) -> f32 {
        dot(self.0[0], cross(self.0[1], self.0[2])).abs().cbrt()
    }

    fn differs(&self, o: &Place) -> f32 {
        (0..4).map(|k| far(self.0[k], o.0[k]).sqrt()).fold(0.0, f32::max)
    }
}

/// Bones of the points of a mesh: `names` in the order the mesh numbers them. `None` when the mesh has none.
pub fn holds(geometry: usize, names: &[u32], count: usize) -> Option<Vec<Hold>> {
    let buffer = pointer(geometry + 8)?;
    let (points, declaration) = (pointer(buffer + 0x18)?, pointer(buffer + 0x40)?);
    let stream = |slot: usize, sizes: &[u8]| {
        let size = read_safe::<u8>(declaration + 0xD0 + slot).filter(|s| sizes.contains(s))? as usize;
        let at = points + read_safe::<u32>(declaration + 4 * slot)? as usize;
        let b: Vec<u8> = read_words(at, (size * count).div_ceil(8))?.into_iter().flat_map(u64::to_le_bytes).collect();
        Some((b, size))
    };
    let mut out = vec![[(0, 0.0); 8]; count];
    for (set, (bones, shares)) in [(20, 16), (21, 17)].into_iter().enumerate() {
        let (Some((b, wide)), Some((w, _))) = (stream(bones, &[4, 16]), stream(shares, &[4])) else {
            if set == 0 { return None } else { continue }
        };
        for (i, hold) in out.iter_mut().enumerate() {
            for k in 0..4 {
                let share = w[4 * i + k];
                if share > 0 {
                    let at = 16 * i + 4 * k;
                    // Above the number of the bone stands what the game's own cloth does with the point.
                    let bone = if wide == 16 { u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize & 0xFFF } else { b[4 * i + k] as usize };
                    hold[4 * set + k] = (*names.get(bone)?, f32::from(share));
                }
            }
        }
    }
    for hold in &mut out {
        let all: f32 = hold.iter().map(|h| h.1).sum();
        if all <= 0.0 {
            return None;
        }
        hold.iter_mut().for_each(|h| h.1 /= all);
    }
    Some(out)
}

/// Names of the bones of a model.
pub fn names(model: usize) -> Option<Vec<u32>> {
    let n = read_safe::<u16>(model + 0x14).filter(|n| (1..=1024).contains(n))? as usize;
    let list = pointer(model + 0x28)?;
    let mut out: Vec<u32> = read_words(list, n / 2)?.into_iter().flat_map(|w| [w as u32, (w >> 32) as u32]).collect();
    if n % 2 == 1 {
        out.push(read_safe(list + 4 * (n - 1))?);
    }
    Some(out)
}

/// A bone as made: its name, the one it hangs on, and its place there.
pub type Made = (u32, Option<u32>, Place);

const RECORD: usize = 0x50;

/// The bones a garment brings along.
pub fn brought(drawable: usize) -> Vec<Made> {
    let more = read_safe::<u32>(drawable + 0x9C).filter(|n| *n <= 32).unwrap_or(0) as usize;
    let list = pointer(drawable + 0xA0);
    let lists = pointer(drawable + 0x18).into_iter().chain((0..more).filter_map(|i| pointer(list? + 8 * i)));
    lists.filter_map(records).flatten().collect()
}

fn records(at: usize) -> Option<Vec<Made>> {
    let n = read_safe::<u16>(at + 0x70).filter(|n| (1..=2048).contains(n))? as usize;
    let all = read_words(pointer(at + 0x28)?, n * RECORD / 8)?;
    let parents = read_words(pointer(at + 0x40)?, (n * 2).div_ceil(8))?;
    let word = |i: usize, o: usize| (all[(i * RECORD + o) / 8] >> (o % 8 * 8)) as u32;
    let number = |i: usize, o: usize| f32::from_bits(word(i, o));
    (0..n).map(|i| {
        let up = (parents[i / 4] >> (i % 4 * 16)) as i16;
        // A parent of another list is named.
        let parent = if up >= 0 && (up as usize) < i { Some(word(up as usize, 0x1C)) } else { Some(word(i, 0x2C)).filter(|p| *p != 0) };
        let q = [0, 4, 8, 12].map(|o| number(i, o));
        Some((word(i, 0x1C), parent, Place::new(q, [16, 20, 24].map(|o| number(i, o)), [0x20, 0x24, 0x28].map(|o| number(i, o)))?))
    }).collect()
}

/// Her bones as made: where each is in the space of the whole.
#[derive(Default, Clone)]
pub struct Rest(pub HashMap<u32, Place>);

impl Rest {
    pub fn read(skel: usize) -> Option<Rest> {
        let at = pointer(skel + 0x18)?;
        let all = records(at)?;
        // A matrix for each that undoes its place.
        let undo = read_words(pointer(at + 0x30)?, all.len() * 8)?;
        let mut out = HashMap::new();
        for (i, (name, ..)) in all.iter().enumerate() {
            let v = |k: usize| f32::from_bits((undo[8 * i + k / 2] >> (k % 2 * 32)) as u32);
            let m = Place(std::array::from_fn(|c| std::array::from_fn(|k| v(4 * c + k))));
            out.insert(*name, m.inverse()?);
        }
        Some(Rest(out))
    }

    fn bring(&mut self, bones: &[Made]) {
        for (name, parent, local) in bones {
            if let Some(up) = parent.and_then(|p| self.0.get(&p)).copied() {
                self.0.entry(*name).or_insert_with(|| up.after(local));
            }
        }
    }
}

/// Where her bones are, seen from her ribs, so that it does not matter how she stands.
#[derive(Clone, Default)]
pub struct Now(pub HashMap<u32, Place>);

const RIBS: u32 = joaat32("SKEL_Spine3");
/// The bones that say how big her breasts are and where. None of them swings.
const BREASTS: [u32; 2] = [joaat32("BM_L_Breast"), joaat32("BM_R_Breast")];

impl Now {
    /// Script thread only. `bones`: names with their numbers in her skeleton.
    pub fn read(skel: usize, bones: impl Iterator<Item = (u32, i32)>) -> Option<Now> {
        let pose = unsafe { Pose::read(skel) }?;
        let (all, n) = pose.whole()?;
        Now::of(&pose, &all, n, bones)
    }

    /// The same from places that were read before (`Pose::whole`).
    pub fn of(pose: &Pose, all: &[u64], n: usize, bones: impl Iterator<Item = (u32, i32)>) -> Option<Now> {
        let one = |slot: usize| {
            let v = |k: usize| f32::from_bits((all[slot * 6 + k / 2] >> (k % 2 * 32)) as u32);
            Place::new([v(0), v(1), v(2), v(3)], [v(4), v(5), v(6)], [v(8), v(9), v(10)])
        };
        let mut out: HashMap<u32, Place> =
            bones.filter_map(|(name, bone)| Some((name, one(unsafe { pose.slot(bone) }.filter(|s| *s < n)?)?))).collect();
        let ribs = out.get(&RIBS)?.inverse()?;
        out.values_mut().for_each(|p| *p = ribs.after(p));
        Some(Now(out))
    }

    /// Breasts of this size, so far from where they hang.
    #[cfg(test)]
    pub fn like(size: f32, off: f32) -> Now {
        Now(BREASTS.iter().filter_map(|b| Some((*b, Place::new([0.0, 0.0, 0.0, 1.0], [off, 0.1, 0.0], [size; 3])?))).collect())
    }

    /// The middle of several looks: the breasts swing.
    pub fn middle(all: &[Now]) -> Option<Now> {
        let last = all.last()?;
        Some(Now(last.0.keys().map(|name| {
            let seen: Vec<&Place> = all.iter().filter_map(|a| a.0.get(name)).collect();
            let mut mean = Place::NONE;
            seen.iter().for_each(|p| mean.add(p, 1.0 / seen.len() as f32));
            (*name, mean)
        }).collect()))
    }

    /// Are her breasts of the same size and at the same place in both? The game itself moves them by up to 2 mm and 2 %.
    pub fn same_body(&self, o: &Now) -> bool {
        BREASTS.iter().all(|b| match (self.0.get(b), o.0.get(b)) {
            (Some(a), Some(b)) => a.differs(b) < 0.08 && far(a.0[3], b.0[3]) < 0.005f32.powi(2),
            _ => false,
        })
    }

    /// Are her breasts of the same size in both, wherever her arms pull them?
    pub fn same_size(&self, o: &Now) -> bool {
        BREASTS.iter().all(|b| match (self.0.get(b), o.0.get(b)) {
            (Some(a), Some(b)) => (0..3).all(|k| {
                let (a, b) = (dot(a.0[k], a.0[k]).sqrt(), dot(b.0[k], b.0[k]).sqrt());
                (a - b).abs() < 0.05 * a.max(1.0)
            }),
            _ => false,
        })
    }
}

/// How each bone takes what hangs on it from where it was made to where it is.
pub struct Ways(HashMap<u32, Place>);

impl Ways {
    pub fn new(now: &Now, rest: &Rest, bones: &[Made]) -> Ways {
        let mut rest = rest.clone();
        rest.bring(bones);
        let mut out: HashMap<u32, Place> = now.0.iter().filter_map(|(n, p)| Some((*n, p.after(&rest.0.get(n)?.inverse()?)))).collect();
        // A bone that nobody moves goes with the one it hangs on.
        for (name, parent, _) in bones {
            if !out.contains_key(name) && let Some(up) = parent.and_then(|p| out.get(&p)).copied() {
                out.insert(*name, up);
            }
        }
        Ways(out)
    }

    fn of(&self, hold: &Hold) -> Option<Place> {
        let mut out = Place::NONE;
        for (name, share) in hold.iter().filter(|h| h.1 > 0.0) {
            out.add(self.0.get(name).or_else(|| self.0.get(&RIBS))?, *share);
        }
        Some(out)
    }
}

/// Her skin is looked at this far around the breasts: a point over the collarbone has its place there.
pub const WIDER: f32 = 0.12;
/// Points further than this from that skin as made stay as they are.
const AROUND: f32 = 0.09;
/// A point of a garment looks for skin among the places no further than this from where it was made, or it could take
/// the belly for the breast that hangs over it.
const NEAR: f32 = 0.06;
const MORE: f32 = 0.012;
/// So many places of the skin say together where a point is over it.
const PLACES: usize = 8;
const SOFT: f32 = 0.002;
/// The spot a point of the cloth lies on is looked for in the faces at so many places of the skin, and not on the other
/// breast: points further than this from the middle have a side.
const CORNERS: usize = 6;
const MIDDLE: f32 = 0.010;
/// No point is taken further than this. One that would be is not understood.
const MOST: f32 = 0.08;
const MOST_LIFTED: f32 = 0.10;
/// A place whose bones differ this much from those around it is left to them.
const MOST_BEND: f32 = 0.7;

/// Her skin as made and as it is now, without what a top does to it and with that.
pub struct Skin {
    made: Vec<V>,
    now: Vec<V>,
    ways: Vec<Place>,
    /// The way a top takes each place in the mesh, and where it is then. Empty: none does.
    pressed: Vec<V>,
    there: Vec<V>,
    /// Its faces, which of them meet at each place, and the way it faces: as made, and as it is with what a top does to it.
    faces: Vec<[u32; 3]>,
    of: Vec<Vec<u32>>,
    out: [Vec<V>; 2],
}

impl Skin {
    pub fn new(level: &Level, ways: &Ways) -> Option<Skin> {
        let hang = level.hang.as_ref()?;
        let made: Vec<V> = hang.iter().map(|h| h.0).collect();
        let ways = hang.iter().map(|h| ways.of(&h.1)).collect::<Option<Vec<_>>>()?;
        let now = made.iter().zip(&ways).map(|(p, w)| w.point(*p)).collect();
        let mut of = vec![Vec::new(); made.len()];
        level.around.iter().enumerate().for_each(|(i, f)| f.iter().for_each(|&c| of[c as usize].push(i as u32)));
        let mut skin = Skin { made, now, ways, pressed: Vec::new(), there: Vec::new(), faces: level.around.clone(), of, out: Default::default() };
        skin.out = [&skin.made, &skin.now].map(|at| skin.facing(at));
        Some(skin)
    }
}

impl Skin {
    /// `way`: how far each place of the mesh was moved when the clothes were read. ogc-cloth lays them on that skin.
    pub fn pressed(mut self, level: &Level, way: &[V]) -> Skin {
        if way.len() == level.places.len() && way.iter().any(|w| *w != [0.0; 3]) {
            let bits = |p: V| p.map(f32::to_bits);
            let of: HashMap<[u32; 3], V> = level.places.iter().zip(way).map(|((p, _), w)| (bits(*p), *w)).collect();
            self.pressed = self.made.iter().map(|p| of.get(&bits(*p)).copied().unwrap_or_default()).collect();
            self.there = self.made.iter().zip(&self.pressed).zip(&self.ways).map(|((p, w), own)| own.point(sum(*p, *w, 1.0))).collect();
            self.out[1] = self.facing(&self.there);
        }
        self
    }

    fn facing(&self, at: &[V]) -> Vec<V> {
        let mut out = vec![[0.0f32; 3]; at.len()];
        for f in &self.faces {
            let [a, b, c] = f.map(|i| at[i as usize]);
            let n = cross(sum(b, a, -1.0), sum(c, a, -1.0));
            f.iter().for_each(|&i| out[i as usize] = sum(out[i as usize], n, 1.0));
        }
        out.iter().map(|n| unit(*n)).collect()
    }

    /// A point of the cloth as it is seen, taken back: over the same spot of the same face of her skin as made, as far off
    /// it. Averages of the places around it are up to a centimetre off where breasts of another size bend the skin.
    /// `p`: the point in the mesh, which says on which breast it lies.
    fn under(&self, p: V, now: V) -> Option<V> {
        let there = if self.there.is_empty() { &self.now } else { &self.there };
        let far_off: Vec<f32> = self.made.iter().map(|q| far(*q, p)).collect();
        let least = far_off.iter().copied().fold(f32::MAX, f32::min).sqrt();
        if least > AROUND {
            return None;
        }
        let reach = NEAR.max(least + MORE).powi(2);
        let across = |q: V| p[0].abs() > MIDDLE && q[0] * p[0].signum() < -MIDDLE * 0.5;
        let mut near: Vec<(f32, u32)> = far_off.iter().enumerate().filter(|(i, d)| **d < reach && !across(self.made[*i]))
            .map(|(i, _)| (far(there[i], now), i as u32)).collect();
        let n = CORNERS.min(near.len());
        if n == 0 {
            return None;
        }
        near.select_nth_unstable_by(n - 1, |a, b| a.0.total_cmp(&b.0));
        let mut faces: Vec<u32> = near[..n].iter().flat_map(|c| &self.of[c.1 as usize]).copied().collect();
        faces.sort_unstable();
        faces.dedup();
        let mixed = |of: &[V], f: [u32; 3], by: V| (0..3).fold([0.0; 3], |a, k| sum(a, of[f[k] as usize], by[k]));
        let (_, f, by) = faces.iter().map(|&f| {
            let f = self.faces[f as usize];
            let by = nearest_on(f.map(|i| there[i as usize]), now);
            (far(mixed(there, f, by), now), f, by)
        }).min_by(|a, b| a.0.total_cmp(&b.0))?;
        let high = dot(sum(now, mixed(there, f, by), -1.0), unit(mixed(&self.out[1], f, by)));
        // A breast twice as large carries it twice as high.
        let large: f32 = (0..3).map(|k| by[k] * self.ways[f[k] as usize].large()).sum();
        Some(sum(mixed(&self.made, f, by), unit(mixed(&self.out[0], f, by)), high / large.max(0.2)))
    }
}

/// Two points side by side hang on bones of quite different size, so a smooth bulge of the mesh would show wrinkles. This
/// takes the way each place should be seen to go, smooth from one to the next, to its way in the mesh.
pub fn bends(level: &Level, ways: &Ways) -> Option<Vec<[V; 3]>> {
    let own = level.holds.as_ref()?.iter().map(|h| ways.of(h)).collect::<Option<Vec<_>>>()?;
    let mut even = own.clone();
    for c in 0..3 {
        for k in 0..3 {
            let mut one: Vec<f32> = own.iter().map(|p| p.0[c][k]).collect();
            level.even(&mut one, level.rounds, |_, v| v);
            even.iter_mut().zip(&one).for_each(|(p, v)| p.0[c][k] = *v);
        }
    }
    Some(own.iter().zip(&even).map(|(own, even)| {
        let as_made = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let Some(back) = own.inverse() else { return as_made };
        let bend: [V; 3] = std::array::from_fn(|c| back.way(even.0[c]));
        let off = bend.iter().zip(&as_made).map(|(a, b)| far(*a, *b)).fold(0.0, f32::max);
        if off < MOST_BEND * MOST_BEND { bend } else { as_made }
    }).collect())
}

/// Where a place of her skin is as she stands, seen upright from her ribs with the middle at 0, which way in the mesh moves
/// it to the side by one, and how far a way in the mesh takes it to the side.
pub struct Aside {
    pub at: V,
    pub to: V,
    pub by: V,
}

/// [`Aside`] for every place of a mesh.
pub fn asides(level: &Level, ways: &Ways) -> Option<Vec<Aside>> {
    let ribs = ways.0.get(&RIBS)?;
    let upright = ribs.inverse()?;
    level.holds.as_ref()?.iter().zip(&level.places).map(|(h, (p, _))| {
        let own = ways.of(h)?;
        let shown = |v: V| upright.way(own.way(v))[0];
        let to = own.inverse()?.way(ribs.way([1.0, 0.0, 0.0]));
        Some(Aside { at: upright.point(own.point(*p)), to, by: [shown([1.0, 0.0, 0.0]), shown([0.0, 1.0, 0.0]), shown([0.0, 0.0, 1.0])] })
    }).collect()
}

/// A garment where it is now. `None` when its bones are not known.
pub fn posed(mesh: &Mesh, ways: &Ways) -> Option<Vec<V>> {
    if mesh.holds.len() != mesh.points.len() {
        return None;
    }
    mesh.points.iter().zip(&mesh.holds).map(|(p, h)| Some(ways.of(h)?.point(*p))).collect()
}

/// What clothes that nothing lifts leave her: for each place of a mesh its cell's `cover` and `grows`, and the way in the
/// mesh that takes it out by one as she stands now.
pub struct Under(pub Vec<(f32, f32, V)>);

/// `bends`: of [`bends`].
pub fn under(level: &Level, ways: &Ways, bends: &[[V; 3]], worn: &[super::shape::Lies]) -> Option<Under> {
    let own = level.holds.as_ref()?.iter().map(|h| ways.of(h)).collect::<Option<Vec<_>>>()?;
    let at: Vec<V> = own.iter().zip(&level.places).map(|(w, (p, _))| w.point(*p)).collect();
    // The way her skin faces now. `whole`: by the bones alone, for places at the end of what moves.
    let whole = |i: usize| {
        let ([a, b, c, _], n) = (own[i].0, level.places[i].1);
        Place([cross(b, c), cross(c, a), cross(a, b), [0.0; 3]]).way(n)
    };
    let mut faces = vec![[0.0f32; 3]; at.len()];
    for f in level.faces().iter().filter(|f| f.iter().all(|&i| (i as usize) < level.core)) {
        let [a, b, c] = f.map(|i| at[i as usize]);
        let n = cross(sum(b, a, -1.0), sum(c, a, -1.0));
        f.iter().for_each(|&i| faces[i as usize] = sum(faces[i as usize], n, 1.0));
    }
    let unit = |v: V| v.map(|c| c / dot(v, v).sqrt().max(1e-12));
    let round: f32 = (0..at.len()).map(|i| dot(unit(faces[i]), unit(whole(i)))).sum();
    let faces: Vec<V> = (0..at.len()).map(|i| {
        let (n, whole) = (unit(faces[i].map(|v| v * round.signum())), unit(whole(i)));
        if dot(n, whole) > 0.3 { n } else { whole }
    }).collect();
    let mut even = faces.clone();
    for k in 0..3 {
        let mut one: Vec<f32> = faces.iter().map(|n| n[k]).collect();
        level.even(&mut one, level.rounds, |_, v| v);
        even.iter_mut().zip(&one).for_each(|(n, v)| n[k] = *v);
    }
    let skin: Vec<(V, V)> = at.into_iter().zip(even.into_iter().map(unit)).collect();
    let worn: Vec<super::shape::Worn> = worn.iter().map(|w| super::shape::Worn::new(w, &skin)).collect();
    Some(Under(skin.iter().enumerate().map(|(i, &(p, n))| {
        let out = level.outs()[i];
        let made: V = bends.get(i).map_or(out, |b| std::array::from_fn(|k| (0..3).map(|c| b[c][k] * out[c]).sum()));
        let cover = worn.iter().filter_map(|w| w.outmost(p, n)).fold(f32::MAX, f32::min);
        (cover, dot(own[i].way(made), n), own[i].inverse().map_or([0.0; 3], |b| b.way(n)))
    }).collect()))
}

/// The garment as it sits on her, taken back over her skin as made. `None` when its bones are not known.
pub fn sits(mesh: &Mesh, ways: &Ways, skin: &Skin) -> Option<Mesh> {
    if mesh.holds.len() != mesh.points.len() || skin.made.is_empty() {
        return None;
    }
    let mut near: Vec<(f32, u32)> = Vec::new();
    let back = mesh.points.iter().zip(&mesh.holds).map(|(&p, hold)| {
        let made: Vec<f32> = skin.made.iter().map(|q| far(*q, p)).collect();
        let least = made.iter().copied().fold(f32::MAX, f32::min).sqrt();
        if least > AROUND {
            return Some(p);
        }
        let now = ways.of(hold)?.point(p);
        let reach = NEAR.max(least + MORE).powi(2);
        near.clear();
        near.extend(made.iter().zip(&skin.now).enumerate().filter(|(_, (d, _))| **d < reach).map(|(i, (_, q))| (far(*q, now), i as u32)));
        let n = PLACES.min(near.len());
        near.select_nth_unstable_by(n - 1, |a, b| a.0.total_cmp(&b.0));
        let (mut way, mut all) = (Place::NONE, 0.0);
        for (d, i) in &near[..n] {
            let share = 1.0 / (d + SOFT * SOFT);
            way.add(&skin.ways[*i as usize], share);
            all += share;
        }
        let back = Place(way.0.map(|c| c.map(|v| v / all))).inverse()?.point(now);
        Some(if far(back, p) < MOST * MOST { back } else { p })
    }).collect::<Option<Vec<V>>>()?;
    // The cloth one sees lies on her skin as a top has pressed it.
    let own = if mesh.own_holds.len() == mesh.lifted.len() { &mesh.own_holds } else { &mesh.holds };
    let lifted = mesh.lifted.iter().zip(own).map(|(&p, hold)| {
        let now = ways.of(hold)?.point(p);
        Some(skin.under(p, now).filter(|back| far(*back, p) < MOST_LIFTED * MOST_LIFTED).unwrap_or(p))
    }).collect::<Option<Vec<V>>>()?;
    Some(Mesh { lifted, ..mesh.sits(back) })
}
