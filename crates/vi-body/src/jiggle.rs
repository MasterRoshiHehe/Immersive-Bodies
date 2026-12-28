//! Body physics: Lucia's breast and butt bones follow her body on damped springs, and clothes follow the swing.
//!
//! Ported from **Modmee Character Editor** (github.com/Modmee/modmee-character-editor, `source/src/jiggle.inc` and
//! `fit.inc`, GPL-3.0). The spring, its constants, the 5 cm limit, the bones and the garment weights are Modmee's.
//! What differs here: it runs behind VICBBE's own pose hook, on the finished object transforms, so the game's
//! `crSkeleton::Update` is not called again; slots are looked up on every pose instead of being remembered; and a
//! garment bone that hangs from a moving bone only gets the part of the swing it does not inherit.
//!
//! Each time the game poses the skeleton, the place the animation gives a bone is the spring's target. The bone lags
//! behind it and swings back. The offset goes on top of the game's own value (and of the bone sliders), so animation,
//! presets and the skate mod's pose keep working. Only the character you play, an adult, is ever bound.
//!
//! Her own hands and forearms push her breasts (`hand_contact.rs`): during each step of the spring the breast's
//! sphere is moved out of the capsules of her hands, and takes on their speed, so a hand presses it in, carries it
//! along and lets it swing back when it lets go.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use body_core::BodyPhysicsConfig;

use crate::bones::{Quat, compose_slot, get_bone_parent, joaat32};
use crate::hand_contact::{
    ALONG_BOT, ALONG_MID, CAPSULES, Capsule, HAND_TAGS, PER_SIDE, PIECES, RADIUS_PER_MID, SHAPE_TAGS, touch,
};
use crate::rva::{Vec3, bone_index_from_tag, is_valid_ptr, rd};
use crate::skin_room::Room;

/// Metres a bone may leave its place.
const MAX_OFF: f32 = 0.05;
/// Largest swing of a butt that a skirt or trousers hold: their cloth takes about 60% of it.
const MAX_OFF_COVERED: f32 = 0.03;
/// Farthest swing of a breast under a jacket over a top: a jacket does not swing along.
const MAX_OFF_LAYERED: f32 = 0.02;
/// Further than this from its target and the spring starts from rest (teleport, cut).
const RESET_DIST: f32 = 0.3;
/// A pause or a loading screen: start from rest.
const STALE_S: f64 = 0.25;
/// A second pass inside one frame: the same offset goes on again, no time passes.
const SAME_FRAME_S: f64 = 0.002;
const MAX_STEP_S: f64 = 1.0 / 30.0;
const STEPS_PER_S: f64 = 240.0;
const MAX_BONES: i32 = 4096;
/// The played character and her stand-in in the wardrobe.
const MAX_SETS: usize = 2;
const PROOF_AFTER_S: f64 = 10.0;

/// Left breast, right breast, left butt, right butt.
const SPRING_TAGS: [u32; 4] = [
    joaat32("SEC_L_Full_Breast"),
    joaat32("SEC_R_Full_Breast"),
    joaat32("BM_L_Butt"),
    joaat32("BM_R_Butt"),
];

/// Garment bones, the spring they lie over and their share of its swing (Modmee's `cf_follow`).
/// The shares over the breasts are fitted offline to 197 of the game's women's tops: how much of the swing the skin
/// under each bone takes. A bra that takes all of it moves further than the skin it lies on.
const FOLLOWERS: [(u32, usize, f32); 36] = [
    (joaat32("GM_BRA_L_Strap01_C"), 0, 0.05),
    (joaat32("GM_BRA_L_Breast01_C"), 0, 0.61),
    (joaat32("GM_BRA_L_Breast02_C"), 0, 0.63),
    (joaat32("GM_BRA_L_Breast02_I"), 0, 0.28),
    (joaat32("GM_BRA_L_Breast02_O"), 0, 0.44),
    (joaat32("GM_BRA_L_Breast03_C"), 0, 0.50),
    (joaat32("GM_BRA_L_Breast03_I"), 0, 0.47),
    (joaat32("GM_BRA_L_Breast03_O"), 0, 0.46),
    (joaat32("GM_BRA_L_Breast04_C"), 0, 0.24),
    (joaat32("GM_BRA_L_Breast04_I"), 0, 0.21),
    (joaat32("GM_BRA_R_Strap01_C"), 1, 0.05),
    (joaat32("GM_BRA_R_Breast01_C"), 1, 0.61),
    (joaat32("GM_BRA_R_Breast02_C"), 1, 0.63),
    (joaat32("GM_BRA_R_Breast02_I"), 1, 0.28),
    (joaat32("GM_BRA_R_Breast02_O"), 1, 0.44),
    (joaat32("GM_BRA_R_Breast03_C"), 1, 0.50),
    (joaat32("GM_BRA_R_Breast03_I"), 1, 0.47),
    (joaat32("GM_BRA_R_Breast03_O"), 1, 0.46),
    (joaat32("GM_BRA_R_Breast04_C"), 1, 0.24),
    (joaat32("GM_BRA_R_Breast04_I"), 1, 0.21),
    (joaat32("GM_U01_C_Spine4_LF"), 0, 0.64),
    (joaat32("GM_U01_C_Spine3_LF"), 0, 0.12),
    (joaat32("GM_U01_C_Spine4_RF"), 1, 0.64),
    (joaat32("GM_U01_C_Spine3_RF"), 1, 0.12),
    (joaat32("GM_L01_L_ThighButt_CB"), 2, 1.0),
    (joaat32("GM_U01_L_ThighButt_CB"), 2, 1.0),
    (joaat32("GM_L01_C_Pelvis_LB"), 2, 0.6),
    (joaat32("GM_U01_C_Pelvis_LB"), 2, 0.6),
    (joaat32("GM_L01_L_Thigh01_CB"), 2, 0.6),
    (joaat32("GM_U01_L_Thigh01_CB"), 2, 0.6),
    (joaat32("GM_L01_R_ThighButt_CB"), 3, 1.0),
    (joaat32("GM_U01_R_ThighButt_CB"), 3, 1.0),
    (joaat32("GM_L01_C_Pelvis_RB"), 3, 0.6),
    (joaat32("GM_U01_C_Pelvis_RB"), 3, 0.6),
    (joaat32("GM_L01_R_Thigh01_CB"), 3, 0.6),
    (joaat32("GM_U01_R_Thigh01_CB"), 3, 0.6),
];

/// Breast, butt, breast softness and settling, butt height in mm, butt softness and settling, hand contact (1/0),
/// forearm contact (1/0), hand push in mm, hand grip (`f32` bits). Read on the posing thread without a lock.
static CONFIG: [AtomicU32; 11] = [const { AtomicU32::new(0) }; 11];
/// Fast way out for the thousands of other skeletons posed each second.
static SKELS: [AtomicUsize; MAX_SETS] = [const { AtomicUsize::new(0) }; MAX_SETS];
/// Size of the breasts and of the butt under clothes (`skin_room`, `f32` bits) and 1 for two layers over the chest,
/// for each of `SKELS`.
static ROOMS: [[AtomicU32; 3]; MAX_SETS] =
    [const { [AtomicU32::new(0x3F80_0000), AtomicU32::new(0x3F80_0000), AtomicU32::new(0)] }; MAX_SETS];
static SETS: [Mutex<Option<Set>>; MAX_SETS] = [const { Mutex::new(None) }; MAX_SETS];
/// Pose passes and largest swing written (1/100 mm) since the last bind, for one line of proof in the log.
static HITS: AtomicU32 = AtomicU32::new(0);
static PEAK: AtomicU32 = AtomicU32::new(0);
/// Poses in which a hand touched a breast, and the farthest push shown (1/100 mm), for the same line.
static TOUCHES: AtomicU32 = AtomicU32::new(0);
static DEEPEST: AtomicU32 = AtomicU32::new(0);
const NO_CAPSULE: Capsule = Capsule { was: [Vec3::ZERO; 2], now: [Vec3::ZERO; 2], r: 0.0 };

pub fn config() -> BodyPhysicsConfig {
    let v = |i: usize| f32::from_bits(CONFIG[i].load(Ordering::Relaxed));
    BodyPhysicsConfig {
        breast: v(0),
        butt: v(1),
        softness: v(2),
        settling: v(3),
        butt_height_mm: v(4),
        butt_softness: v(5),
        butt_settling: v(6),
        hand_contact: v(7) != 0.0,
        forearm_contact: v(8) != 0.0,
        hand_push_mm: v(9),
        hand_grip: v(10),
        ..BodyPhysicsConfig::default()
    }
}

pub fn set_config(cfg: BodyPhysicsConfig) {
    let c = cfg.sanitized();
    let flag = |b: bool| if b { 1.0 } else { 0.0 };
    let all = [
        c.breast,
        c.butt,
        c.softness,
        c.settling,
        c.butt_height_mm,
        c.butt_softness,
        c.butt_settling,
        flag(c.hand_contact),
        flag(c.forearm_contact),
        c.hand_push_mm,
        c.hand_grip,
    ];
    for (cell, v) in CONFIG.iter().zip(all) {
        cell.store(v.to_bits(), Ordering::Relaxed);
    }
}

/// What a set was resolved against. The wardrobe can rebuild a skeleton in place; then nothing here fits any more.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Layout {
    pub(crate) total: i32,
    part0_count: i32,
    part0_parents: usize,
    extra_parents: usize,
}

impl Layout {
    pub(crate) unsafe fn read(skel: usize) -> Option<Self> {
        let sd0 = unsafe { rd::<usize>(skel + 0x18) }?;
        let layout = Self {
            total: unsafe { rd::<i32>(skel + 0x1D4) }?,
            part0_count: unsafe { rd::<i32>(skel + 0x1D0) }?,
            part0_parents: unsafe { rd::<usize>(sd0 + 0x40) }?,
            extra_parents: unsafe { rd::<usize>(skel + 0x198) }?,
        };
        (layout.total > 0 && layout.total <= MAX_BONES).then_some(layout)
    }

    pub(crate) unsafe fn parent(&self, bone: i32) -> i32 {
        let p = unsafe { get_bone_parent(bone, self.part0_count, self.part0_parents, self.extra_parents) };
        // Parents come before their children. Anything else is not a skeleton we understand.
        if p >= 0 && p < bone { p } else { -1 }
    }
}

/// The translation of one bone: what the game last wrote, and what we last put on top of it.
/// If the game did not write an axis since, that axis still holds our value and its base stays (no drift).
#[derive(Clone, Copy, Default)]
pub(crate) struct Base {
    seen: bool,
    pub(crate) base: [f32; 3],
    last: [f32; 3],
}

impl Base {
    pub(crate) fn take(&mut self, now: [f32; 3]) -> bool {
        if !now.iter().all(|v| v.is_finite()) {
            return false;
        }
        for i in 0..3 {
            if !self.seen || now[i] != self.last[i] {
                self.base[i] = now[i];
            }
        }
        true
    }

    pub(crate) fn put(&mut self, add: Vec3) -> [f32; 3] {
        self.last = [self.base[0] + add.x, self.base[1] + add.y, self.base[2] + add.z];
        self.seen = true;
        self.last
    }
}

#[derive(Clone, Copy)]
struct Spring {
    bone: i32,
    parent: i32,
    local: Base,
    size: Base,
    x: Vec3,
    v: Vec3,
    moving: bool,
    /// A hand touched it at the last pose: a second pass in the same frame keeps the hand's limit.
    touched: bool,
}

#[derive(Clone, Copy)]
struct Follower {
    bone: i32,
    parent: i32,
    spring: usize,
    weight: f32,
    local: Base,
}

/// A breast's sphere this pose: from the breast bone to its centre, its radius and its front (`hand_contact.rs`).
#[derive(Clone, Copy)]
struct Shape {
    off: Vec3,
    r: f32,
    front: Vec3,
}

struct Set {
    layout: Layout,
    springs: [Option<Spring>; 4],
    followers: Vec<Follower>,
    /// Middle and lower bone of each breast, both hanging from its spring bone.
    shapes: [Option<(i32, i32)>; 2],
    /// Bones of the left and right hand (`hand_contact::HAND_TAGS`).
    hands: [[Option<i32>; PER_SIDE]; 2],
    /// Where each hand capsule was at the last pose.
    was: [[Option<[Vec3; 2]>; PIECES.len()]; 2],
    /// Every bone we move and everything that hangs from one, parents first: `(bone, parent)`.
    chain: Vec<(i32, i32)>,
    last_s: f64,
    bound_s: f64,
    proven: bool,
}

/// Pull and damping of a spring. Soft: slower swing. Settling 0 stops at once, 1 swings on.
fn stiffness(softness: f32, settling: f32) -> (f32, f32) {
    let hz = 6.0 - 3.5 * softness;
    let zeta = 0.45 - 0.37 * settling;
    let w = std::f32::consts::TAU * hz;
    (w * w, 2.0 * zeta * w)
}

/// Damped spring towards `target` for `dt` seconds (semi-implicit Euler, 240 steps a second).
fn swing(s: &mut Spring, target: Vec3, k: f32, c: f32, dt: f64) {
    if dt <= 0.0 {
        return;
    }
    let steps = (dt * STEPS_PER_S).ceil().max(1.0);
    let h = (dt / steps) as f32;
    for _ in 0..steps as u32 {
        let a = s.x.sub(target).scale(-k).sub(s.v.scale(c));
        s.v = s.v.add(a.scale(h));
        s.x = s.x.add(s.v.scale(h));
    }
}

/// The same spring, and the breast's sphere kept out of her hands during every step. `amount` is the share of the
/// swing that is shown: the sphere that must stay out is the one shown, so a push is never doubled or lost.
/// Returns whether a hand touched it.
#[allow(clippy::too_many_arguments)]
fn swing_touching(
    s: &mut Spring,
    target: Vec3,
    k: f32,
    c: f32,
    dt: f64,
    shape: Shape,
    caps: &[Capsule],
    amount: f32,
    grip: f32,
    most: f32,
) -> bool {
    if dt <= 0.0 {
        return false;
    }
    let steps = (dt * STEPS_PER_S).ceil().max(1.0);
    let h = (dt / steps) as f32;
    // Below this the swing is hardly shown; what is shown is kept out of the hands after the spring instead.
    let moves = amount >= 0.05;
    // Share of a sliding hand's speed a breast takes on in 1/60 s.
    let hold = 1.0 - (1.0 - grip).powf(h * 60.0);
    let mut touched = false;
    for step in 0..steps as u32 {
        let a = s.x.sub(target).scale(-k).sub(s.v.scale(c));
        s.v = s.v.add(a.scale(h));
        s.x = s.x.add(s.v.scale(h));
        if !moves {
            continue;
        }
        let u = (step + 1) as f32 / steps as f32;
        for cap in caps {
            let shown = target.add(s.x.sub(target).scale(amount)).add(shape.off);
            let Some((n, depth, t)) = touch(shown, shape.r, cap.at(u), cap.r, shape.front) else { continue };
            touched = true;
            s.x = s.x.add(n.scale(depth / amount));
            // In spring terms: what is shown moves `amount` times as fast as the spring.
            let hand = cap.speed(t, dt as f32).scale(1.0 / amount);
            let mut rel = s.v.sub(hand);
            let into = rel.dot(n);
            if into < 0.0 {
                rel = rel.sub(n.scale(into));
            }
            let slide = rel.sub(n.scale(rel.dot(n)));
            s.v = hand.add(rel.sub(slide.scale(hold)));
        }
    }
    if touched && moves {
        // A breast pressed far past what is shown must not come back like a catapult.
        let lim = 1.5 * most / amount;
        let off = s.x.sub(target);
        let len = off.len();
        if len > lim {
            s.x = target.add(off.scale(lim / len));
            let out = s.v.dot(off.scale(1.0 / len));
            if out < 0.0 {
                s.v = s.v.sub(off.scale(out / len));
            }
        }
    }
    touched
}

/// A breast's sphere as its bones are now, its size under clothes included. `kids` are its middle and lower bone,
/// `slot` the breast bone, `pq`/`ps` the turn and size of its parent in the skeleton's own space.
unsafe fn breast_shape(pose: &Pose, kids: (i32, i32), slot: usize, pq: Quat, ps: [f32; 3]) -> Option<Shape> {
    let (lq, ls) = (unsafe { pose.local_q(slot) }?, unsafe { pose.local_s(slot) }?);
    let size = [ps[0] * ls[0], ps[1] * ls[1], ps[2] * ls[2]];
    // Where a child of the breast bone is, from the breast bone, in the skeleton's own space.
    let child = |b: i32| -> Option<Vec3> {
        let t = unsafe { pose.local_t(pose.slot(b)?) }?;
        let v = pq.rotate_vec(lq.rotate_vec(Vec3::new(t[0] * size[0], t[1] * size[1], t[2] * size[2])));
        finite(v).then_some(v)
    };
    let (d, down) = (child(kids.0)?, child(kids.1)?);
    let len = d.len();
    if !(len > 0.005 && len < 0.5) {
        return None;
    }
    Some(Shape { off: d.scale(ALONG_MID).add(down.scale(ALONG_BOT)), r: RADIUS_PER_MID * len, front: d })
}

fn finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// An offset in the skeleton's own space, in the space of a bone whose parent has this object transform.
pub(crate) fn into_parent(off: Vec3, q: Quat, scale: [f32; 3]) -> Vec3 {
    let r = q.conj().rotate_vec(off);
    let div = |v: f32, s: f32| if s.abs() > 1e-3 { v / s } else { 0.0 };
    Vec3::new(div(r.x, scale[0]), div(r.y, scale[1]), div(r.z, scale[2]))
}

/// The buffers of one skeleton as they are during this pose.
pub(crate) struct Pose {
    pub(crate) buf: usize,
    pub(crate) obj: usize,
    remap: usize,
    slots: i32,
}

impl Pose {
    pub(crate) unsafe fn read(skel: usize) -> Option<Self> {
        let buf = unsafe { rd::<usize>(skel) }.filter(|&p| is_valid_ptr(p))?;
        let slots = unsafe { rd::<i32>(skel + 0x1D8) }.filter(|&n| n > 0 && n <= MAX_BONES)?;
        let n = slots as usize;
        Some(Self { buf, obj: buf + (n + 1) * 0x30, remap: buf + n * 0x60 + 0x30, slots })
    }

    pub(crate) unsafe fn slot(&self, bone: i32) -> Option<usize> {
        if bone < 0 {
            return None;
        }
        let s = unsafe { rd::<i16>(self.remap + bone as usize * 2) }?;
        (s >= 0 && i32::from(s) < self.slots).then_some(s as usize)
    }

    /// Rotation, place and scale of a slot in the skeleton's own space.
    pub(crate) unsafe fn object(&self, slot: usize) -> Option<(Quat, Vec3, [f32; 3])> {
        let p = self.obj + slot * 0x30;
        let q = Quat::from_arr(unsafe { rd::<[f32; 4]>(p) }?);
        let t = unsafe { rd::<[f32; 3]>(p + 0x10) }?;
        let s = unsafe { rd::<[f32; 3]>(p + 0x20) }?;
        Some((q, Vec3::new(t[0], t[1], t[2]), s))
    }

    pub(crate) unsafe fn local_t(&self, slot: usize) -> Option<[f32; 3]> {
        unsafe { rd::<[f32; 3]>(self.buf + slot * 0x30 + 0x10) }
    }

    /// Turn, place and size of a slot, in `self.buf` (local) or `self.obj` (the skeleton's own space).
    pub(crate) unsafe fn values(&self, base: usize, slot: usize) -> Option<[f32; 10]> {
        let v = unsafe { rd::<[f32; 11]>(base + slot * 0x30) }?;
        Some([v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[8], v[9], v[10]])
    }

    /// Turn of a slot against its parent, made whole.
    unsafe fn local_q(&self, slot: usize) -> Option<Quat> {
        let q = unsafe { rd::<[f32; 4]>(self.buf + slot * 0x30) }?;
        let len = q.iter().map(|v| v * v).sum::<f32>().sqrt();
        (len.is_finite() && len > 1e-6).then(|| Quat::from_arr(q.map(|v| v / len)))
    }

    unsafe fn local_s(&self, slot: usize) -> Option<[f32; 3]> {
        unsafe { rd::<[f32; 3]>(self.buf + slot * 0x30 + 0x20) }
    }

    unsafe fn set_local_s(&self, slot: usize, s: [f32; 3]) {
        unsafe { ((self.buf + slot * 0x30 + 0x20) as *mut [f32; 3]).write_unaligned(s) };
    }

    pub(crate) unsafe fn set_local_t(&self, slot: usize, t: [f32; 3]) {
        unsafe { ((self.buf + slot * 0x30 + 0x10) as *mut [f32; 3]).write_unaligned(t) };
    }
}

impl Set {
    /// Looks the bones up. `None` while the body has no springs to offer (still streaming in, or another body).
    unsafe fn resolve(skel: usize, index_of: impl Fn(u32) -> Option<i32>) -> Option<Self> {
        let layout = unsafe { Layout::read(skel) }?;
        let known = |tag: u32| {
            let bone = index_of(tag).filter(|&b| b >= 0 && b < layout.total)?;
            let parent = unsafe { layout.parent(bone) };
            (parent >= 0).then_some((bone, parent))
        };
        let springs = SPRING_TAGS.map(|tag| {
            known(tag).map(|(bone, parent)| Spring {
                bone,
                parent,
                local: Base::default(),
                size: Base::default(),
                x: Vec3::ZERO,
                v: Vec3::ZERO,
                moving: false,
                touched: false,
            })
        });
        if springs.iter().all(Option::is_none) {
            return None;
        }

        let mut followers: Vec<Follower> = FOLLOWERS
            .iter()
            .filter(|&&(_, spring, _)| springs[spring].is_some())
            .filter_map(|&(tag, spring, weight)| {
                let (bone, parent) = known(tag)?;
                Some(Follower { bone, parent, spring, weight, local: Base::default() })
            })
            .collect();
        followers.sort_by_key(|f| f.bone);
        // A garment bone below a moving bone already swings with it: only the rest of its share is added.
        let mut share: Vec<(i32, usize, f32)> =
            springs.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (s.bone, i, 1.0))).collect();
        followers.retain_mut(|f| {
            let mut up = f.parent;
            let mut inherited = 0.0;
            while up >= 0 {
                if let Some(&(_, _, w)) = share.iter().find(|&&(b, s, _)| b == up && s == f.spring) {
                    inherited = w;
                    break;
                }
                up = unsafe { layout.parent(up) };
            }
            let total = f.weight.max(inherited);
            share.push((f.bone, f.spring, total));
            f.weight = total - inherited;
            f.weight > 0.0
        });

        let mut moved = vec![false; layout.total as usize];
        for b in springs.iter().flatten().map(|s| s.bone).chain(followers.iter().map(|f| f.bone)) {
            moved[b as usize] = true;
        }
        let mut chain = Vec::new();
        for bone in 0..layout.total {
            let parent = unsafe { layout.parent(bone) };
            if parent >= 0 && (moved[bone as usize] || moved[parent as usize]) {
                moved[bone as usize] = true;
                chain.push((bone, parent));
            }
        }
        let shapes = [0, 1].map(|i| {
            let s = springs[i].as_ref()?;
            let [(mid, mid_parent), (bot, bot_parent)] = SHAPE_TAGS[i].map(known).map(|b| b.unwrap_or((-1, -1)));
            (mid >= 0 && bot >= 0 && mid_parent == s.bone && bot_parent == s.bone).then_some((mid, bot))
        });
        let hands = HAND_TAGS.map(|side| side.map(|tag| index_of(tag).filter(|&b| b >= 0 && b < layout.total)));
        Some(Self {
            layout,
            springs,
            followers,
            shapes,
            hands,
            was: [[None; PIECES.len()]; 2],
            chain,
            last_s: f64::NEG_INFINITY,
            bound_s: 0.0,
            proven: false,
        })
    }

    fn found(&self) -> (usize, usize) {
        (self.springs.iter().flatten().count(), self.followers.len())
    }

    /// Breasts with a sphere, and hand bones found.
    fn touch_found(&self) -> (usize, usize) {
        (self.shapes.iter().flatten().count(), self.hands.iter().flatten().flatten().count())
    }

    /// Her hands as capsules for this pose, in `out`; returns how many. None while hand contact is off.
    unsafe fn capsules(
        &mut self,
        pose: &Pose,
        cfg: &BodyPhysicsConfig,
        fresh: bool,
        again: bool,
        out: &mut [Capsule; CAPSULES],
    ) -> usize {
        if !cfg.hand_contact {
            self.was = [[None; PIECES.len()]; 2];
            return 0;
        }
        let mut n = 0;
        for side in 0..2 {
            let mut at = [None; PER_SIDE];
            for (j, bone) in self.hands[side].iter().enumerate() {
                let Some(slot) = bone.and_then(|b| unsafe { pose.slot(b) }) else { continue };
                if let Some((_, t, _)) = unsafe { pose.object(slot) }.filter(|o| finite(o.1)) {
                    at[j] = Some(t);
                }
            }
            for (k, piece) in PIECES.iter().enumerate() {
                let (Some(a), Some(b)) = (piece.a.at(&at), piece.b.at(&at)) else {
                    self.was[side][k] = None;
                    continue;
                };
                let now = [a, b];
                // A cut or a teleport: the hand did not fly there.
                let was = match self.was[side][k] {
                    Some(w) if !fresh && w[0].dist(a) < RESET_DIST && w[1].dist(b) < RESET_DIST => w,
                    _ => now,
                };
                if !again {
                    self.was[side][k] = Some(now);
                }
                if piece.forearm && !cfg.forearm_contact {
                    continue;
                }
                out[n] = Capsule { was, now, r: piece.r };
                n += 1;
            }
        }
        n
    }


    /// One pose of this skeleton, after the game (and the bone sliders) finished it. Returns the largest swing.
    unsafe fn pose(&mut self, skel: usize, now_s: f64, cfg: &BodyPhysicsConfig, room: Room) -> Option<f32> {
        if unsafe { Layout::read(skel) } != Some(self.layout) {
            return None;
        }
        let pose = unsafe { Pose::read(skel) }?;

        let since = now_s - self.last_s;
        let fresh = since <= 0.0 || since > STALE_S;
        let again = !fresh && since < SAME_FRAME_S;
        if !again {
            self.last_s = now_s;
        }
        let dt = if again { 0.0 } else { since.clamp(0.0, MAX_STEP_S) };

        let breast = stiffness(cfg.softness, cfg.settling);
        let butt = stiffness(cfg.butt_softness, cfg.butt_settling);
        // Never raise just one side.
        let both_butt = self.springs[2].is_some() && self.springs[3].is_some();
        let rear = if both_butt { cfg.butt_height_mm * 0.001 } else { 0.0 };

        let mut caps = [NO_CAPSULE; CAPSULES];
        let ncaps = unsafe { self.capsules(&pose, cfg, fresh, again, &mut caps) };
        let push_most = cfg.hand_push_mm * 0.001;

        let mut out = [Vec3::ZERO; 4];
        let mut largest = 0.0f32;
        for i in 0..4 {
            let Some(s) = &mut self.springs[i] else { continue };
            let (Some(slot), Some(pslot)) = (unsafe { pose.slot(s.bone) }, unsafe { pose.slot(s.parent) }) else {
                continue;
            };
            let (Some((pq, pt, ps)), Some(now)) = (unsafe { pose.object(pslot) }, unsafe { pose.local_t(slot) }) else {
                continue;
            };
            if !s.local.take(now) {
                continue;
            }
            let b = s.local.base;
            let target = pt.add(pq.rotate_vec(Vec3::new(b[0] * ps[0], b[1] * ps[1], b[2] * ps[2])));
            if !finite(target) {
                continue;
            }
            if fresh || !s.moving || s.x.sub(target).len() > RESET_DIST {
                s.x = target;
                s.v = Vec3::ZERO;
                s.moving = true;
            }
            // The size under clothes first: the breast's sphere is measured with it.
            if unsafe { pose.local_s(slot) }.is_some_and(|size| s.size.take(size)) {
                let by = if i < 2 { room.breasts } else { room.butt } - 1.0;
                let [x, y, z] = s.size.base;
                unsafe { pose.set_local_s(slot, s.size.put(Vec3::new(x * by, y * by, z * by))) };
            }
            let shape = match self.shapes.get(i).copied().flatten() {
                Some(kids) if ncaps > 0 => unsafe { breast_shape(&pose, kids, slot, pq, ps) },
                _ => None,
            };
            let (k, c) = if i < 2 { breast } else { butt };
            let amount = if i < 2 { cfg.breast } else { cfg.butt };
            // Near hands only: the rest cannot reach the breast in this frame.
            let mut near = [NO_CAPSULE; CAPSULES];
            let mut nnear = 0;
            if let Some(sh) = shape {
                let reach = s.x.sub(target).len() * amount.max(1.0) + push_most + sh.r + 0.05;
                for cap in &caps[..ncaps] {
                    let (bc, br) = cap.bounds();
                    if bc.dist(target.add(sh.off)) < br + reach {
                        near[nnear] = *cap;
                        nnear += 1;
                    }
                }
            }
            let near = &near[..nnear];
            let mut touched = false;
            match shape {
                Some(sh) if nnear > 0 => {
                    touched = swing_touching(s, target, k, c, dt, sh, near, amount, cfg.hand_grip, push_most);
                }
                _ => swing(s, target, k, c, dt),
            }
            let mut off = s.x.sub(target).scale(amount);
            // After the spring: a resting offset never adds momentum.
            if i >= 2 {
                off.z += rear;
            }
            // What is shown stays out of her hands too (bounce near 0, or a second pass in the same frame).
            if let Some(sh) = shape {
                for cap in near {
                    if let Some((n, depth, _)) = touch(target.add(off).add(sh.off), sh.r, cap.now, cap.r, sh.front) {
                        off = off.add(n.scale(depth));
                        touched = true;
                    }
                }
            }
            if again {
                touched |= s.touched;
            } else {
                s.touched = touched;
            }
            if !finite(off) {
                s.moving = false;
                off = Vec3::ZERO;
            }
            let len = off.len();
            let most = match i {
                // A jacket over a top does not swing along: a hand cannot push the breast through it either.
                0 | 1 if room.layered => MAX_OFF_LAYERED,
                0 | 1 if touched => push_most,
                2.. if room.butt < 1.0 => MAX_OFF_COVERED,
                _ => MAX_OFF,
            };
            if touched {
                TOUCHES.fetch_add(1, Ordering::Relaxed);
                DEEPEST.fetch_max((len.min(most) * 100_000.0) as u32, Ordering::Relaxed);
            }
            if len > most {
                off = off.scale(most / len);
            }
            out[i] = off;
            largest = largest.max(len.min(most));
            unsafe { pose.set_local_t(slot, s.local.put(into_parent(off, pq, ps))) };
        }
        for f in &mut self.followers {
            let (Some(slot), Some(pslot)) = (unsafe { pose.slot(f.bone) }, unsafe { pose.slot(f.parent) }) else {
                continue;
            };
            let (Some((pq, _, ps)), Some(now)) = (unsafe { pose.object(pslot) }, unsafe { pose.local_t(slot) }) else {
                continue;
            };
            if f.local.take(now) {
                let add = into_parent(out[f.spring].scale(f.weight), pq, ps);
                unsafe { pose.set_local_t(slot, f.local.put(add)) };
            }
        }
        for &(bone, parent) in &self.chain {
            if let (Some(slot), Some(pslot)) = (unsafe { pose.slot(bone) }, unsafe { pose.slot(parent) }) {
                unsafe { compose_slot(pose.buf, pose.obj, slot, pslot) };
            }
        }
        Some(largest)
    }
}

fn now_s() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Called by the pose hook on whatever thread posed this skeleton.
pub fn on_pose(skel: usize) {
    if skel == 0 {
        return;
    }
    let Some(i) = SKELS.iter().position(|s| s.load(Ordering::Acquire) == skel) else { return };
    let [breasts, butt] = [0, 1].map(|n| f32::from_bits(ROOMS[i][n].load(Ordering::Relaxed)));
    let room = Room { breasts, butt, layered: ROOMS[i][2].load(Ordering::Relaxed) != 0 };
    let mut guard = SETS[i].lock().unwrap_or_else(|e| e.into_inner());
    let Some(set) = guard.as_mut() else { return };
    if let Some(largest) = unsafe { set.pose(skel, now_s(), &config(), room) } {
        HITS.fetch_add(1, Ordering::Relaxed);
        PEAK.fetch_max((largest * 100_000.0) as u32, Ordering::Relaxed);
    }
}

/// Script thread, every scan: the skeletons to put on springs (the played character and her wardrobe stand-in).
pub fn refresh(skels: &[(usize, Room)]) {
    refresh_with(skels, bone_index_from_tag);
}

fn refresh_with(skels: &[(usize, Room)], index_of: impl Fn(usize, u32) -> Option<i32>) {
    for cell in &SKELS {
        let cur = cell.load(Ordering::Acquire);
        if cur != 0 && !skels.iter().any(|s| s.0 == cur) {
            cell.store(0, Ordering::Release);
        }
    }
    for &(skel, room) in skels {
        if !is_valid_ptr(skel) {
            continue;
        }
        let mine = SKELS.iter().position(|c| c.load(Ordering::Acquire) == skel);
        let Some(i) = mine.or_else(|| SKELS.iter().position(|c| c.load(Ordering::Acquire) == 0)) else { return };
        let [breasts, butt] = [(0, room.breasts), (1, room.butt)].map(|(n, v)| ROOMS[i][n].swap(v.to_bits(), Ordering::Relaxed) != v.to_bits());
        let layered = ROOMS[i][2].swap(room.layered.into(), Ordering::Relaxed) != u32::from(room.layered);
        if breasts || butt || layered {
            let jacket = if room.layered { ", jacket over a top" } else { "" };
            tracing::info!("vi_body [skin room]: skel={skel:#x} under its clothes breasts {:.0}%, butt {:.0}%{jacket}", room.breasts * 100.0, room.butt * 100.0);
        }
        // Looked up outside the lock: the posing thread never waits for it. Bones of clothes can arrive late, so
        // the look-up is repeated and a fuller result replaces the old one.
        let Some(mut next) = (unsafe { Set::resolve(skel, |tag| index_of(skel, tag)) }) else { continue };
        let now = now_s();
        let mut guard = SETS[i].lock().unwrap_or_else(|e| e.into_inner());
        if mine.is_some() {
            if let Some(old) = guard.as_mut() {
                if old.layout == next.layout && old.found() == next.found() && old.touch_found() == next.touch_found() {
                    if !old.proven && now - old.bound_s > PROOF_AFTER_S {
                        old.proven = true;
                        drop(guard);
                        tracing::info!(
                            "vi_body [physics]: {} poses since the bones were found, largest swing {:.1} mm, a hand touched a breast in {} poses, farthest push {:.1} mm",
                            HITS.load(Ordering::Relaxed),
                            PEAK.load(Ordering::Relaxed) as f32 / 100.0,
                            TOUCHES.load(Ordering::Relaxed),
                            DEEPEST.load(Ordering::Relaxed) as f32 / 100.0
                        );
                    }
                    continue;
                }
            }
        }
        let (springs, followers) = next.found();
        let (shapes, hand_bones) = next.touch_found();
        next.bound_s = now;
        *guard = Some(next);
        drop(guard);
        SKELS[i].store(skel, Ordering::Release);
        HITS.store(0, Ordering::Relaxed);
        PEAK.store(0, Ordering::Relaxed);
        TOUCHES.store(0, Ordering::Relaxed);
        DEEPEST.store(0, Ordering::Relaxed);
        tracing::info!(
            "vi_body [physics]: skel={skel:#x} {springs}/4 body bones on springs, {followers} clothing bones follow, {shapes}/2 breasts and {hand_bones}/{} hand bones for hand contact, {:?}",
            2 * PER_SIDE,
            config()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin_room::NONE;

    const DT: f64 = 1.0 / 60.0;
    const ID: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    // root 0, chest 1, breasts 2 3, their child 4, butt 5 6, bra under the breast 7, shirt on the chest 8, arm 9
    const PARENTS: [i16; 10] = [-1, 0, 1, 1, 2, 0, 0, 2, 1, 1];
    const LOCAL: [[f32; 3]; 10] = [
        [0.0, 0.0, 1.0], [0.0, 0.0, 0.4], [-0.1, 0.1, 0.0], [0.1, 0.1, 0.0], [0.0, 0.05, 0.0],
        [-0.1, -0.1, -0.1], [0.1, -0.1, -0.1], [0.0, 0.06, 0.0], [-0.1, 0.15, 0.0], [0.3, 0.0, 0.1],
    ];

    fn index_of(tag: u32) -> Option<i32> {
        let shirt = joaat32("GM_U01_C_Spine4_LF");
        let bra = joaat32("GM_BRA_L_Breast01_C");
        match tag {
            t if t == SPRING_TAGS[0] => Some(2),
            t if t == SPRING_TAGS[1] => Some(3),
            t if t == SPRING_TAGS[2] => Some(5),
            t if t == SPRING_TAGS[3] => Some(6),
            t if t == bra => Some(7),
            t if t == shirt => Some(8),
            _ => None,
        }
    }

    /// The memory of one skeleton, laid out like the game's.
    struct Fake {
        skel: Vec<usize>,
        buf: Vec<f32>,
        parents: Vec<i16>,
        locals: Vec<[f32; 3]>,
        _sd0: Vec<usize>,
    }

    impl Fake {
        fn new() -> Self {
            Self::with(&PARENTS, &LOCAL)
        }

        fn with(parents: &[i16], locals: &[[f32; 3]]) -> Self {
            let n = parents.len();
            let parents = parents.to_vec();
            let sd0 = vec![0, 0, 0, 0, 0, 0, 0, 0, parents.as_ptr() as usize];
            let mut buf = vec![0f32; n * 24 + 12 + n];
            // One slot in between stays free, so that bone and slot numbers differ.
            let remap = unsafe { (buf.as_mut_ptr() as *mut u8).add(n * 0x60 + 0x30) as *mut i16 };
            for i in 0..n {
                unsafe { remap.add(i).write((n - 1 - i) as i16) };
            }
            let mut skel = vec![0usize; 0x200 / 8];
            skel[0] = buf.as_ptr() as usize;
            skel[0x18 / 8] = sd0.as_ptr() as usize;
            skel[0x198 / 8] = parents.as_ptr() as usize;
            let mut f = Self { skel, buf, parents, locals: locals.to_vec(), _sd0: sd0 };
            unsafe {
                let p = f.at();
                ((p + 0x1D0) as *mut i32).write(n as i32);
                ((p + 0x1D4) as *mut i32).write(n as i32);
                ((p + 0x1D8) as *mut i32).write(n as i32);
            }
            f.game_pose(0.0, true);
            f
        }

        fn at(&self) -> usize {
            self.skel.as_ptr() as usize
        }

        fn slot(&self, bone: usize) -> usize {
            self.parents.len() - 1 - bone
        }

        fn local(&self, bone: usize) -> [f32; 3] {
            let o = self.slot(bone) * 12 + 4;
            [self.buf[o], self.buf[o + 1], self.buf[o + 2]]
        }

        fn object(&self, bone: usize) -> [f32; 3] {
            let o = (self.parents.len() + 1 + self.slot(bone)) * 12 + 4;
            [self.buf[o], self.buf[o + 1], self.buf[o + 2]]
        }

        /// What the game does: writes the local transforms (or not) and builds the object ones from them.
        /// The chest is turned a quarter about X, so parent space and object space differ.
        fn game_pose(&mut self, up: f32, write_locals: bool) {
            let n = self.parents.len();
            for b in 0..n {
                let s = self.slot(b) * 12;
                if write_locals {
                    let mut t = self.locals[b];
                    if b == 0 {
                        t[2] += up;
                    }
                    let h = std::f32::consts::FRAC_1_SQRT_2;
                    let q = if b == 1 { [h, 0.0, 0.0, h] } else { ID };
                    self.buf[s..s + 4].copy_from_slice(&q);
                    self.buf[s + 4..s + 7].copy_from_slice(&t);
                    self.buf[s + 8..s + 11].copy_from_slice(&[1.0; 3]);
                }
            }
            let buf = self.buf.as_mut_ptr() as usize;
            let obj = buf + (n + 1) * 0x30;
            for b in 0..n {
                if self.parents[b] < 0 {
                    let s = self.slot(b) * 12;
                    let d = (n + 1 + self.slot(b)) * 12;
                    self.buf.copy_within(s..s + 12, d);
                } else {
                    unsafe { compose_slot(buf, obj, self.slot(b), self.slot(self.parents[b] as usize)) };
                }
            }
        }

        fn set(&self) -> Set {
            unsafe { Set::resolve(self.at(), index_of) }.expect("springs")
        }
    }

    fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
    }

    fn bob(t: f64) -> f32 {
        0.03 * (t * 12.0).sin() as f32
    }

    #[test]
    fn tags_are_the_ones_the_bone_sliders_already_use() {
        assert_eq!(SPRING_TAGS, [0xB9F6_05FE, 0x9588_B38E, 0xB2A7_CDA2, 0x3BCC_5A51]);
        assert!(FOLLOWERS.iter().any(|f| f.0 == 0x7833_BBB2 && f.1 == 0));
        assert!(FOLLOWERS.iter().any(|f| f.0 == 0xDA7B_373C && f.1 == 3));
        let mut tags: Vec<u32> = FOLLOWERS.iter().map(|f| f.0).collect();
        tags.sort_unstable();
        tags.dedup();
        assert_eq!(tags.len(), FOLLOWERS.len());
        // Left and right take the same share, and clothes never swing further than the body.
        let shares = |spring: usize| FOLLOWERS.iter().filter(|f| f.1 == spring).map(|f| f.2).collect::<Vec<_>>();
        assert_eq!(shares(0), shares(1));
        assert_eq!(shares(2), shares(3));
        assert!(FOLLOWERS.iter().all(|f| f.2 > 0.0 && f.2 <= 1.0));
    }

    #[test]
    fn body_lags_swings_and_comes_to_rest_exactly_where_the_game_put_it() {
        let mut f = Fake::new();
        let mut set = f.set();
        assert_eq!(set.found(), (4, 1), "the bra hangs from the breast and must not get the swing twice");
        let cfg = BodyPhysicsConfig::default();
        let (mut t, mut peak) = (0.0, 0.0f32);
        for _ in 0..240 {
            t += DT;
            f.game_pose(bob(t), true);
            let rest = f.object(2);
            let shirt = f.object(8);
            let arm = f.object(9);
            let got = unsafe { set.pose(f.at(), t, &cfg, NONE) }.unwrap();
            peak = peak.max(got);
            assert!(got <= MAX_OFF);
            let off = dist(f.object(2), rest);
            assert!((dist(f.object(8), shirt) - off * 0.64).abs() < 1e-5, "the shirt takes its share");
            assert!((dist(f.object(4), f.object(2)) - 0.05).abs() < 1e-5, "children move along");
            assert_eq!(f.object(9), arm, "nothing else moves");
        }
        assert!(peak > 0.005, "largest swing {peak} m");
        for _ in 0..600 {
            t += DT;
            f.game_pose(0.0, true);
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
        }
        assert!(dist(f.local(2), LOCAL[2]) < 1e-5);
    }

    #[test]
    fn breasts_and_butt_have_their_own_softness_and_settling() {
        // How far breast (2) and butt (5) are from their place over time after one jolt.
        let run = |cfg: BodyPhysicsConfig| {
            let mut f = Fake::new();
            let mut set = f.set();
            let mut t = 1.0;
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
            let mut out = Vec::new();
            for _ in 0..90 {
                t += DT;
                f.game_pose(0.02, true);
                let rest = (f.object(2)[2], f.object(5)[2]);
                unsafe { set.pose(f.at(), t, &cfg, NONE) };
                out.push((f.object(2)[2] - rest.0, f.object(5)[2] - rest.1));
            }
            out
        };
        let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6);
        let split = |v: Vec<(f32, f32)>| v.into_iter().unzip::<f32, f32, Vec<_>, Vec<_>>();
        let soft = BodyPhysicsConfig { softness: 1.0, settling: 1.0, butt_softness: 1.0, butt_settling: 1.0, ..Default::default() };
        let (breast, butt) = split(run(soft));
        assert!(same(&breast, &butt), "one value for both feels the same on both");
        let (breast2, butt2) = split(run(BodyPhysicsConfig { butt_softness: 0.0, butt_settling: 0.0, ..soft }));
        assert!(same(&breast, &breast2), "the butt's settings leave the breasts alone");
        assert!(!same(&butt, &butt2));
        let late = |v: &[f32]| v[60..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(late(&butt2) < 1e-4 && late(&butt) > 1e-3, "{} {}", late(&butt2), late(&butt));
        let (breast3, butt3) = split(run(BodyPhysicsConfig { softness: 0.0, settling: 0.0, ..soft }));
        assert!(same(&butt, &butt3) && !same(&breast, &breast3));
    }

    #[test]
    fn swing_is_along_the_movement_whatever_way_the_parent_is_turned() {
        let mut f = Fake::new();
        let mut set = f.set();
        let cfg = BodyPhysicsConfig::default();
        unsafe { set.pose(f.at(), 1.0, &cfg, NONE) };
        f.game_pose(0.02, true);
        let rest = f.object(2);
        unsafe { set.pose(f.at(), 1.0 + DT, &cfg, NONE) };
        let now = f.object(2);
        assert!(now[2] < rest[2] - 0.005, "lags below: {rest:?} {now:?}");
        assert!((now[0] - rest[0]).abs() < 1e-5 && (now[1] - rest[1]).abs() < 1e-5);
    }

    #[test]
    fn a_pose_the_game_does_not_rewrite_never_drifts() {
        let mut f = Fake::new();
        let mut set = f.set();
        let cfg = BodyPhysicsConfig { butt_height_mm: 10.0, ..Default::default() };
        let mut t = 0.0;
        for i in 0..2000 {
            t += DT;
            f.game_pose(0.0, i == 0);
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
        }
        assert!(dist(f.local(2), LOCAL[2]) < 1e-5);
        assert!((f.local(5)[2] - (LOCAL[5][2] + 0.010)).abs() < 1e-5);
    }

    #[test]
    fn second_pass_in_a_frame_puts_the_same_swing_back() {
        let mut f = Fake::new();
        let mut set = f.set();
        let cfg = BodyPhysicsConfig::default();
        let mut t = 0.0;
        for _ in 0..30 {
            t += DT;
            f.game_pose(bob(t), true);
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
            let first = f.object(2);
            for write in [true, false] {
                f.game_pose(bob(t), write);
                unsafe { set.pose(f.at(), t + 0.0005, &cfg, NONE) };
                assert!(dist(f.object(2), first) < 1e-6);
            }
        }
    }

    #[test]
    fn zero_is_the_games_own_motion_and_jumps_do_not_fling() {
        let mut f = Fake::new();
        let mut set = f.set();
        let off = BodyPhysicsConfig { breast: 0.0, butt: 0.0, ..Default::default() };
        let wild = BodyPhysicsConfig { breast: 2.0, butt: 2.0, softness: 1.0, settling: 1.0, ..Default::default() };
        let mut t = 0.0;
        for i in 0..200 {
            t += DT;
            f.game_pose(bob(t), true);
            let rest = f.object(2);
            unsafe { set.pose(f.at(), t, &off, NONE) };
            assert!(dist(f.object(2), rest) < 1e-6);
            // Teleports, hitches, and movement far past what a body does.
            t += if i % 9 == 0 { 0.4 } else { DT };
            f.game_pose(if i % 5 == 0 { 7.0 } else { 0.25 * (i % 2) as f32 }, true);
            let rest = f.object(2);
            let got = unsafe { set.pose(f.at(), t, &wild, NONE) }.unwrap();
            assert!(got.is_finite() && dist(f.object(2), rest) <= MAX_OFF + 1e-5);
        }
    }

    #[test]
    fn a_rebuilt_skeleton_is_left_alone_until_it_is_looked_up_again() {
        let mut f = Fake::new();
        let mut set = f.set();
        let cfg = BodyPhysicsConfig { butt_height_mm: 20.0, ..Default::default() };
        unsafe { ((f.at() + 0x1D4) as *mut i32).write(9) };
        assert!(unsafe { set.pose(f.at(), 1.0, &cfg, NONE) }.is_none());
        assert_eq!(f.local(5), LOCAL[5]);
        f.game_pose(0.0, true);
    }

    #[test]
    fn only_bound_skeletons_move_and_unbound_ones_stop() {
        let mut f = Fake::new();
        let mut other = Fake::new();
        set_config(BodyPhysicsConfig { butt_height_mm: 20.0, ..Default::default() });
        refresh_with(&[(f.at(), NONE)], |_, tag| index_of(tag));
        refresh_with(&[(f.at(), NONE)], |_, tag| index_of(tag));
        on_pose(f.at());
        on_pose(other.at());
        assert!((f.local(5)[2] - LOCAL[5][2] - 0.020).abs() < 1e-5);
        assert_eq!(other.local(5), LOCAL[5]);
        refresh_with(&[], |_, _| None);
        f.game_pose(0.0, true);
        other.game_pose(0.0, true);
        on_pose(f.at());
        assert_eq!(f.local(5), LOCAL[5]);
        // A body that is still streaming in has no springs yet.
        assert!(unsafe { Set::resolve(other.at(), |_| None) }.is_none());
    }

    #[test]
    fn covered_skin_makes_room_without_drift_and_grows_back() {
        let f = Fake::new();
        let mut set = f.set();
        let cfg = BodyPhysicsConfig { breast: 0.0, butt: 0.0, butt_height_mm: 0.0, ..Default::default() };
        let size = |bone: usize| unsafe {
            let p = Pose::read(f.at()).unwrap();
            let slot = p.slot(bone as i32).unwrap();
            (p.local_s(slot).unwrap(), p.object(slot).unwrap().2)
        };
        let room = Room { breasts: 0.92, butt: 0.90, layered: false };
        // The game does not write the pose again in between: the size must not shrink more each time.
        for n in 0..50 {
            unsafe { set.pose(f.at(), 1.0 + f64::from(n) * DT, &cfg, room) }.unwrap();
        }
        let near = |a: [f32; 3], b: f32| a.iter().all(|v| (v - b).abs() < 1e-5);
        for (bone, want) in [(2, 0.92), (3, 0.92), (5, 0.90), (6, 0.90)] {
            assert!(near(size(bone).0, want) && near(size(bone).1, want), "{bone}: {:?}", size(bone));
        }
        // What hangs from the breast comes along, the shirt on the chest does not.
        assert!(near(size(4).1, 0.92) && near(size(8).1, 1.0));
        unsafe { set.pose(f.at(), 2.0, &cfg, NONE) }.unwrap();
        assert!([2, 3, 5, 6].iter().all(|&b| near(size(b).0, 1.0)));
    }

    #[test]
    fn a_covered_butt_swings_less_far() {
        let cfg = BodyPhysicsConfig { breast: 2.0, butt: 2.0, softness: 1.0, butt_softness: 1.0, ..Default::default() };
        let peak = |room: Room| {
            let mut f = Fake::new();
            let mut set = f.set();
            let mut most = 0.0f32;
            for n in 0..90 {
                f.game_pose(0.12 * (n as f32 * 0.35).sin(), true);
                let rest = f.object(5);
                unsafe { set.pose(f.at(), 1.0 + f64::from(n) * DT, &cfg, room) };
                most = most.max(dist(f.object(5), rest));
            }
            most
        };
        let (free, covered) = (peak(NONE), peak(Room { butt: 0.9, ..NONE }));
        assert!(free > MAX_OFF_COVERED + 0.005 && covered <= MAX_OFF_COVERED + 1e-5, "{free} {covered}");
    }

    #[test]
    fn breasts_swing_less_far_under_a_jacket() {
        let cfg = BodyPhysicsConfig { breast: 2.0, butt: 2.0, softness: 1.0, butt_softness: 1.0, ..Default::default() };
        let peak = |room: Room, bone: usize| {
            let mut f = Fake::new();
            let mut set = f.set();
            let mut most = 0.0f32;
            for n in 0..90 {
                f.game_pose(0.12 * (n as f32 * 0.35).sin(), true);
                let rest = f.object(bone);
                unsafe { set.pose(f.at(), 1.0 + f64::from(n) * DT, &cfg, room) };
                most = most.max(dist(f.object(bone), rest));
            }
            most
        };
        let under = Room { layered: true, ..NONE };
        assert!(peak(NONE, 2) > MAX_OFF_LAYERED + 0.005 && peak(under, 2) <= MAX_OFF_LAYERED + 1e-5);
        assert_eq!(peak(NONE, 5), peak(under, 5), "the butt swings as before");
    }

    // ---- Her hands on her breasts --------------------------------------------------------------------------------

    // root 0, chest 1 (turned a quarter about X: in object space the front is -y and up is +z), breasts 2 3, their
    // middle and lower bones 4 5 (left) 6 7 (right), a bra piece on the chest 8, then the left forearm 9, hand 10 and
    // index finger 11-14, hanging from the root so a test can put them anywhere.
    const HPARENTS: [i16; 15] = [-1, 0, 1, 1, 2, 2, 3, 3, 1, 0, 0, 0, 0, 0, 0];
    const HLOCAL: [[f32; 3]; 15] = [
        [0.0, 0.0, 1.0], [0.0, 0.0, 0.4], [-0.07, 0.1, 0.0], [0.07, 0.1, 0.0],
        [0.0, 0.0, 0.0741], [0.0, -0.061, 0.044], [0.0, 0.0, 0.0741], [0.0, -0.061, 0.044],
        [-0.1, 0.1, 0.0], [-0.9, -1.0, 0.0], [-0.7, -1.0, 0.0], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3],
    ];
    const FINGER_R: f32 = 0.009; // F12 -> F13, the piece that crosses the breast

    fn hindex(tag: u32) -> Option<i32> {
        let l = HAND_TAGS[0];
        let pairs = [
            (SPRING_TAGS[0], 2), (SPRING_TAGS[1], 3), (SHAPE_TAGS[0][0], 4), (SHAPE_TAGS[0][1], 5),
            (SHAPE_TAGS[1][0], 6), (SHAPE_TAGS[1][1], 7), (joaat32("GM_BRA_L_Breast01_C"), 8),
            (l[0], 9), (l[1], 10), (l[5], 11), (l[6], 12), (l[7], 13), (l[8], 14),
        ];
        pairs.iter().find(|p| p.0 == tag).map(|p| p.1)
    }

    fn hfake() -> (Fake, Set) {
        let f = Fake::with(&HPARENTS, &HLOCAL);
        let set = unsafe { Set::resolve(f.at(), hindex) }.expect("springs");
        assert_eq!(set.touch_found(), (2, 6));
        (f, set)
    }

    fn add(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
        [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
    }

    fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    /// The left breast's sphere as shown: centre and radius, from the posed bones.
    fn sphere(f: &Fake) -> ([f32; 3], f32) {
        let (full, mid, bot) = (f.object(2), f.object(4), f.object(5));
        let c = add(add(full, sub(mid, full), ALONG_MID), sub(bot, full), ALONG_BOT);
        (c, RADIUS_PER_MID * dist(mid, full))
    }

    /// Puts the index finger level across the front of the left breast, its F12 -> F13 bone at `y` (the front is -y),
    /// `z` above the breast's centre at rest.
    fn finger(f: &mut Fake, y: f32, z: f32) {
        let zc = 1.5 - 0.00933 + z; // centre height at rest
        for (b, x) in [(11, -0.19), (12, -0.13), (13, -0.08), (14, -0.05)] {
            f.locals[b] = [x, y, zc - 1.0];
        }
    }

    /// How far the shown sphere is outside the finger bone that crosses it (negative: inside).
    fn gap(f: &Fake) -> f32 {
        let (c, r) = sphere(f);
        let v = |p: [f32; 3]| Vec3::new(p[0], p[1], p[2]);
        let (p, _) = crate::hand_contact::closest(v(c), v(f.object(13)), v(f.object(14)));
        p.dist(v(c)) - r - FINGER_R
    }

    /// The front of the left breast at rest, in object y.
    fn front() -> f32 {
        let (f, _) = hfake();
        let (c, r) = sphere(&f);
        c[1] - r
    }

    /// Presses the finger `deep` metres into the resting breast over `frames`, holds it as long; returns the time.
    fn press(f: &mut Fake, set: &mut Set, cfg: &BodyPhysicsConfig, room: Room, deep: f32, frames: u32, mut t: f64) -> f64 {
        let (from, to) = (front() - FINGER_R - 0.05, front() - FINGER_R + deep);
        for n in 0..frames * 2 {
            t += DT;
            let u = (n as f32 / frames as f32).min(1.0);
            finger(f, from + (to - from) * u, 0.0);
            f.game_pose(0.0, true);
            unsafe { set.pose(f.at(), t, cfg, room) };
        }
        t
    }

    #[test]
    fn the_fitted_sphere_sits_on_the_breast_bones() {
        let (f, _) = hfake();
        let (c, r) = sphere(&f);
        assert!((r - 0.0711).abs() < 1e-3, "{r}");
        assert!((c[1] - -0.00332).abs() < 1e-4 && (c[2] - 1.49067).abs() < 1e-4, "{c:?}");
    }

    #[test]
    fn a_hand_pushes_the_breast_in_and_it_swings_back_when_it_lets_go() {
        let (mut f, mut set) = hfake();
        let cfg = BodyPhysicsConfig::default();
        let rest = f.object(2);
        let bra_rest = f.object(8);
        let mut t = 1.0;
        let from = front() - FINGER_R - 0.05;
        for n in 0..60 {
            t += DT;
            finger(&mut f, from + 0.075 * (n as f32 / 30.0).min(1.0), 0.0);
            f.game_pose(0.0, true);
            let bra = f.object(8);
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
            assert!(gap(&f) > -0.001, "frame {n}: the finger is {} mm inside", -gap(&f) * 1000.0);
            let pushed = sub(f.object(2), rest);
            assert!((dist(f.object(8), bra) - 0.61 * dist(pushed, [0.0; 3])).abs() < 1e-5, "the bra takes its share");
            assert!(dist(f.object(3), HPOSE_R(&f)) < 1e-6, "the other breast is left alone");
        }
        let pushed = sub(f.object(2), rest);
        assert!(pushed[1] > 0.02 && pushed[1] < cfg.hand_push_mm * 0.001 + 1e-5, "pushed back {:?}", pushed);
        assert!(pushed[0].abs() < 0.004, "{pushed:?}");
        let _ = bra_rest;
        // It lets go: the breast swings out past its place and comes to rest where the game put it.
        finger(&mut f, -0.4, 0.0);
        let mut past = 0.0f32;
        for _ in 0..240 {
            t += DT;
            f.game_pose(0.0, true);
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
            past = past.min(f.object(2)[1] - rest[1]);
        }
        assert!(past < -0.003, "swings past its place on release: {past}");
        assert!(dist(f.object(2), rest) < 1e-4);
    }

    #[allow(non_snake_case)]
    fn HPOSE_R(f: &Fake) -> [f32; 3] {
        // The right breast's place as the game poses it: chest + quarter turn of its local place.
        let c = f.object(1);
        let l = HLOCAL[3];
        [c[0] + l[0], c[1] - l[2], c[2] + l[1]]
    }

    #[test]
    fn the_shown_breast_just_touches_whatever_the_bounce() {
        for amount in [0.0, 0.02, 0.5, 1.0, 2.0] {
            let (mut f, mut set) = hfake();
            let cfg = BodyPhysicsConfig { breast: amount, ..Default::default() };
            press(&mut f, &mut set, &cfg, NONE, 0.025, 30, 1.0);
            let g = gap(&f);
            assert!(g.abs() < 0.001, "bounce {amount}: gap {} mm", g * 1000.0);
        }
    }

    #[test]
    fn hands_off_or_forearms_off_leave_the_breast_alone() {
        let run = |cfg: BodyPhysicsConfig, deep: f32, forearm: bool| {
            let (mut f, mut set) = hfake();
            let mut t = 1.0;
            let mut out = Vec::new();
            for n in 0..60 {
                t += DT;
                finger(&mut f, front() - FINGER_R + deep * (n as f32 / 30.0).min(1.0), 0.0);
                if forearm {
                    // The forearm across her chest, the hand far off to the side.
                    f.locals[9] = [-0.3, front() - 0.03 + 0.02 * (n as f32 / 30.0).min(1.0) - 0.0, 0.49];
                    f.locals[10] = [0.3, f.locals[9][1], 0.49];
                }
                f.game_pose(bob(t) * 0.0, true);
                unsafe { set.pose(f.at(), t, &cfg, NONE) };
                out.push(f.object(2));
            }
            out
        };
        let off = BodyPhysicsConfig { hand_contact: false, ..Default::default() };
        let far = run(BodyPhysicsConfig::default(), -0.3, false);
        assert_eq!(run(off, 0.03, false), far, "hand contact off: the finger passes through");
        let no_forearm = BodyPhysicsConfig { forearm_contact: false, ..Default::default() };
        assert_eq!(run(no_forearm, -0.3, true), far, "forearm off: crossed arms pass through");
        assert_ne!(run(BodyPhysicsConfig::default(), -0.3, true), far, "crossed arms push");
    }

    #[test]
    fn a_second_pass_in_a_frame_does_not_push_again() {
        let (mut f, mut set) = hfake();
        let cfg = BodyPhysicsConfig::default();
        let mut t = 1.0;
        let from = front() - FINGER_R - 0.02;
        for n in 0..40 {
            t += DT;
            finger(&mut f, from + 0.002 * n as f32, 0.0);
            f.game_pose(0.0, true);
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
            let first = f.object(2);
            for write in [true, false] {
                f.game_pose(0.0, write);
                unsafe { set.pose(f.at(), t + 0.0005, &cfg, NONE) };
                assert!(dist(f.object(2), first) < 1e-6, "frame {n}");
            }
        }
    }

    #[test]
    fn a_jacket_and_the_push_limit_cap_how_far_a_hand_goes() {
        let deepest = |cfg: BodyPhysicsConfig, room: Room| {
            let (mut f, mut set) = hfake();
            let rest = f.object(2);
            let t = press(&mut f, &mut set, &cfg, room, 0.08, 20, 1.0);
            let held = dist(f.object(2), rest);
            // Let go at once: no catapult.
            finger(&mut f, -0.5, 0.0);
            let mut peak = 0.0f32;
            let mut t = t;
            for _ in 0..120 {
                t += DT;
                f.game_pose(0.0, true);
                unsafe { set.pose(f.at(), t, &cfg, room) };
                peak = peak.max(dist(f.object(2), rest));
            }
            (held, peak)
        };
        let (held, peak) = deepest(BodyPhysicsConfig::default(), NONE);
        assert!((held - 0.045).abs() < 1e-4 && peak <= MAX_OFF + 1e-5, "{held} {peak}");
        let (held, _) = deepest(BodyPhysicsConfig { hand_push_mm: 10.0, ..Default::default() }, NONE);
        assert!((held - 0.010).abs() < 1e-4, "{held}");
        let (held, peak) = deepest(BodyPhysicsConfig::default(), Room { layered: true, ..NONE });
        assert!(held <= MAX_OFF_LAYERED + 1e-5 && peak <= MAX_OFF_LAYERED + 1e-5, "{held} {peak}");
    }

    #[test]
    fn a_hand_that_jumps_into_the_breast_does_not_fling_it() {
        let (mut f, mut set) = hfake();
        let cfg = BodyPhysicsConfig { breast: 2.0, softness: 1.0, settling: 1.0, ..Default::default() };
        let rest = f.object(2);
        let mut t = 1.0;
        for i in 0..200 {
            t += DT;
            // Far away, then deep in, then away again, every few frames (a cut, a teleport, a bad pose).
            let y = match i % 6 { 0..=2 => -1.5, 3 => front(), _ => front() + 0.05 };
            finger(&mut f, y, 0.0);
            f.game_pose(0.0, true);
            let got = unsafe { set.pose(f.at(), t, &cfg, NONE) }.unwrap();
            assert!(got.is_finite() && dist(f.object(2), rest) <= MAX_OFF + 1e-5);
        }
        finger(&mut f, -1.5, 0.0);
        for _ in 0..600 {
            t += DT;
            f.game_pose(0.0, true);
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
            assert!(dist(f.object(2), rest) <= MAX_OFF + 1e-5);
        }
        assert!(dist(f.object(2), rest) < 1e-3);
    }

    #[test]
    fn a_breast_made_smaller_under_clothes_is_touched_later() {
        // The finger 3 mm into the full-size breast: under clothes at 90% it does not reach.
        let moved = |room: Room| {
            let (mut f, mut set) = hfake();
            let cfg = BodyPhysicsConfig::default();
            let mut t = 1.0;
            unsafe { set.pose(f.at(), t, &cfg, room) };
            let rest = f.object(2);
            for _ in 0..30 {
                t += DT;
                finger(&mut f, front() - FINGER_R + 0.003, 0.0);
                f.game_pose(0.0, true);
                unsafe { set.pose(f.at(), t, &cfg, room) };
            }
            dist(f.object(2), rest)
        };
        assert!(moved(NONE) > 0.002, "{}", moved(NONE));
        assert!(moved(Room { breasts: 0.9, ..NONE }) < 1e-5);
    }

    #[test]
    fn a_hand_sliding_up_takes_the_breast_along_with_grip() {
        let lift = |grip: f32| {
            let (mut f, mut set) = hfake();
            let cfg = BodyPhysicsConfig { hand_grip: grip, ..Default::default() };
            let rest = f.object(2);
            let mut t = press(&mut f, &mut set, &cfg, NONE, 0.01, 10, 1.0);
            let y = front() - FINGER_R + 0.01;
            let mut most = 0.0f32;
            for n in 0..12 {
                t += DT;
                finger(&mut f, y, 0.004 * n as f32);
                f.game_pose(0.0, true);
                unsafe { set.pose(f.at(), t, &cfg, NONE) };
                most = most.max(f.object(2)[2] - rest[2]);
            }
            most
        };
        let (slips, holds) = (lift(0.0), lift(1.0));
        assert!(holds > slips + 0.002, "grip 1 lifts {holds}, grip 0 lifts {slips}");
    }
}
