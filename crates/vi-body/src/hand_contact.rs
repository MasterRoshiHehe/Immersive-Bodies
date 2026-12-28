//! Her own hands push her breasts.
//!
//! The idea is the "collision proxy" of soft-body tools (GuunEngine's jiggle setup, for one): the soft part is a
//! simple shape that rides on its spring, and the things that can touch it are capsules along bones. Here each breast
//! is a sphere fitted to Lucia's body mesh, placed from her own breast bones so that it follows the bone sliders and
//! the size under clothes. Each hand is 19 capsules (palm, thumb, four fingers) and a forearm, placed from her
//! hand bones as the game posed them. Only the breast moves; the hands go where the animation puts them.
//!
//! Everything is in the skeleton's own space, so walking or driving gives a hand no speed of its own.

use crate::bones::joaat32;
use crate::rva::Vec3;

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

/// The middle and lower breast bones hang from `SEC_*_Full_Breast` and give the sphere its size and place.
pub(crate) const SHAPE_TAGS: [[u32; 2]; 2] = [
    [joaat32("SEC_L_Mid_Breast"), joaat32("BM_L_Bot_Breast")],
    [joaat32("SEC_R_Mid_Breast"), joaat32("BM_R_Bot_Breast")],
];

/// Sphere through the front of Lucia's breast, fitted to her body mesh (both sides, front points, 90% within 2.2 mm):
/// centre = full + ALONG_MID * (mid - full) + ALONG_BOT * (bot - full), radius = RADIUS_PER_MID * |mid - full|.
pub(crate) const ALONG_MID: f32 = -0.046;
pub(crate) const ALONG_BOT: f32 = 0.153;
pub(crate) const RADIUS_PER_MID: f32 = 0.96;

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
}

const fn bone(i: u8) -> End {
    End::Bone(i)
}

const fn piece(a: End, b: End, r: f32) -> Piece {
    Piece { a, b, r, forearm: false }
}

/// Radii measured on her hand and arm mesh: fingers 9 to 10 mm, thumb 11, palm 14 (half its thickness), forearm 30.
/// The tips reach as far past the last joint as the mesh does (about one joint's length, the cap included).
pub(crate) const PIECES: [Piece; 20] = [
    Piece { a: bone(0), b: bone(1), r: 0.030, forearm: true },
    // Palm: one capsule along each bone from the wrist to a knuckle.
    piece(bone(5), bone(6), 0.014),
    piece(bone(9), bone(10), 0.014),
    piece(bone(13), bone(14), 0.014),
    piece(bone(17), bone(18), 0.014),
    // Thumb.
    piece(bone(2), bone(3), 0.013),
    piece(bone(3), bone(4), 0.011),
    piece(bone(4), End::Past(3, 4, 0.8), 0.010),
    // Fingers, index to little.
    piece(bone(6), bone(7), 0.0095),
    piece(bone(7), bone(8), 0.009),
    piece(bone(8), End::Past(7, 8, 0.7), 0.008),
    piece(bone(10), bone(11), 0.0095),
    piece(bone(11), bone(12), 0.009),
    piece(bone(12), End::Past(11, 12, 0.7), 0.008),
    piece(bone(14), bone(15), 0.0095),
    piece(bone(15), bone(16), 0.009),
    piece(bone(16), End::Past(15, 16, 0.7), 0.008),
    piece(bone(18), bone(19), 0.009),
    piece(bone(19), bone(20), 0.0085),
    piece(bone(20), End::Past(19, 20, 0.7), 0.0075),
];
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

/// How far a sphere (centre `c`, radius `r`) is inside the capsule `ends`/`cr`: the way out, the depth and where on
/// the capsule it touches. `None` when they do not touch. A centre right on the bone goes out along `fallback`.
pub(crate) fn touch(c: Vec3, r: f32, ends: [Vec3; 2], cr: f32, fallback: Vec3) -> Option<(Vec3, f32, f32)> {
    let (p, t) = closest(c, ends[0], ends[1]);
    let away = c.sub(p);
    let d = away.len();
    let depth = r + cr - d;
    if !(depth > 0.0) {
        return None;
    }
    let n = if d > 1e-6 { away.scale(1.0 / d) } else { fallback.normalize() };
    Some((n, depth, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }

    #[test]
    fn tables_hold_together() {
        let mut all: Vec<u32> = HAND_TAGS.iter().flatten().chain(SHAPE_TAGS.iter().flatten()).copied().collect();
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
    fn sphere_and_capsule_touch_where_they_should() {
        let bone = [v(-0.1, 0.0, 0.0), v(0.1, 0.0, 0.0)];
        // Apart, just touching, and 5 mm in.
        assert!(touch(v(0.0, 0.0, 0.2), 0.07, bone, 0.01, v(0.0, 0.0, 1.0)).is_none());
        assert!(touch(v(0.0, 0.0, 0.08), 0.07, bone, 0.01, v(0.0, 0.0, 1.0)).is_none());
        let (n, depth, t) = touch(v(0.05, 0.0, 0.075), 0.07, bone, 0.01, v(0.0, 0.0, 1.0)).unwrap();
        assert!((depth - 0.005).abs() < 1e-6 && (t - 0.75).abs() < 1e-6);
        assert!((n.z - 1.0).abs() < 1e-6);
        // Past the end: the rounded cap.
        let (n, depth, t) = touch(v(0.17, 0.0, 0.0), 0.07, bone, 0.01, v(0.0, 0.0, 1.0)).unwrap();
        assert!((depth - 0.01).abs() < 1e-6 && t == 1.0 && (n.x - 1.0).abs() < 1e-6);
        // Centre right on the bone: out along the fallback, never NaN.
        let (n, depth, _) = touch(v(0.0, 0.0, 0.0), 0.07, bone, 0.01, v(0.0, -2.0, 0.0)).unwrap();
        assert!((n.y + 1.0).abs() < 1e-6 && (depth - 0.08).abs() < 1e-6);
        // A bone of no length is a sphere.
        let dot = [v(0.0, 0.0, 0.0), v(0.0, 0.0, 0.0)];
        assert!(touch(v(0.0, 0.0, 0.079), 0.07, dot, 0.01, v(0.0, 0.0, 1.0)).is_some());
    }

    #[test]
    fn a_swept_capsule_moves_and_has_the_speed_of_its_point() {
        let c = Capsule { was: [v(0.0, 0.0, 0.0), v(1.0, 0.0, 0.0)], now: [v(0.0, 1.0, 0.0), v(1.0, 3.0, 0.0)], r: 0.01 };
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
}
