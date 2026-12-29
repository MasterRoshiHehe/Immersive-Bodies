//! No body physics here: only how a skeleton's pose is read and written, for the face (`face_bones.rs`).

use body_core::BodyPhysicsConfig;

use crate::bones::{Quat, get_bone_parent};
use crate::rva::{Vec3, is_valid_ptr, rd};
use crate::skin_room::Room;

const MAX_BONES: i32 = 4096;

pub const SWING_RANGE: (f32, f32) = BodyPhysicsConfig::SWING_RANGE;
pub const WEIGHT_RANGE: (f32, f32) = BodyPhysicsConfig::WEIGHT_RANGE;
pub const TOPS_RANGE: (f32, f32) = BodyPhysicsConfig::TOPS_RANGE;
pub const SAG_RANGE: (f32, f32) = BodyPhysicsConfig::SAG_RANGE;

pub fn config() -> BodyPhysicsConfig {
    BodyPhysicsConfig::default()
}

pub fn set_config(_: BodyPhysicsConfig) {}

pub fn at_once() -> bool {
    false
}

pub fn show_at_once(_: bool) {}

pub fn refresh(_: &[(usize, Room)]) {}

pub fn on_pose(_: usize) {}

/// An offset in the skeleton's own space, in the space of a bone whose parent has this object transform.
pub(crate) fn into_parent(off: Vec3, q: Quat, scale: [f32; 3]) -> Vec3 {
    let r = q.conj().rotate_vec(off);
    let div = |v: f32, s: f32| if s.abs() > 1e-3 { v / s } else { 0.0 };
    Vec3::new(div(r.x, scale[0]), div(r.y, scale[1]), div(r.z, scale[2]))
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

    /// The places of all slots in the skeleton's own space as they are in memory, six words each, and how many.
    pub(crate) fn whole(&self) -> Option<(Vec<u64>, usize)> {
        let n = self.slots as usize;
        Some((crate::face_mesh::read_words(self.obj, n * 6)?, n))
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

    /// Turn of a slot against its parent, exactly as stored.
    pub(crate) unsafe fn local_q_raw(&self, slot: usize) -> Option<[f32; 4]> {
        unsafe { rd::<[f32; 4]>(self.buf + slot * 0x30) }
    }

    pub(crate) unsafe fn set_local_q(&self, slot: usize, q: [f32; 4]) {
        unsafe { (self.buf as *mut u8).add(slot * 0x30).cast::<[f32; 4]>().write_unaligned(q) };
    }

    pub(crate) unsafe fn set_local_t(&self, slot: usize, t: [f32; 3]) {
        unsafe { ((self.buf + slot * 0x30 + 0x10) as *mut [f32; 3]).write_unaligned(t) };
    }
}
