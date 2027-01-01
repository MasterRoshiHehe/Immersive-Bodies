//! Her own hands push her breasts.
//!
//! The idea is the "collision proxy" of soft-body tools (GuunEngine's jiggle setup, for one): the soft part rides on
//! its spring, and the things that can touch it are capsules along bones. The soft part here is its own skin: the 65
//! points of each breast and 47 of each butt cheek of Lucia's body mesh, skinned to the bones exactly as the game does
//! it (`soft_points.rs`), so the shape follows every slider, the size under clothes and the pose. Each point stands for
//! the skin around it as a small disc that faces out. Each hand is 19 capsules (palm, thumb, four fingers) and a
//! forearm, placed from her hand bones as the game posed them. Only the soft part moves; the hands go where the
//! animation puts them.
//!
//! The first build used one sphere sized from the breast bones. Breast sliders scale those bones by 1.8 and more,
//! which made the sphere three times too big and put her arms inside it all the time; the skin points do not guess.
//!
//! Everything is in the skeleton's own space, so walking or driving gives a hand no speed of its own.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::bones::{Quat, joaat32};
use crate::rva::Vec3;
use crate::top_press::data::{LEFT as MADE_LEFT, RIGHT as MADE_RIGHT, TO_PARENT_L, TO_PARENT_R};
use crate::soft_points::{
    LEFT_BREAST, LEFT_BREAST_DISK, LEFT_BUTT, LEFT_BUTT_DISK, RIGHT_BREAST, RIGHT_BREAST_DISK, RIGHT_BUTT,
    RIGHT_BUTT_DISK, SKIN_BONES, SkinPoint,
};

/// Bones of one hand, in this order. `SIDE` has the left hand first, then the right.
const HAND_BONES: [&str; 21] = [
    "Forearm", "Hand", "Finger00", "Finger01", "Finger02", "Finger10", "Finger11", "Finger12", "Finger13",
    "Finger20", "Finger21", "Finger22", "Finger23", "Finger30", "Finger31", "Finger32", "Finger33", "Finger40",
    "Finger41", "Finger42", "Finger43",
];
pub(crate) const PER_SIDE: usize = HAND_BONES.len();

const fn side_tags(left: bool) -> [u32; PER_SIDE] {
    // `joaat32` is const, but building "SKEL_L_" + name in a const fn is not, so the names are spelled out.
    let l = [
        joaat32("SKEL_L_Forearm"), joaat32("SKEL_L_Hand"), joaat32("SKEL_L_Finger00"), joaat32("SKEL_L_Finger01"),
        joaat32("SKEL_L_Finger02"), joaat32("SKEL_L_Finger10"), joaat32("SKEL_L_Finger11"), joaat32("SKEL_L_Finger12"),
        joaat32("SKEL_L_Finger13"), joaat32("SKEL_L_Finger20"), joaat32("SKEL_L_Finger21"), joaat32("SKEL_L_Finger22"),
        joaat32("SKEL_L_Finger23"), joaat32("SKEL_L_Finger30"), joaat32("SKEL_L_Finger31"), joaat32("SKEL_L_Finger32"),
        joaat32("SKEL_L_Finger33"), joaat32("SKEL_L_Finger40"), joaat32("SKEL_L_Finger41"), joaat32("SKEL_L_Finger42"),
        joaat32("SKEL_L_Finger43"),
    ];
    let r = [
        joaat32("SKEL_R_Forearm"), joaat32("SKEL_R_Hand"), joaat32("SKEL_R_Finger00"), joaat32("SKEL_R_Finger01"),
        joaat32("SKEL_R_Finger02"), joaat32("SKEL_R_Finger10"), joaat32("SKEL_R_Finger11"), joaat32("SKEL_R_Finger12"),
        joaat32("SKEL_R_Finger13"), joaat32("SKEL_R_Finger20"), joaat32("SKEL_R_Finger21"), joaat32("SKEL_R_Finger22"),
        joaat32("SKEL_R_Finger23"), joaat32("SKEL_R_Finger30"), joaat32("SKEL_R_Finger31"), joaat32("SKEL_R_Finger32"),
        joaat32("SKEL_R_Finger33"), joaat32("SKEL_R_Finger40"), joaat32("SKEL_R_Finger41"), joaat32("SKEL_R_Finger42"),
        joaat32("SKEL_R_Finger43"),
    ];
    if left { l } else { r }
}

/// Left hand's bones, then the right hand's.
pub(crate) const HAND_TAGS: [[u32; PER_SIDE]; 2] = [side_tags(true), side_tags(false)];

/// The skin of each spring of `jiggle.rs` (left breast, right breast, left butt, right butt) and how far around
/// each point it reaches.
pub(crate) type Soft = (&'static [SkinPoint], &'static [f32]);
pub(crate) const SOFT: [Soft; 4] = [
    (&LEFT_BREAST, &LEFT_BREAST_DISK),
    (&RIGHT_BREAST, &RIGHT_BREAST_DISK),
    (&LEFT_BUTT, &LEFT_BUTT_DISK),
    (&RIGHT_BUTT, &RIGHT_BUTT_DISK),
];
pub(crate) const MAX_POINTS: usize = 200;

const fn skin_tags() -> [u32; SKIN_BONES.len()] {
    let mut out = [0; SKIN_BONES.len()];
    let mut i = 0;
    while i < out.len() {
        out[i] = joaat32(SKIN_BONES[i]);
        i += 1;
    }
    out
}
/// `SKIN_BONES` by tag.
pub(crate) const SKIN_TAGS: [u32; SKIN_BONES.len()] = skin_tags();

/// A capsule that is behind the skin by more than this is on the other side, not in it.
const BEHIND: f32 = 0.06;
/// Skin points that swing less than this share with the spring are not soft enough to push.
const MIN_FOLLOW: f32 = 0.3;

/// How far Top Press moved her skin at each breast point (left 65, then right 65; model axes as made, metres, `f32`
/// bits). Written when Top Press writes her mesh, read for every pose without a lock.
static TOP_WAYS: [[AtomicU32; 3]; 2 * BREAST_POINTS] = [const { [const { AtomicU32::new(0) }; 3] }; 2 * BREAST_POINTS];
const BREAST_POINTS: usize = 65;
/// The mesh place nearest to each breast point, for the mesh it was found in (its number of places and first place).
static NEAREST: Mutex<Option<(usize, [f32; 3], Vec<Option<usize>>)>> = Mutex::new(None);
/// A mesh place further than this from a breast point is not its skin.
const NEAR_PLACE: f32 = 0.03;
/// Most a top moves the skin (Top Press shows 64 mm at most).
const MOST_TOP_WAY: f32 = 0.1;

/// Top Press wrote her mesh: `places` as made and how far each was moved (empty: nothing moved any more). The breast
/// points take the way of the place they lie on, so her hands meet the skin where it is shown.
pub(crate) fn top_ways(places: &[([f32; 3], [f32; 3])], way: &[[f32; 3]]) {
    crate::breast_meet::top_ways(places, way);
    let ways = nearest_ways(places, way);
    for (cell, w) in TOP_WAYS.iter().zip(ways) {
        for (c, x) in cell.iter().zip(w) {
            c.store(x.to_bits(), Ordering::Relaxed);
        }
    }
}

/// The way of the place each breast point lies on (none for a point with no place near it).
fn nearest_ways(places: &[([f32; 3], [f32; 3])], way: &[[f32; 3]]) -> [[f32; 3]; 2 * BREAST_POINTS] {
    let mut ways = [[0.0f32; 3]; 2 * BREAST_POINTS];
    if !places.is_empty() && way.len() == places.len() {
        let mut near = NEAREST.lock().unwrap_or_else(|e| e.into_inner());
        let key = (places.len(), places[0].0);
        if near.as_ref().is_none_or(|n| (n.0, n.1) != key) {
            let made = MADE_LEFT.iter().chain(MADE_RIGHT.iter());
            let found = made
                .map(|m| {
                    let d2 = |p: &[f32; 3]| (0..3).map(|k| (p[k] - m.0[k]).powi(2)).sum::<f32>();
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
    ways
}

#[cfg(test)]
thread_local! {
    /// Tests run side by side: one test's ways stay on its own thread.
    static TEST_WAYS: std::cell::Cell<Option<[[f32; 3]; 2 * BREAST_POINTS]>> = const { std::cell::Cell::new(None) };
}

/// Top Press's way at point `k` of breast `side` (0 left, 1 right), in the axes of the breast bone's parent.
fn top_way(side: usize, k: usize) -> Vec3 {
    let Some(cell) = TOP_WAYS.get(side * BREAST_POINTS + k) else { return Vec3::ZERO };
    let w = cell.each_ref().map(|c| f32::from_bits(c.load(Ordering::Relaxed)));
    #[cfg(test)]
    let w = TEST_WAYS.with(|t| t.get()).map_or(w, |t| t[side * BREAST_POINTS + k]);
    if w == [0.0; 3] {
        return Vec3::ZERO;
    }
    let to = if side == 0 { &TO_PARENT_L } else { &TO_PARENT_R };
    let dot = |r: &[f32; 3]| r[0] * w[0] + r[1] * w[1] + r[2] * w[2];
    Vec3::new(dot(&to[0]), dot(&to[1]), dot(&to[2]))
}

/// Turn, place and size of a bone in the skeleton's own space.
pub(crate) type BoneAt = (Quat, Vec3, [f32; 3]);

/// A bone ready for skinning: turn times size (columns), the same for normals (turn over size), place, mean size.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    m: [Vec3; 3],
    nm: [Vec3; 3],
    t: Vec3,
    size: f32,
}

impl Frame {
    pub(crate) fn new((q, t, s): BoneAt) -> Self {
        let axis = |v: Vec3| q.rotate_vec(v);
        let cols = [axis(Vec3::new(1.0, 0.0, 0.0)), axis(Vec3::new(0.0, 1.0, 0.0)), axis(Vec3::new(0.0, 0.0, 1.0))];
        // A normal goes through a size change the other way round.
        let div = |s: f32| if s.abs() > 1e-4 { 1.0 / s } else { 0.0 };
        Self {
            m: [cols[0].scale(s[0]), cols[1].scale(s[1]), cols[2].scale(s[2])],
            nm: [cols[0].scale(div(s[0])), cols[1].scale(div(s[1])), cols[2].scale(div(s[2]))],
            t,
            size: (s[0].abs() + s[1].abs() + s[2].abs()) / 3.0,
        }
    }
}

impl Frame {
    /// Where a place in the bone's own space is.
    pub(crate) fn point(&self, at: [f32; 3]) -> Vec3 {
        self.t.add(mat(&self.m, at))
    }
}

fn mat(m: &[Vec3; 3], v: [f32; 3]) -> Vec3 {
    m[0].scale(v[0]).add(m[1].scale(v[1])).add(m[2].scale(v[2]))
}

/// Where a point of the skin is and which way it faces as the bones are now, how much the bones under it are
/// scaled, and the share of it that `soft` bones hold (the share that swings). `None` when the bones that hold most
/// of it are not known.
pub(crate) fn skin(
    point: &SkinPoint,
    bone: impl Fn(u8) -> Option<Frame>,
    soft: impl Fn(u8) -> bool,
) -> Option<(Vec3, Vec3, f32, f32)> {
    let (mut p, mut n, mut size, mut known, mut swings) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0, 0.0);
    for &(b, w, at, face) in point {
        if !(w > 0.0) {
            continue;
        }
        let Some(f) = bone(b) else { continue };
        p = p.add(f.t.add(mat(&f.m, at)).scale(w));
        n = n.add(mat(&f.nm, face).scale(w));
        size += w * f.size;
        known += w;
        if soft(b) {
            swings += w;
        }
    }
    if known < 0.7 || n.len() < 1e-6 {
        return None;
    }
    let p = p.scale(1.0 / known);
    (p.x.is_finite() && p.y.is_finite() && p.z.is_finite()).then(|| (p, n.normalize(), size / known, swings / known))
}

/// A soft part's skin for one pose, measured from its spring bone.
pub(crate) struct Surface {
    pub(crate) rel: [Vec3; MAX_POINTS],
    pub(crate) face: [Vec3; MAX_POINTS],
    pub(crate) disk: [f32; MAX_POINTS],
    /// Share of each point that moves with the spring bone: 1 on the breast itself, 0 on the ribs.
    pub(crate) follow: [f32; MAX_POINTS],
    pub(crate) n: usize,
    /// Middle of the points and how far the farthest one (with its disc) is from it.
    pub(crate) mid: Vec3,
    pub(crate) reach: f32,
    /// Share of a press that its flesh takes, so that it is not moved by it too (soft tissue, `top_press::skin::soft`).
    pub(crate) gives: f32,
}

impl Surface {
    /// The skin of `soft` around the spring bone at `bone_at`; `moves` tells the bones that swing with the spring
    /// (the spring bone and what hangs from it). `None` when fewer than half of its points are known.
    /// `top`: for a breast, the turn of its spring bone's parent and which breast; its skin then lies where Top Press
    /// put it.
    pub(crate) fn new(
        soft: Soft,
        bone_at: Vec3,
        bone: impl Fn(u8) -> Option<Frame>,
        moves: impl Fn(u8) -> bool,
        top: Option<(Quat, usize)>,
    ) -> Option<Self> {
        let mut s = Self {
            rel: [Vec3::ZERO; MAX_POINTS],
            face: [Vec3::ZERO; MAX_POINTS],
            disk: [0.0; MAX_POINTS],
            follow: [0.0; MAX_POINTS],
            n: 0,
            mid: Vec3::ZERO,
            reach: 0.0,
            gives: 0.0,
        };
        for (k, (point, &disk)) in soft.0.iter().zip(soft.1).take(MAX_POINTS).enumerate() {
            let Some((p, face, size, follow)) = skin(point, &bone, &moves) else { continue };
            // The mesh was moved as made; the bones carry that way along, at their size.
            let p = match top.map(|(pq, side)| (pq, top_way(side, k))) {
                Some((pq, w)) if w.len() > 0.0 => p.add(pq.rotate_vec(w).scale(size.clamp(0.5, 3.0))),
                _ => p,
            };
            s.rel[s.n] = p.sub(bone_at);
            s.face[s.n] = face;
            s.follow[s.n] = follow;
            // Skin stretched by the sliders: the points stand further apart.
            s.disk[s.n] = disk * size.clamp(1.0, 3.0);
            s.n += 1;
        }
        if s.n * 2 < soft.0.len() || s.n == 0 {
            return None;
        }
        s.mid = s.rel[..s.n].iter().fold(Vec3::ZERO, |a, p| a.add(*p)).scale(1.0 / s.n as f32);
        s.reach = (0..s.n).map(|i| s.rel[i].dist(s.mid) + s.disk[i]).fold(0.0, f32::max);
        // Points far from the rest are a broken pose, not a body.
        (s.reach < 0.5).then_some(s)
    }

    /// `cap` at `ends`: her own hands by the skin's facing (`touch`), somebody's body by the distance from its middle.
    pub(crate) fn meets(&self, at: Vec3, off: Vec3, cap: &Capsule, ends: [Vec3; 2]) -> Option<(Vec3, f32, f32)> {
        if (cap.id as usize) < CAPSULES {
            return self.touch(at, off, ends, cap.r);
        }
        self.touch_solid(at, off, ends, cap.r)
    }

    /// As `touch`, for a part far wider than the skin's points stand apart (a chest, a thigh): `touch` looks for the
    /// part's middle line straight out from a point and would fall between them. The way out leads from that line.
    fn touch_solid(&self, at: Vec3, off: Vec3, ends: [Vec3; 2], r: f32) -> Option<(Vec3, f32, f32)> {
        let [a, b] = ends;
        let (c, _) = closest(at.add(off).add(self.mid), a, b);
        if c.dist(at.add(off).add(self.mid)) > self.reach + r {
            return None;
        }
        let mut best: Option<(Vec3, f32, f32)> = None;
        for i in 0..self.n {
            let follow = self.follow[i];
            if follow < MIN_FOLLOW {
                continue;
            }
            let p = at.add(self.rel[i]).add(off.scale(follow));
            let (c, t) = closest(p, a, b);
            let v = c.sub(p);
            let d = v.len();
            // The line behind the skin is a part that came through her: it is not pushed further in.
            if d >= r || d < 1e-4 || v.dot(self.face[i]) <= 0.0 {
                continue;
            }
            let need = (r - d) / follow;
            if best.is_none_or(|b| need > b.1) {
                best = Some((v.scale(-1.0 / d), need, t));
            }
        }
        if self.gives > 0.0 {
            return best.map(|(n, need, t)| (n, need * (1.0 - self.gives), t)).filter(|_| self.gives < 0.98);
        }
        best
    }

    /// How far the capsule `ends`/`r` is in the skin while the spring bone is at `at` and has swung `off`: the way
    /// the swing must go to get the skin out (away from the hand), how far it must go, and where along the capsule.
    /// The point that needs the most counts. Skin that hardly swings (ribs, thighs) is not pushed: a hand there does
    /// not move the breast or the butt.
    pub(crate) fn touch(&self, at: Vec3, off: Vec3, ends: [Vec3; 2], r: f32) -> Option<(Vec3, f32, f32)> {
        let [a, b] = ends;
        let ab = b.sub(a);
        let len2 = ab.dot(ab);
        let inv = if len2 > 1e-12 { 1.0 / len2 } else { 0.0 };
        // Nowhere near this skin: done before any point.
        let (c, _) = closest(at.add(off).add(self.mid), a, b);
        let far = self.reach + r + off.len();
        if c.dist(at.add(off).add(self.mid)) > far {
            return None;
        }
        let mut best: Option<(Vec3, f32, f32)> = None;
        for i in 0..self.n {
            let follow = self.follow[i];
            if follow < MIN_FOLLOW {
                continue;
            }
            let p = at.add(self.rel[i]).add(off.scale(follow));
            let n = self.face[i];
            let t = (p.sub(a).dot(ab) * inv).clamp(0.0, 1.0);
            let v = a.add(ab.scale(t)).sub(p);
            let along = v.dot(n);
            if along < -BEHIND || along > r {
                continue;
            }
            let disk = self.disk[i];
            if v.dot(v) - along * along > disk * disk {
                continue;
            }
            let need = (r - along) / follow;
            if best.is_none_or(|b| need > b.1) {
                best = Some((n.scale(-1.0), need, t));
            }
        }
        if self.gives > 0.0 {
            return best.map(|(n, need, t)| (n, need * (1.0 - self.gives), t)).filter(|_| self.gives < 0.98);
        }
        best
    }
}

/// One end of a capsule: a bone, or a point past bone `b` along `a -> b` (finger tips have no bone of their own).
#[derive(Clone, Copy, Debug)]
pub(crate) enum End {
    Bone(u8),
    Past(u8, u8, f32),
}

/// A capsule of one hand: two ends, radius in metres, and whether it is the forearm.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Piece {
    pub(crate) a: End,
    pub(crate) b: End,
    pub(crate) r: f32,
    pub(crate) forearm: bool,
    pub(crate) name: &'static str,
}

const fn bone(i: u8) -> End {
    End::Bone(i)
}

const fn piece(a: End, b: End, r: f32, name: &'static str) -> Piece {
    Piece { a, b, r, forearm: false, name }
}

/// Radii measured on her hand and arm mesh: fingers 9 to 10 mm, thumb 11, palm 14 (half its thickness), forearm 30.
/// The tips reach as far past the last joint as the mesh does (about one joint's length, the cap included).
pub(crate) const PIECES: [Piece; 20] = [
    Piece { a: bone(0), b: bone(1), r: 0.030, forearm: true, name: "forearm" },
    // Palm: one capsule along each bone from the wrist to a knuckle.
    piece(bone(5), bone(6), 0.014, "palm (index)"),
    piece(bone(9), bone(10), 0.014, "palm (middle)"),
    piece(bone(13), bone(14), 0.014, "palm (ring)"),
    piece(bone(17), bone(18), 0.014, "palm (little)"),
    // Thumb.
    piece(bone(2), bone(3), 0.013, "thumb base"),
    piece(bone(3), bone(4), 0.011, "thumb"),
    piece(bone(4), End::Past(3, 4, 0.8), 0.010, "thumb tip"),
    // Fingers, index to little.
    piece(bone(6), bone(7), 0.0095, "index finger"),
    piece(bone(7), bone(8), 0.009, "index finger"),
    piece(bone(8), End::Past(7, 8, 0.7), 0.008, "index tip"),
    piece(bone(10), bone(11), 0.0095, "middle finger"),
    piece(bone(11), bone(12), 0.009, "middle finger"),
    piece(bone(12), End::Past(11, 12, 0.7), 0.008, "middle tip"),
    piece(bone(14), bone(15), 0.0095, "ring finger"),
    piece(bone(15), bone(16), 0.009, "ring finger"),
    piece(bone(16), End::Past(15, 16, 0.7), 0.008, "ring tip"),
    piece(bone(18), bone(19), 0.009, "little finger"),
    piece(bone(19), bone(20), 0.0085, "little finger"),
    piece(bone(20), End::Past(19, 20, 0.7), 0.0075, "little tip"),
];
pub(crate) const PER_SIDE_PIECES: usize = PIECES.len();
pub(crate) const CAPSULES: usize = PIECES.len() * 2;

impl End {
    pub(crate) fn at(self, bones: &[Option<Vec3>; PER_SIDE]) -> Option<Vec3> {
        match self {
            End::Bone(i) => bones[i as usize],
            End::Past(a, b, k) => {
                let (a, b) = (bones[a as usize]?, bones[b as usize]?);
                Some(b.add(b.sub(a).scale(k)))
            }
        }
    }
}

/// A capsule where it was at the last pose and where it is now, so that it can be swept through a frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Capsule {
    pub(crate) was: [Vec3; 2],
    pub(crate) now: [Vec3; 2],
    pub(crate) r: f32,
    /// `side * PIECES.len() + piece`, below 64.
    pub(crate) id: u8,
}

/// "right hand's index tip" for a capsule id.
pub(crate) fn capsule_name(id: u8) -> String {
    if id as usize >= CAPSULES {
        return crate::others::part_name(id);
    }
    let (side, k) = (id as usize / PIECES.len(), id as usize % PIECES.len());
    format!("{} {}", if side == 0 { "left" } else { "right" }, PIECES.get(k).map_or("?", |p| p.name))
}

impl Capsule {
    /// Its ends `u` of the way through the frame (0 = last pose, 1 = this one).
    pub(crate) fn at(&self, u: f32) -> [Vec3; 2] {
        let l = |w: Vec3, n: Vec3| w.add(n.sub(w).scale(u));
        [l(self.was[0], self.now[0]), l(self.was[1], self.now[1])]
    }

    /// Speed of the point `t` along it (0 = first end), in metres a second.
    pub(crate) fn speed(&self, t: f32, dt: f32) -> Vec3 {
        if dt <= 0.0 {
            return Vec3::ZERO;
        }
        let va = self.now[0].sub(self.was[0]);
        let vb = self.now[1].sub(self.was[1]);
        va.add(vb.sub(va).scale(t)).scale(1.0 / dt)
    }

    /// Smallest sphere around it during the whole frame: a quick test before the exact one.
    pub(crate) fn bounds(&self) -> (Vec3, f32) {
        let pts = [self.was[0], self.was[1], self.now[0], self.now[1]];
        let c = pts.iter().fold(Vec3::ZERO, |s, p| s.add(*p)).scale(0.25);
        let r = pts.iter().map(|p| p.dist(c)).fold(0.0f32, f32::max);
        (c, r + self.r)
    }
}

/// Closest point to `p` on the segment `a..b`, and how far along it is (0..1).
pub(crate) fn closest(p: Vec3, a: Vec3, b: Vec3) -> (Vec3, f32) {
    let ab = b.sub(a);
    let len2 = ab.dot(ab);
    let t = if len2 > 1e-12 { (p.sub(a).dot(ab) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (a.add(ab.scale(t)), t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }

    #[test]
    fn tables_hold_together() {
        let mut all: Vec<u32> = HAND_TAGS.iter().flatten().copied().collect();
        let n = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), n, "every bone once");
        assert_eq!(HAND_TAGS[0][1], crate::bones::SKEL_L_HAND_TAG);
        assert_eq!(HAND_TAGS[1][1], crate::bones::SKEL_R_HAND_TAG);
        assert_eq!(HAND_TAGS[0][0], crate::bones::SKEL_L_FOREARM_TAG);
        for (i, name) in HAND_BONES.iter().enumerate() {
            assert_eq!(HAND_TAGS[0][i], joaat32(&format!("SKEL_L_{name}")), "{name}");
            assert_eq!(HAND_TAGS[1][i], joaat32(&format!("SKEL_R_{name}")), "{name}");
        }
        let ok = |e: End| match e {
            End::Bone(i) => (i as usize) < PER_SIDE,
            End::Past(a, b, k) => (a as usize) < PER_SIDE && (b as usize) < PER_SIDE && a != b && k > 0.0,
        };
        assert!(PIECES.iter().all(|p| ok(p.a) && ok(p.b) && p.r > 0.005 && p.r < 0.05));
        assert_eq!(PIECES.iter().filter(|p| p.forearm).count(), 1);
    }

    #[test]
    fn a_swept_capsule_moves_and_has_the_speed_of_its_point() {
        let c = Capsule { was: [v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0)], now: [v(0.0, 1.0, 0.0), v(1.0, 3.0, 0.0)], r: 0.01, id: 0 };
        let mid = c.at(0.5);
        assert!((mid[0].y - 0.5).abs() < 1e-6 && (mid[1].y - 1.5).abs() < 1e-6);
        assert!((c.speed(0.5, 0.5).y - 4.0).abs() < 1e-5);
        assert_eq!(c.speed(0.5, 0.0).y, 0.0);
        let (bc, br) = c.bounds();
        for p in [c.was[0], c.was[1], c.now[0], c.now[1]] {
            assert!(p.dist(bc) + c.r <= br + 1e-6);
        }
    }

    #[test]
    fn finger_tips_reach_past_the_last_joint() {
        let mut bones = [None; PER_SIDE];
        bones[7] = Some(v(0.0, 0.0, 0.0));
        bones[8] = Some(v(0.0, 0.0, 0.027));
        let tip = End::Past(7, 8, 0.7).at(&bones).unwrap();
        assert!((tip.z - 0.0459).abs() < 1e-4);
        assert!(End::Past(11, 12, 0.7).at(&bones).is_none(), "a missing bone gives no capsule");
    }

    fn bone_from(table: &'static [([f32; 4], [f32; 3], [f32; 3])]) -> impl Fn(u8) -> Option<Frame> {
        let frames: Vec<Frame> =
            table.iter().map(|&(q, t, s)| Frame::new((Quat::from_arr(q), Vec3::new(t[0], t[1], t[2]), s))).collect();
        move |b| frames.get(b as usize).copied()
    }

    /// The bones that swing with each soft part's spring in the game's skeleton (`body.glb`).
    fn swings(k: usize) -> impl Fn(u8) -> bool {
        const NAMES: [&[&str]; 4] = [
            &["SEC_L_Full_Breast", "SEC_L_Mid_Breast", "BM_L_Bot_Breast"],
            &["SEC_R_Full_Breast", "SEC_R_Mid_Breast", "BM_R_Bot_Breast"],
            &["BM_L_Butt", "MH_L_Butt"],
            &["BM_R_Butt", "MH_R_Butt"],
        ];
        move |b| NAMES[k].contains(&SKIN_BONES[b as usize])
    }

    fn near(a: Vec3, b: [f32; 3], tol: f32) -> bool {
        a.dist(Vec3::new(b[0], b[1], b[2])) < tol
    }

    #[test]
    fn skin_points_land_where_the_mesh_is_at_rest_and_in_a_real_pose() {
        use crate::soft_points::{POSED, POSED_LEFT_FIRST, REST, REST_LEFT_FIRST, REST_LEFT_FIRST_NORMAL};
        assert_eq!(SKIN_TAGS.len(), REST.len());
        for i in 0..4 {
            let (p, n, size, _) = skin(&LEFT_BREAST[i], bone_from(&REST), swings(0)).unwrap();
            assert!(near(p, REST_LEFT_FIRST[i], 1e-4), "{i}: {p:?}");
            assert!(near(n, REST_LEFT_FIRST_NORMAL[i], 1e-3), "{i}: {n:?}");
            assert!((size - 1.0).abs() < 1e-3);
            // The user's sliders, as the game posed her in clip report 2026-12-25_19-56-22_001.
            let (p, _, size, _) = skin(&LEFT_BREAST[i], bone_from(&POSED), swings(0)).unwrap();
            assert!(near(p, POSED_LEFT_FIRST[i], 1e-4), "{i}: {p:?}");
            assert!(size > 1.0);
        }
    }

    #[test]
    fn every_soft_part_has_its_skin_and_it_is_breast_or_butt_sized() {
        use crate::soft_points::{POSED, REST};
        for (k, soft) in SOFT.iter().enumerate() {
            assert_eq!(soft.0.len(), soft.1.len());
            assert!(soft.0.len() <= MAX_POINTS);
            for p in soft.0 {
                let w: f32 = p.iter().map(|e| e.1).sum();
                assert!((w - 1.0).abs() < 1e-3 && p.iter().all(|e| (e.0 as usize) < SKIN_BONES.len()));
            }
            for (label, table) in [("rest", &REST), ("posed", &POSED)] {
                let s = Surface::new(*soft, Vec3::ZERO, bone_from(table), swings(k), None).unwrap();
                assert_eq!(s.n, soft.0.len(), "{k} {label}");
                // Most of it swings with the spring.
                let soft_points = s.follow[..s.n].iter().filter(|&&f| f >= MIN_FOLLOW).count();
                assert!(soft_points * 3 > s.n, "{k} {label}: {soft_points} of {} swing", s.n);
                // Half a breast or butt cheek: wider than a hand, far smaller than an arm's reach.
                assert!(s.reach > 0.05 && s.reach < 0.25, "{k} {label}: reach {}", s.reach);
            }
        }
    }

    #[test]
    fn top_press_points_are_the_soft_points_in_the_same_order() {
        use crate::soft_points::REST;
        for (side, (soft, made)) in [(&LEFT_BREAST, &MADE_LEFT), (&RIGHT_BREAST, &MADE_RIGHT)].into_iter().enumerate() {
            for (k, (point, m)) in soft.iter().zip(made.iter()).enumerate() {
                // REST is in body.glb's axes; Top Press's points are in the game's (glb = game x, z, -y).
                let (p, _, _, _) = skin(point, bone_from(&REST), swings(side)).unwrap();
                let game = Vec3::new(p.x, -p.z, p.y);
                assert!(near(game, m.0, 0.002), "{side} {k}: {game:?} against {:?}", m.0);
            }
        }
    }

    /// Turn of a rotation matrix given by its columns.
    fn quat_of(c: [[f32; 3]; 3]) -> Quat {
        let (m00, m11, m22) = (c[0][0], c[1][1], c[2][2]);
        let w = (1.0 + m00 + m11 + m22).max(1e-9).sqrt() * 0.5;
        let s = 0.25 / w;
        Quat::from_arr([(c[1][2] - c[2][1]) * s, (c[2][0] - c[0][2]) * s, (c[0][1] - c[1][0]) * s, w]).normalize()
    }

    #[test]
    fn her_hand_meets_the_skin_where_a_top_put_it() {
        use crate::soft_points::REST;
        // Her mesh as Top Press sees it: the left breast pressed 20 mm in, the right one bulging 20 mm out.
        let places: Vec<_> = MADE_LEFT.iter().chain(MADE_RIGHT.iter()).map(|m| (m.0, m.1)).collect();
        let way: Vec<[f32; 3]> = places.iter().enumerate().map(|(j, p)| p.1.map(|x| x * if j < BREAST_POINTS { -0.02 } else { 0.02 })).collect();
        let ways = nearest_ways(&places, &way);
        assert!(ways.iter().zip(&way).all(|(a, b)| a == b));
        // At rest the parent's axes turn back into the model's (the rows of TO_PARENT are that turn's columns), and the
        // game's axes into body.glb's, which REST is in.
        let back = |t: &[[f32; 3]; 3]| quat_of(t.map(|r| [r[0], r[2], -r[1]]));
        TEST_WAYS.with(|t| t.set(Some(ways)));
        for side in 0..2 {
            let plain = Surface::new(SOFT[side], Vec3::ZERO, bone_from(&REST), swings(side), None).unwrap();
            let pq = back(if side == 0 { &TO_PARENT_L } else { &TO_PARENT_R });
            let topped = Surface::new(SOFT[side], Vec3::ZERO, bone_from(&REST), swings(side), Some((pq, side))).unwrap();
            for i in 0..plain.n {
                let moved = topped.rel[i].sub(plain.rel[i]);
                let out = moved.dot(plain.face[i]);
                assert!((moved.len() - 0.02).abs() < 1e-3, "{side} {i}: {moved:?}");
                assert!(if side == 0 { out < -0.019 } else { out > 0.019 }, "{side} {i}: {out}");
            }
            // A finger 10 mm in front of the skin as made: in the bulge, out of the pressed skin.
            let i = (0..plain.n).filter(|&i| plain.follow[i] > 0.6).max_by(|&a, &b| plain.rel[a].dot(plain.face[a]).total_cmp(&plain.rel[b].dot(plain.face[b]))).unwrap();
            let (p, n) = (plain.rel[i], plain.face[i]);
            let across = n.cross(Vec3::new(0.0, 0.0, 1.0)).normalize().scale(0.03);
            let c = p.add(n.scale(0.009 + 0.010));
            let finger = [c.sub(across), c.add(across)];
            let z = Vec3::ZERO;
            assert!(plain.touch(z, z, finger, 0.009).is_none());
            assert_eq!(topped.touch(z, z, finger, 0.009).is_some(), side == 1, "side {side}");
        }
        TEST_WAYS.with(|t| t.set(None));
        // No top: nothing moves.
        let none = nearest_ways(&[], &[]);
        assert!(none.iter().all(|w| *w == [0.0; 3]));
    }

    #[test]
    fn a_hand_touches_the_skin_surface_not_a_guess_around_it() {
        use crate::soft_points::REST;
        let s = Surface::new(SOFT[0], Vec3::ZERO, bone_from(&REST), swings(0), None).unwrap();
        // In the game about half of each breast point swings with the spring (the rest is held by the chest).
        assert!(s.follow[..s.n].iter().all(|&f| f > 0.3 && f < 0.7));
        // The most forward point of the left breast that swings the most, and the way it faces.
        let i = (0..s.n)
            .filter(|&i| s.follow[i] > 0.6)
            .max_by(|&a, &b| s.rel[a].dot(s.face[a]).total_cmp(&s.rel[b].dot(s.face[b])))
            .unwrap();
        let (p, n) = (s.rel[i], s.face[i]);
        let side = n.cross(Vec3::new(0.0, 0.0, 1.0)).normalize().scale(0.03);
        let finger = |gap: f32| {
            let c = p.add(n.scale(0.009 + gap));
            [c.sub(side), c.add(side)]
        };
        let z = Vec3::ZERO;
        assert!(s.touch(z, z, finger(0.003), 0.009).is_none(), "3 mm in front: no touch");
        // 5 mm in: the spring must go back 5 mm / the share of the skin that swings with it, or more.
        let (push, depth, _) = s.touch(z, z, finger(-0.005), 0.009).unwrap();
        assert!(depth > 0.0045 / s.follow[i] && depth < 0.007 / MIN_FOLLOW, "{depth}");
        assert!(push.dot(n) < -0.8, "the skin goes in, away from the finger");
        // Swung back by what it needs: out of the finger.
        let back = push.scale(depth + 0.0005);
        assert!(s.touch(z, back, finger(-0.005), 0.009).is_none());
        // Far behind the skin (the other side of her body): not in it.
        assert!(s.touch(z, z, finger(-0.2), 0.009).is_none());
        // A finger on skin that does not swing (ribs, a thigh) pushes nothing: the same point, held by other bones.
        let ribs = Surface { follow: [0.1; MAX_POINTS], ..s };
        assert!(ribs.touch(z, z, finger(-0.005), 0.009).is_none());
    }

    /// Cost of one pose with both hands on her breasts (run with --ignored; timing, not a check).
    #[test]
    fn soft_tissue_takes_its_share_of_a_press() {
        let z = Vec3::ZERO;
        let mut s = Surface::new(SOFT[0], z, bone_from(&crate::soft_points::REST), swings(0), None).unwrap();
        let k = (0..s.n).max_by(|a, b| s.follow[*a].total_cmp(&s.follow[*b])).unwrap();
        let finger = |deep: f32| { let c = s.rel[k].add(s.face[k].scale(0.009 - deep)); [c, c] };
        let [light, deep] = [finger(0.004), finger(0.040)];
        let plain = [light, deep].map(|e| s.touch(z, z, e, 0.009).unwrap().1);
        s.gives = 0.4;
        let soft = [light, deep].map(|e| s.touch(z, z, e, 0.009).unwrap().1);
        assert!((soft[0] - 0.6 * plain[0]).abs() < 1e-6 && (soft[1] - 0.6 * plain[1]).abs() < 1e-6, "{plain:?} {soft:?}");
        s.gives = 1.0;
        assert!(s.touch(z, z, deep, 0.009).is_none(), "two things that push one breast would push it twice");
    }

    #[test]
    fn a_wide_body_part_is_felt_wherever_it_comes_from() {
        use crate::soft_points::POSED;
        let posed = bone_from(&POSED);
        let table: Vec<bool> = (0..SKIN_BONES.len() as u8).map(swings(0)).collect();
        let s = Surface::new(SOFT[0], Vec3::ZERO, &posed, move |b: u8| table[b as usize], None).unwrap();
        let moving: Vec<usize> = (0..s.n).filter(|&k| s.follow[k] >= MIN_FOLLOW).collect();
        // A chest-wide part, its surface 2 cm into the breast's outermost point along each moving point's facing.
        for &i in &moving {
            let way = s.face[i];
            let outer = *moving.iter().max_by(|&&a, &&b| s.rel[a].dot(way).total_cmp(&s.rel[b].dot(way))).unwrap();
            let middle = s.rel[outer].add(way.scale(0.10));
            let side = way.cross(Vec3::new(0.3, 0.5, 0.8));
            let side = side.scale(0.2 / side.len());
            let ends = [middle.sub(side), middle.add(side)];
            let cap = Capsule { was: ends, now: ends, r: 0.12, id: CAPSULES as u8 };
            let (n, need, _) = s.meets(Vec3::ZERO, Vec3::ZERO, &cap, ends).expect("felt");
            assert!(need >= 0.019 && n.dot(way) < 0.0, "{i}: {need} {}", n.dot(way));
        }
    }

    #[test]
    #[ignore]
    fn timing_of_a_pose_with_hands_on_the_skin() {
        use crate::soft_points::POSED;
        let posed = bone_from(&POSED);
        let swings = |k: usize| {
            let table: Vec<bool> = (0..SKIN_BONES.len() as u8).map(swings(k)).collect();
            move |b: u8| table[b as usize]
        };
        let s0 = Surface::new(SOFT[0], Vec3::ZERO, &posed, swings(0), None).unwrap();
        let i = (0..s0.n).max_by(|&a, &b| s0.rel[a].dot(s0.face[a]).total_cmp(&s0.rel[b].dot(s0.face[b]))).unwrap();
        let c = s0.rel[i].add(s0.face[i].scale(0.005));
        let cap = Capsule { was: [c, c.add(Vec3::new(0.03, 0.0, 0.0))], now: [c, c.add(Vec3::new(0.03, 0.0, 0.0))], r: 0.009, id: 0 };
        let runs = 2000;
        let start = std::time::Instant::now();
        let mut hits = 0;
        for _ in 0..runs {
            // Every soft part measured (both hands close to all four), then 4 spring steps x 20 hand pieces on each breast.
            for k in 0..4 {
                let s = Surface::new(SOFT[k], Vec3::ZERO, &posed, swings(k), None).unwrap();
                if k < 2 {
                    for step in 0..4 {
                        for _ in 0..20 {
                            hits += s.touch(Vec3::ZERO, Vec3::new(0.0, 0.0, step as f32 * 1e-4), cap.at(0.5), cap.r).is_some() as u32;
                        }
                    }
                }
            }
        }
        let us = start.elapsed().as_secs_f64() * 1e6 / runs as f64;
        println!("TIMING one pose, hands on both breasts: {us:.1} us ({hits} touches)");
        let start = std::time::Instant::now();
        for _ in 0..runs {
            for k in 0..4 {
                std::hint::black_box(Surface::new(SOFT[k], Vec3::ZERO, &posed, swings(k), None).unwrap());
            }
        }
        println!("TIMING  of it measuring the skin: {:.1} us", start.elapsed().as_secs_f64() * 1e6 / runs as f64);
    }
}
