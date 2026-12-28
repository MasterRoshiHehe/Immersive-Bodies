//! Face shape, the part that is on bones: head size, eyes, ears, teeth, neck (`body_core::face_shape`).
//!
//! The rest of the face (jaw, chin, cheeks, nose, lips) is not on bones, see `face_mesh`. Controls, bones and the way a
//! control is turned into a bone's own space are Modmee's (`source/src/sculpt.inc`, GPL-3.0-or-later).
//!
//! Runs like `jiggle`, behind the pose hook on the finished pose: the offset goes on top of the value the game gave the
//! bone, and everything that hangs from a moved bone is placed again. A bone the game does not animate keeps what was
//! written last, so a slider that goes back to its start writes the game's own value once more before the bone is let go.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use body_core::face_shape::{self, BoneMove, FACE_CONTROLS, FaceShape, How};

use crate::bones::{Quat, compose_slot, joaat32};
use crate::jiggle::{Base, Layout, Pose, into_parent};
use crate::rva::{Vec3, bone_index_from_tag, is_valid_ptr, rd};

/// The played character, the stand-in in the wardrobe, and one more while a body is being exchanged.
const MAX_SETS: usize = 3;

static SKELS: [AtomicUsize; MAX_SETS] = [const { AtomicUsize::new(0) }; MAX_SETS];
static SETS: [Mutex<Option<Set>>; MAX_SETS] = [const { Mutex::new(None) }; MAX_SETS];

/// The bones the directions of the head are taken from.
#[derive(Clone, Copy, PartialEq)]
struct Guide {
    left_eye: i32,
    right_eye: i32,
    head: i32,
    neck: i32,
}

struct Moved {
    bone: i32,
    parent: i32,
    place: Base,
    size: Base,
    /// `(how, amount, the second bone of a pair)`
    by: Vec<(BoneMove, f32, bool)>,
}

struct Set {
    layout: Layout,
    guide: Guide,
    bones: Vec<Moved>,
    /// Every bone that is moved and everything that hangs from one, parents first: `(bone, parent)`.
    chain: Vec<(i32, i32)>,
    neutral: bool,
    /// Neutral, and every bone has the game's value again.
    rested: bool,
}

/// Side (to her left), up and forward of the head, in the skeleton's own space.
struct Axes {
    side: Vec3,
    up: Vec3,
    forward: Vec3,
}

fn unit(v: Vec3) -> Option<Vec3> {
    let l = v.len();
    (l.is_finite() && l > 1e-6).then(|| v.scale(1.0 / l))
}

impl Axes {
    fn from(left_eye: Vec3, right_eye: Vec3, head: Vec3, neck: Vec3) -> Option<Self> {
        let side = unit(left_eye.sub(right_eye))?;
        let up = head.sub(neck);
        let up = unit(up.sub(side.scale(up.dot(side))))?;
        let forward = side.cross(up);
        let eyes = left_eye.add(right_eye).scale(0.5).sub(head);
        let forward = if forward.dot(eyes) < 0.0 { forward.scale(-1.0) } else { forward };
        Some(Self { side, up, forward })
    }
}

/// The own axis of a bone turned by `q` that lies closest to `dir`.
fn nearest_axis(q: Quat, dir: Vec3) -> usize {
    let along = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)]
        .map(|a| q.rotate_vec(a).dot(dir).abs());
    if along[0] >= along[1] && along[0] >= along[2] { 0 } else if along[1] >= along[2] { 1 } else { 2 }
}

unsafe fn local_scale(pose: &Pose, slot: usize) -> Option<[f32; 3]> {
    unsafe { rd::<[f32; 3]>(pose.buf + slot * 0x30 + 0x20) }
}

unsafe fn set_local_scale(pose: &Pose, slot: usize, s: [f32; 3]) {
    unsafe { ((pose.buf + slot * 0x30 + 0x20) as *mut [f32; 3]).write_unaligned(s) };
}

impl Set {
    /// `None` while the skeleton has no face to steer by (still streaming in, or a far body's low detail).
    /// `held`: bones moved until now. They stay in, so that they get the game's value back.
    unsafe fn resolve(
        skel: usize, shape: &FaceShape, held: &[(i32, i32)], index_of: impl Fn(u32) -> Option<i32>,
    ) -> Option<Self> {
        let layout = unsafe { Layout::read(skel) }?;
        let find = |name: &str| index_of(joaat32(name)).filter(|&b| b >= 0 && b < layout.total);
        let guide = Guide {
            left_eye: find("fb_l_eyeball")?,
            right_eye: find("fb_r_eyeball")?,
            head: find("skel_head")?,
            neck: find("skel_neck1")?,
        };
        let start = |bone, parent| Moved {
            bone, parent, place: Base::default(), size: Base::default(), by: Vec::new(),
        };
        let mut bones: Vec<Moved> = held.iter().map(|&(bone, parent)| start(bone, parent)).collect();
        for c in FACE_CONTROLS {
            let How::Bones { bones: names, count, how } = c.how else { continue };
            let v = face_shape::value(shape, c);
            if v == 0.0 {
                continue;
            }
            for (i, name) in names[..count].iter().enumerate() {
                let Some(bone) = find(name) else { continue };
                let parent = unsafe { layout.parent(bone) };
                if parent < 0 {
                    continue;
                }
                let at = bones.iter().position(|m| m.bone == bone).unwrap_or_else(|| {
                    bones.push(start(bone, parent));
                    bones.len() - 1
                });
                bones[at].by.push((how, v, i == 1));
            }
        }
        bones.sort_by_key(|m| m.bone);

        let mut moved = vec![false; layout.total as usize];
        for m in &bones {
            moved[m.bone as usize] = true;
        }
        let mut chain = Vec::new();
        for bone in 0..layout.total {
            let parent = unsafe { layout.parent(bone) };
            if parent >= 0 && (moved[bone as usize] || moved[parent as usize]) {
                moved[bone as usize] = true;
                chain.push((bone, parent));
            }
        }
        let neutral = bones.iter().all(|m| m.by.is_empty());
        Some(Self { layout, guide, bones, chain, neutral, rested: false })
    }

    /// One pose of this skeleton, after the game, the bone sliders and the body physics finished it.
    unsafe fn pose(&mut self, skel: usize) -> Option<()> {
        if unsafe { Layout::read(skel) } != Some(self.layout) {
            return None;
        }
        let pose = unsafe { Pose::read(skel) }?;
        let place = |bone: i32| unsafe { pose.object(pose.slot(bone)?) }.map(|o| o.1);
        let g = self.guide;
        let axes = Axes::from(place(g.left_eye)?, place(g.right_eye)?, place(g.head)?, place(g.neck)?)?;

        for m in &mut self.bones {
            let (Some(slot), Some(pslot)) = (unsafe { pose.slot(m.bone) }, unsafe { pose.slot(m.parent) }) else {
                continue;
            };
            let (Some((q, ..)), Some((pq, _, ps)), Some(t), Some(s)) = (
                unsafe { pose.object(slot) },
                unsafe { pose.object(pslot) },
                unsafe { pose.local_t(slot) },
                unsafe { local_scale(&pose, slot) },
            ) else {
                continue;
            };
            if !m.place.take(t) || !m.size.take(s) {
                continue;
            }
            let mut off = Vec3::ZERO;
            let mut size = [1.0f32; 3];
            for &(how, v, right) in &m.by {
                match how {
                    BoneMove::ScaleAll => size.iter_mut().for_each(|s| *s *= 1.0 + v),
                    BoneMove::ScaleSide => size[nearest_axis(q, axes.side)] *= 1.0 + v,
                    BoneMove::ScaleUp => size[nearest_axis(q, axes.up)] *= 1.0 + v,
                    BoneMove::ScaleForward => size[nearest_axis(q, axes.forward)] *= 1.0 + v,
                    BoneMove::Side => off = off.add(axes.side.scale(if right { -v } else { v })),
                    BoneMove::Up => off = off.add(axes.up.scale(v)),
                    BoneMove::Forward => off = off.add(axes.forward.scale(v)),
                    BoneMove::Back => off = off.add(axes.forward.scale(-v)),
                }
            }
            let b = m.size.base;
            let grow = Vec3::new(b[0] * (size[0] - 1.0), b[1] * (size[1] - 1.0), b[2] * (size[2] - 1.0));
            unsafe {
                pose.set_local_t(slot, m.place.put(into_parent(off, pq, ps)));
                set_local_scale(&pose, slot, m.size.put(grow));
            }
        }
        for &(bone, parent) in &self.chain {
            if let (Some(slot), Some(pslot)) = (unsafe { pose.slot(bone) }, unsafe { pose.slot(parent) }) {
                unsafe { compose_slot(pose.buf, pose.obj, slot, pslot) };
            }
        }
        self.rested = self.neutral;
        Some(())
    }
}

/// Called by the pose hook on whatever thread posed this skeleton.
pub fn on_pose(skel: usize) {
    if skel == 0 {
        return;
    }
    let Some(i) = SKELS.iter().position(|s| s.load(Ordering::Acquire) == skel) else { return };
    if let Some(set) = SETS[i].lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        unsafe { set.pose(skel) };
    }
}

/// Script thread, every scan: the skeletons of the characters with a face shape, and the shape of each.
pub fn refresh(faces: &[(usize, FaceShape)]) {
    refresh_with(faces, bone_index_from_tag);
}

fn refresh_with(faces: &[(usize, FaceShape)], index_of: impl Fn(usize, u32) -> Option<i32>) {
    for cell in &SKELS {
        let cur = cell.load(Ordering::Acquire);
        if cur != 0 && !faces.iter().any(|(s, _)| *s == cur) {
            cell.store(0, Ordering::Release);
        }
    }
    for (skel, shape) in faces {
        if !is_valid_ptr(*skel) {
            continue;
        }
        let wanted = FACE_CONTROLS
            .iter()
            .any(|c| matches!(c.how, How::Bones { .. }) && face_shape::value(shape, c) != 0.0);
        let mine = SKELS.iter().position(|c| c.load(Ordering::Acquire) == *skel);
        if mine.is_none() && !wanted {
            continue;
        }
        let Some(i) = mine.or_else(|| SKELS.iter().position(|c| c.load(Ordering::Acquire) == 0)) else { return };
        let lock = || SETS[i].lock().unwrap_or_else(|e| e.into_inner());
        let layout = unsafe { Layout::read(*skel) };
        let held: Vec<(i32, i32)> = {
            let mut guard = lock();
            match guard.as_ref().filter(|old| mine.is_some() && Some(old.layout) == layout) {
                Some(old) if old.rested && !wanted => {
                    *guard = None;
                    SKELS[i].store(0, Ordering::Release);
                    continue;
                }
                Some(old) => old.bones.iter().map(|m| (m.bone, m.parent)).collect(),
                None => Vec::new(),
            }
        };
        // Looked up outside the lock: the posing thread never waits for it.
        let Some(mut next) = (unsafe { Set::resolve(*skel, shape, &held, |tag| index_of(*skel, tag)) }) else {
            continue;
        };
        let count = next.bones.len();
        let mut guard = lock();
        if let Some(old) = guard.as_ref().filter(|old| mine.is_some() && old.layout == next.layout) {
            for m in &mut next.bones {
                if let Some(o) = old.bones.iter().find(|o| o.bone == m.bone) {
                    (m.place, m.size) = (o.place, o.size);
                }
            }
        }
        let first = mine.is_none().then_some(count);
        *guard = Some(next);
        drop(guard);
        SKELS[i].store(*skel, Ordering::Release);
        if let Some(n) = first {
            tracing::info!("vi_body [face]: skel={skel:#x} shaped by {n} bones");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use body_core::face_shape::{control, set_value};

    // root 0, neck 1, skel_head 2, bm_head 3, eyes 4 5, left iris 6, hand 7
    const NAMES: [&str; 8] =
        ["root", "skel_neck1", "skel_head", "bm_head", "fb_l_eyeball", "fb_r_eyeball", "fb_l_iris", "hand"];
    const PARENTS: [i16; 8] = [-1, 0, 1, 2, 3, 3, 4, 0];
    const N: usize = 8;
    const LOCAL: [[f32; 3]; N] = [
        [0.0, 0.0, 1.0], [0.0, 0.0, 0.5], [0.0, 0.0, 0.1], [0.0, 0.0, 0.02], [0.03, -0.08, 0.05],
        [-0.03, -0.08, 0.05], [0.0, -0.01, 0.0], [0.4, 0.0, 0.0],
    ];

    fn index_of(tag: u32) -> Option<i32> {
        NAMES.iter().position(|n| joaat32(n) == tag).map(|i| i as i32)
    }

    /// The memory of one skeleton, laid out like the game's. The bone `bm_head` is turned a quarter about X.
    struct Fake {
        skel: Vec<usize>,
        buf: Vec<f32>,
        _parents: Vec<i16>,
        _sd0: Vec<usize>,
    }

    impl Fake {
        fn new() -> Self {
            let parents = PARENTS.to_vec();
            let sd0 = vec![0, 0, 0, 0, 0, 0, 0, 0, parents.as_ptr() as usize];
            let mut buf = vec![0f32; N * 24 + 12 + N];
            let remap = unsafe { (buf.as_mut_ptr() as *mut u8).add(N * 0x60 + 0x30) as *mut i16 };
            for i in 0..N {
                unsafe { remap.add(i).write((N - 1 - i) as i16) };
            }
            let mut skel = vec![0usize; 0x200 / 8];
            skel[0] = buf.as_ptr() as usize;
            skel[0x18 / 8] = sd0.as_ptr() as usize;
            skel[0x198 / 8] = parents.as_ptr() as usize;
            let mut f = Self { skel, buf, _parents: parents, _sd0: sd0 };
            for off in [0x1D0, 0x1D4, 0x1D8] {
                unsafe { ((f.at() + off) as *mut i32).write(N as i32) };
            }
            f.game_pose(true);
            f
        }

        fn at(&self) -> usize {
            self.skel.as_ptr() as usize
        }

        fn game_pose(&mut self, write_locals: bool) {
            let h = std::f32::consts::FRAC_1_SQRT_2;
            for b in 0..N {
                let s = (N - 1 - b) * 12;
                if write_locals {
                    let q = match b {
                        3 => [h, 0.0, 0.0, h],
                        4 | 5 => [-h, 0.0, 0.0, h],
                        _ => [0.0, 0.0, 0.0, 1.0],
                    };
                    // The eyes hang from a turned bone: their place in its space is turned back.
                    let [x, y, z] = LOCAL[b];
                    let t = if b == 4 || b == 5 { [x, z, -y] } else { [x, y, z] };
                    self.buf[s..s + 4].copy_from_slice(&q);
                    self.buf[s + 4..s + 7].copy_from_slice(&t);
                    self.buf[s + 8..s + 11].copy_from_slice(&[1.0; 3]);
                }
            }
            let buf = self.buf.as_mut_ptr() as usize;
            for b in 0..N {
                let s = N - 1 - b;
                if PARENTS[b] < 0 {
                    self.buf.copy_within(s * 12..s * 12 + 12, (N + 1 + s) * 12);
                } else {
                    unsafe { compose_slot(buf, buf + (N + 1) * 0x30, s, N - 1 - PARENTS[b] as usize) };
                }
            }
        }

        fn part(&self, bone: usize, at: usize) -> [f32; 3] {
            let o = (N + 1 + N - 1 - bone) * 12 + at;
            [self.buf[o], self.buf[o + 1], self.buf[o + 2]]
        }

        fn object(&self, bone: usize) -> [f32; 3] {
            self.part(bone, 4)
        }

        fn size(&self, bone: usize) -> [f32; 3] {
            self.part(bone, 8)
        }
    }

    fn shape(values: &[(&str, f32)]) -> FaceShape {
        let mut s = FaceShape::new();
        for (id, v) in values {
            set_value(&mut s, control(id).unwrap(), *v);
        }
        s
    }

    fn near(a: [f32; 3], b: [f32; 3]) {
        assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-5), "{a:?} {b:?}");
    }

    #[test]
    fn eyes_move_apart_up_and_forward_with_what_hangs_from_them() {
        let mut f = Fake::new();
        let (l, r, iris) = (f.object(4), f.object(5), f.object(6));
        near(l, [0.03, -0.08, 1.67]);
        let s = shape(&[("eye_o", 0.002), ("eye_u", 0.003), ("eye_f", 0.004)]);
        let mut set = unsafe { Set::resolve(f.at(), &s, &[], index_of) }.unwrap();
        // Again and again, with and without the game writing the bones: always the same place, no drift.
        for write in [true, true, false, false, true] {
            f.game_pose(write);
            unsafe { set.pose(f.at()) }.unwrap();
            near(f.object(4), [l[0] + 0.002, l[1] - 0.004, l[2] + 0.003]);
            near(f.object(5), [r[0] - 0.002, r[1] - 0.004, r[2] + 0.003]);
            near(f.object(6), [iris[0] + 0.002, iris[1] - 0.004, iris[2] + 0.003]);
        }
    }

    #[test]
    fn the_head_grows_along_its_own_axes() {
        let f = Fake::new();
        let hand = f.object(7);
        let mut set = unsafe { Set::resolve(f.at(), &shape(&[("head_h", 0.10)]), &[], index_of) }.unwrap();
        unsafe { set.pose(f.at()) }.unwrap();
        // Turned a quarter about X, the bone's own Z looks forward and its Y up.
        near(f.size(3), [1.0, 1.1, 1.0]);
        near(f.object(4), [0.03, -0.08, 1.62 + 0.05 * 1.1]);
        near(f.object(7), hand);
    }

    #[test]
    fn a_slider_at_its_start_gives_the_bone_back() {
        let mut f = Fake::new();
        let rest: Vec<_> = (0..N).map(|b| (f.object(b), f.size(b))).collect();
        let look = |_: usize, tag: u32| index_of(tag);
        let full = shape(&[("eye_s", 0.12), ("eye_u", 0.004), ("head_w", -0.15)]);
        refresh_with(&[(f.at(), full.clone())], look);
        on_pose(f.at());
        near(f.size(5), [1.12 * 0.85, 1.12, 1.12]);
        // Fewer sliders, and the game does not write the bones: the ones let go are as before.
        refresh_with(&[(f.at(), shape(&[("eye_u", 0.004)]))], look);
        f.game_pose(false);
        on_pose(f.at());
        near(f.size(3), rest[3].1);
        near(f.size(5), rest[5].1);
        refresh_with(&[(f.at(), FaceShape::new())], look);
        f.game_pose(false);
        on_pose(f.at());
        for b in 0..N {
            near(f.object(b), rest[b].0);
            near(f.size(b), rest[b].1);
        }
        refresh_with(&[(f.at(), FaceShape::new())], look);
        assert!(SKELS.iter().all(|s| s.load(Ordering::Acquire) != f.at()));
    }

    #[test]
    fn a_body_without_a_face_is_left_alone() {
        let f = Fake::new();
        let s = shape(&[("eye_s", 0.1)]);
        assert!(unsafe { Set::resolve(f.at(), &s, &[], |t| index_of(t).filter(|b| *b != 5)) }.is_none());
        // No bone for the iris on the right, none for the ears.
        let s = shape(&[("iris_s", 0.2), ("ear_s", 0.2)]);
        assert_eq!(unsafe { Set::resolve(f.at(), &s, &[], index_of) }.unwrap().bones.len(), 1);
    }
}
