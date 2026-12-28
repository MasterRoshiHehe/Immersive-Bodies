//! Face shape sliders: which there are, how far they go, and how each one moves the skin of the head.
//!
//! The controls, their ranges, the landmarks and the displacement of every shape are a port of Modmee's face shape
//! (`source/src/sculpt.inc`, GPL-3.0-or-later). As there: adults only. The ranges are small, the head and the eyes can
//! only grow a little, and there is no uncapped mode. Do not widen them.
//!
//! The skin of the face is not on bones: the game shapes it on the graphics card from the positions of the head mesh.
//! So a control is either a `Skin` shape (the head mesh is moved) or one or two `Bones` (moved after the game's pose).

use std::collections::BTreeMap;

/// Values by control id. Only values that differ from the start are kept.
pub type FaceShape = BTreeMap<String, f32>;

/// How a bone is moved. `Side` moves mirror for the second bone; amounts are metres, or a share for the scales.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoneMove {
    ScaleSide,
    ScaleUp,
    ScaleForward,
    ScaleAll,
    Side,
    Up,
    Forward,
    Back,
}

/// A shape of the skin (see [`displace`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skin {
    JawSize,
    JawWidth,
    JawForward,
    JawLength,
    ChinSize,
    ChinWidth,
    ChinForward,
    ChinHeight,
    CheekFullness,
    CheekbonesOut,
    CheekboneHeight,
    NoseWidth,
    NoseLength,
    NoseTipHeight,
    NoseBridge,
    LipFullness,
    MouthWidth,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    Skin(Skin),
    Bones { bones: [&'static str; 2], count: usize, how: BoneMove },
}

#[derive(Clone, Copy, Debug)]
pub struct FaceControl {
    pub id: &'static str,
    pub label: &'static str,
    pub section: &'static str,
    pub min: f32,
    pub max: f32,
    /// The value is in metres (shown as millimetres), else a share (shown as percent).
    pub metres: bool,
    pub how: How,
}

const fn skin(
    id: &'static str, label: &'static str, section: &'static str, metres: bool, min: f32, max: f32, shape: Skin,
) -> FaceControl {
    FaceControl { id, label, section, min, max, metres, how: How::Skin(shape) }
}

const fn one(
    id: &'static str, label: &'static str, section: &'static str, metres: bool, min: f32, max: f32, how: BoneMove,
    bone: &'static str,
) -> FaceControl {
    FaceControl { id, label, section, min, max, metres, how: How::Bones { bones: [bone, ""], count: 1, how } }
}

const fn pair(
    id: &'static str, label: &'static str, section: &'static str, metres: bool, min: f32, max: f32, how: BoneMove,
    left: &'static str, right: &'static str,
) -> FaceControl {
    FaceControl { id, label, section, min, max, metres, how: How::Bones { bones: [left, right], count: 2, how } }
}

const HEAD_MAX: f32 = 0.10;
const EYE_MAX: f32 = 0.12;

pub const FACE_CONTROLS: &[FaceControl] = &[
    one("head_w", "Head Width", "Head", false, -0.15, HEAD_MAX, BoneMove::ScaleSide, "bm_head"),
    one("head_h", "Head Height", "Head", false, -0.15, HEAD_MAX, BoneMove::ScaleUp, "bm_head"),
    one("head_d", "Head Depth", "Head", false, -0.15, HEAD_MAX, BoneMove::ScaleForward, "bm_head"),
    one("occ", "Back of the Head", "Head", true, -0.010, 0.012, BoneMove::Back, "bm_occipitalis"),
    skin("jaw_s", "Jaw Size", "Jaw", false, -0.12, 0.12, Skin::JawSize),
    skin("jaw_wm", "Jaw Width", "Jaw", true, -0.010, 0.012, Skin::JawWidth),
    skin("jaw_f", "Jaw Forward", "Jaw", true, -0.008, 0.008, Skin::JawForward),
    skin("jaw_u", "Jaw Length", "Jaw", true, -0.008, 0.008, Skin::JawLength),
    skin("chin_s", "Chin Size", "Chin", false, -0.30, 0.30, Skin::ChinSize),
    skin("chin_w", "Chin Width", "Chin", false, -0.30, 0.30, Skin::ChinWidth),
    skin("chin_f", "Chin Forward", "Chin", true, -0.010, 0.010, Skin::ChinForward),
    skin("chin_u", "Chin Height", "Chin", true, -0.008, 0.008, Skin::ChinHeight),
    skin("cheek_s", "Cheek Fullness", "Cheeks", false, -0.30, 0.30, Skin::CheekFullness),
    skin("cheek_o", "Cheekbones Out", "Cheeks", true, -0.008, 0.010, Skin::CheekbonesOut),
    skin("cheek_u", "Cheekbone Height", "Cheeks", true, -0.006, 0.006, Skin::CheekboneHeight),
    skin("nose_w", "Nose Width", "Nose", false, -0.30, 0.30, Skin::NoseWidth),
    skin("nose_l", "Nose Length", "Nose", true, -0.006, 0.0, Skin::NoseLength),
    skin("nose_u", "Nose Tip Height", "Nose", true, -0.005, 0.005, Skin::NoseTipHeight),
    skin("nose_b", "Nose Bridge", "Nose", true, -0.005, 0.005, Skin::NoseBridge),
    skin("lip_f", "Lip Volume", "Mouth", false, -0.30, 0.30, Skin::LipFullness),
    skin("mouth_w", "Mouth Width", "Mouth", false, -0.25, 0.25, Skin::MouthWidth),
    pair("teeth_u", "Teeth Up / Down", "Mouth", true, -0.010, 0.010, BoneMove::Up, "fb_teeth_root_top", "fb_teeth_root_bot"),
    pair("teeth_f", "Teeth Forward / Back", "Mouth", true, -0.010, 0.010, BoneMove::Forward, "fb_teeth_root_top", "fb_teeth_root_bot"),
    pair("teeth_s", "Teeth Size", "Mouth", false, -0.12, 0.15, BoneMove::ScaleAll, "fb_teeth_root_top", "fb_teeth_root_bot"),
    pair("eye_s", "Eye Size", "Eyes", false, -0.12, EYE_MAX, BoneMove::ScaleAll, "fb_l_eyeball", "fb_r_eyeball"),
    pair("eye_o", "Eyes Apart", "Eyes", true, -0.004, 0.004, BoneMove::Side, "fb_l_eyeball", "fb_r_eyeball"),
    pair("eye_u", "Eye Height", "Eyes", true, -0.004, 0.004, BoneMove::Up, "fb_l_eyeball", "fb_r_eyeball"),
    pair("eye_f", "Eye Depth", "Eyes", true, -0.004, 0.004, BoneMove::Forward, "fb_l_eyeball", "fb_r_eyeball"),
    pair("iris_s", "Iris Size", "Eyes", false, -0.25, 0.25, BoneMove::ScaleAll, "fb_l_iris", "fb_r_iris"),
    pair("pupil_s", "Pupil Size", "Eyes", false, -0.50, 0.80, BoneMove::ScaleAll, "fb_l_pupil", "fb_r_pupil"),
    pair("ear_s", "Ear Size", "Ears", false, -0.25, 0.30, BoneMove::ScaleAll, "earrig_l_canal", "earrig_r_canal"),
    pair("ear_o", "Ears Out", "Ears", true, -0.008, 0.008, BoneMove::Side, "earrig_l_canal", "earrig_r_canal"),
    pair("ear_u", "Ear Height", "Ears", true, -0.008, 0.008, BoneMove::Up, "earrig_l_canal", "earrig_r_canal"),
    pair("ear_lobe", "Earlobe Size", "Ears", false, -0.40, 0.60, BoneMove::ScaleAll, "earrig_l_lobe", "earrig_r_lobe"),
    pair("ear_top_u", "Ear Tip Height", "Ears", true, -0.006, 0.008, BoneMove::Up, "earrig_l_top", "earrig_r_top"),
    pair("ear_top_o", "Ear Tips Out", "Ears", true, -0.006, 0.008, BoneMove::Side, "earrig_l_top", "earrig_r_top"),
    one("throat", "Throat", "Neck", true, -0.008, 0.010, BoneMove::Forward, "bm_throat2"),
    pair("neck_w", "Neck Sides", "Neck", true, -0.008, 0.010, BoneMove::Side, "bm_l_mastoid2", "bm_r_mastoid2"),
];

pub fn control(id: &str) -> Option<&'static FaceControl> {
    FACE_CONTROLS.iter().find(|c| c.id == id)
}

/// The value inside its range; 0 for an id that is not known, or a number that is none.
pub fn value(shape: &FaceShape, c: &FaceControl) -> f32 {
    shape.get(c.id).copied().filter(|v| v.is_finite()).map_or(0.0, |v| v.clamp(c.min, c.max))
}

pub fn set_value(shape: &mut FaceShape, c: &FaceControl, v: f32) {
    let v = if v.is_finite() { v.clamp(c.min, c.max) } else { 0.0 };
    if v.abs() < 1e-5 {
        shape.remove(c.id);
    } else {
        shape.insert(c.id.to_owned(), v);
    }
}

pub fn is_neutral(shape: &FaceShape) -> bool {
    FACE_CONTROLS.iter().all(|c| value(shape, c) == 0.0)
}

/// The skin shapes that are set, with their values.
pub fn skin_values(shape: &FaceShape) -> Vec<(Skin, f32)> {
    FACE_CONTROLS
        .iter()
        .filter_map(|c| match c.how {
            How::Skin(s) => Some((s, value(shape, c))).filter(|&(_, v)| v != 0.0),
            How::Bones { .. } => None,
        })
        .collect()
}

/// Smoothstep; `e0 > e1` runs the other way.
fn ss(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the parts of a face lie, measured on the head itself. Model space: X side, Y (the face looks to -Y), Z up.
#[derive(Clone, Copy, Debug, Default)]
pub struct Landmarks {
    tip_y: f32,
    tip_z: f32,
    menton_z: f32,
    mouth_z: f32,
    chin_z: f32,
    nose_base_z: f32,
}

impl Landmarks {
    /// The nose tip is the most forward point, the menton the lowest front point on the middle line below it; mouth,
    /// chin and the base of the nose lie at fixed parts of that height. `None` for anything that is not such a face.
    pub fn find(points: &[[f32; 3]]) -> Option<Self> {
        if points.len() < 1000 {
            return None;
        }
        let tip = points.iter().copied().reduce(|a, b| if b[1] < a[1] { b } else { a })?;
        let menton_z = points
            .iter()
            .filter(|p| p[0].abs() < 0.006 && p[1] < tip[1] + 0.035 && p[2] < tip[2])
            .map(|p| p[2])
            .fold(f32::INFINITY, f32::min);
        let height = tip[2] - menton_z;
        (height > 0.05 && height < 0.13).then(|| Self {
            tip_y: tip[1],
            tip_z: tip[2],
            menton_z,
            mouth_z: tip[2] - 0.43 * height,
            chin_z: tip[2] - 0.80 * height,
            nose_base_z: tip[2] - 0.21 * height,
        })
    }

    /// Teeth and gums follow animated bones while jaw and chin move the skin alone, so the skin around the teeth stays.
    fn jaw_weight(&self, side: f32, depth: f32, height: f32) -> f32 {
        let front = 1.0 - ss(0.050, 0.100, depth);
        let centre = 1.0 - ss(0.024, 0.070, side);
        let mouth = 1.0 - ss(0.018, self.mouth_z - self.menton_z + 0.010, (height - self.mouth_z).abs());
        1.0 - front * centre * mouth
    }
}

/// How far the point `p` moves for one shape at `v`.
pub fn displace(shape: Skin, v: f32, p: [f32; 3], m: &Landmarks) -> [f32; 3] {
    let [x, y, z] = p;
    let ax = x.abs();
    let sx = if x < 0.0 { -1.0 } else if x > 0.0 { 1.0 } else { 0.0 };
    let ry = y - m.tip_y;
    let v = match shape {
        Skin::JawSize | Skin::JawWidth | Skin::JawForward | Skin::JawLength | Skin::ChinSize | Skin::ChinWidth
        | Skin::ChinForward | Skin::ChinHeight => v * m.jaw_weight(ax, ry, z),
        _ => v,
    };
    let jy = 1.0 - ss(0.104, 0.144, ry);
    let jz = || ss(m.menton_z - 0.03, m.menton_z, z) * (1.0 - ss(m.mouth_z - 0.005, m.mouth_z + 0.03, z));
    let chin = || {
        ss(m.menton_z - 0.03, m.menton_z - 0.005, z)
            * (1.0 - ss(m.chin_z + 0.004, m.mouth_z - 0.007, z))
            * (1.0 - ss(0.022, 0.04, ax))
            * (1.0 - ss(0.06, 0.09, ry))
    };
    let cheekbone = || {
        ss(m.tip_z - 0.015, m.tip_z, z)
            * (1.0 - ss(m.tip_z + 0.012, m.tip_z + 0.024, z))
            * ss(0.035, 0.055, ax)
            * (1.0 - ss(0.09, 0.12, ry))
    };
    let nose_tip = || {
        let r = (x * x + (z - m.tip_z) * (z - m.tip_z)).sqrt();
        (1.0 - ss(0.006, 0.026, r)) * (1.0 - ss(0.012, 0.03, ry))
    };
    match shape {
        Skin::JawWidth => [sx * v * jz() * jy * ss(0.015, 0.05, ax), 0.0, 0.0],
        Skin::JawForward => [
            0.0,
            -v * ss(m.menton_z - 0.03, m.menton_z, z)
                * (1.0 - ss(m.nose_base_z - 0.008, m.nose_base_z + 0.012, z))
                * jy,
            0.0,
        ],
        Skin::JawLength => [
            0.0,
            0.0,
            -v * (1.0 - ss(m.menton_z + 0.005, m.mouth_z - 0.004, z))
                * ss(m.menton_z - 0.035, m.menton_z - 0.005, z)
                * jy,
        ],
        Skin::JawSize => {
            let w = v * jz() * jy;
            [w * x, w * (y - (m.tip_y + 0.06)), w * (z - m.mouth_z)]
        }
        Skin::ChinSize => {
            let w = v * chin();
            [w * x, w * (y - (m.tip_y + 0.035)), w * (z - m.chin_z)]
        }
        Skin::ChinWidth => [x * v * chin(), 0.0, 0.0],
        Skin::ChinForward => [0.0, -v * chin(), 0.0],
        Skin::ChinHeight => [0.0, 0.0, v * chin()],
        Skin::CheekFullness => {
            let w = ss(m.mouth_z - 0.02, m.mouth_z, z)
                * (1.0 - ss(m.tip_z + 0.005, m.tip_z + 0.02, z))
                * ss(0.024, 0.04, ax)
                * (1.0 - ss(0.066, 0.08, ax))
                * (1.0 - ss(0.08, 0.11, ry));
            [sx * 0.75 * 0.02 * v * w, -0.66 * 0.02 * v * w, 0.0]
        }
        Skin::CheekbonesOut => [sx * v * cheekbone(), 0.0, 0.0],
        Skin::CheekboneHeight => [0.0, 0.0, v * cheekbone()],
        Skin::NoseWidth => [
            x * v
                * ss(m.nose_base_z - 0.006, m.nose_base_z, z)
                * (1.0 - ss(m.tip_z + 0.004, m.tip_z + 0.016, z))
                * (1.0 - ss(0.018, 0.03, ax))
                * (1.0 - ss(0.025, 0.045, ry)),
            0.0,
            0.0,
        ],
        Skin::NoseLength => [0.0, -v * nose_tip(), 0.0],
        Skin::NoseTipHeight => [0.0, 0.0, v * nose_tip()],
        Skin::NoseBridge => [
            0.0,
            -v * ss(m.tip_z + 0.006, m.tip_z + 0.014, z)
                * (1.0 - ss(m.tip_z + 0.026, m.tip_z + 0.034, z))
                * (1.0 - ss(0.006, 0.012, ax))
                * (1.0 - ss(0.025, 0.035, ry)),
            0.0,
        ],
        Skin::LipFullness => {
            let w = ss(m.mouth_z - 0.018, m.mouth_z - 0.010, z)
                * (1.0 - ss(m.mouth_z + 0.008, m.mouth_z + 0.016, z))
                * (1.0 - ss(0.018, 0.028, ax))
                * (1.0 - ss(0.015, 0.03, ry));
            let dz = z - m.mouth_z;
            // The line between the lips stays shut.
            let up = if dz < 0.0 { -1.0 } else if dz > 0.0 { 1.0 } else { 0.0 };
            [0.0, -v * 0.012 * w, up * v * 0.008 * w * ss(0.002, 0.006, dz.abs())]
        }
        Skin::MouthWidth => [
            x * v
                * ss(m.mouth_z - 0.02, m.mouth_z - 0.01, z)
                * (1.0 - ss(m.mouth_z + 0.01, m.mouth_z + 0.02, z))
                * (1.0 - ss(0.032, 0.045, ax))
                * (1.0 - ss(0.03, 0.05, ry)),
            0.0,
            0.0,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A rough face: an ellipsoid 15 cm wide and 22 cm high, with a nose.
    fn face() -> Vec<[f32; 3]> {
        let mut out = Vec::new();
        for i in 0..=80 {
            for j in 0..=80 {
                let (u, w) = (i as f32 / 40.0 - 1.0, j as f32 / 40.0 - 1.0);
                let r = u * u + w * w;
                if r < 1.0 {
                    let nose = 0.02 * (-(u * u) * 60.0 - (w * w) * 60.0).exp();
                    out.push([0.075 * u, -0.10 * (1.0 - r).sqrt() - nose, 0.55 + 0.11 * w]);
                }
            }
        }
        out
    }

    fn marks() -> Landmarks {
        // The chin of the ellipsoid slopes back faster than a face does, so the marks are set by hand here.
        Landmarks { tip_y: -0.12, tip_z: 0.55, menton_z: 0.46, mouth_z: 0.5113, chin_z: 0.478, nose_base_z: 0.5311 }
    }

    #[test]
    fn ids_are_unique_and_ranges_hold_the_start() {
        for (i, c) in FACE_CONTROLS.iter().enumerate() {
            assert!(c.min <= 0.0 && c.max >= 0.0 && c.min < c.max, "{}", c.id);
            assert!(FACE_CONTROLS[..i].iter().all(|d| d.id != c.id), "{}", c.id);
        }
    }

    #[test]
    fn values_stay_in_range_and_zero_is_not_kept() {
        let mut s = FaceShape::new();
        let head = control("head_w").unwrap();
        set_value(&mut s, head, 5.0);
        assert_eq!(value(&s, head), 0.10);
        s.insert("eye_s".into(), 9.0);
        s.insert("no_such".into(), 1.0);
        assert_eq!(value(&s, control("eye_s").unwrap()), 0.12);
        set_value(&mut s, head, 0.0);
        assert!(!s.contains_key("head_w"));
        s.insert("eye_s".into(), f32::NAN);
        assert!(is_neutral(&s));
    }

    #[test]
    fn marks_need_a_face() {
        assert!(Landmarks::find(&face()[..10]).is_none());
        let flat: Vec<[f32; 3]> = (0..2000).map(|i| [i as f32, 0.0, 0.0]).collect();
        assert!(Landmarks::find(&flat).is_none());
        let m = Landmarks::find(&face()).expect("a face");
        assert!((m.tip_z - 0.55).abs() < 0.004 && m.menton_z < m.chin_z && m.chin_z < m.mouth_z);
    }

    #[test]
    fn every_shape_moves_the_skin_a_little_and_the_same_on_both_sides() {
        let (pts, m) = (face(), marks());
        for c in FACE_CONTROLS {
            let How::Skin(shape) = c.how else { continue };
            for v in [c.min, c.max].into_iter().filter(|v| *v != 0.0) {
                let mut most = 0.0f32;
                for p in &pts {
                    let d = displace(shape, v, *p, &m);
                    let e = displace(shape, v, [-p[0], p[1], p[2]], &m);
                    assert!((d[0] + e[0]).abs() < 1e-6 && (d[1] - e[1]).abs() < 1e-6 && (d[2] - e[2]).abs() < 1e-6);
                    most = most.max((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt());
                }
                assert!(most > 0.0002 && most < 0.0135, "{} at {v}: {most}", c.id);
            }
        }
    }

    #[test]
    fn a_shape_leaves_the_top_of_the_head_alone() {
        let m = marks();
        for c in FACE_CONTROLS {
            if let How::Skin(s) = c.how {
                assert_eq!(displace(s, c.min, [0.03, 0.0, 0.66], &m), [0.0; 3], "{}", c.id);
            }
        }
    }
}
