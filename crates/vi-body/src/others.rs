//! Other people's bodies push her breasts.
//!
//! The script's scan lists who stands near her; the pose hook reads their bones from memory in the same frame as hers
//! and hands the body parts to the same contact as her own hands (`hand_contact.rs`), as capsules in her space.
//!
//! ADULTS ONLY, fixed in the code: only people NPC Reactions' table knows as adults (and no child's clothes), and nothing
//! at all while anybody within `CHILD_M` is a child or cannot be told to be an adult. The same rule as NPC Reactions.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};

use crate::bones::joaat32;
use crate::hand_contact::{Capsule, PIECES};
use crate::rva::Vec3;

/// A child or an unknown this near stops the contact with everybody (metres).
const CHILD_M: f32 = 30.0;
/// People this near (root to root) are listed for contact, the nearest `MOST_PEOPLE` of them.
const NEAR_M: f32 = 2.5;
const MOST_PEOPLE: usize = 6;
/// A part counts when it passes this near her chest (metres, from its middle line to her upper spine).
const REACH_M: f32 = 0.45;
/// Capsule ids below this are her hands'.
pub(crate) const FIRST_ID: usize = PIECES.len() * 2;
/// Parts of others held at once: what is left of the 64 ids.
pub(crate) const SLOTS: usize = 64 - FIRST_ID;
pub(crate) const ALL: usize = 64;
/// Further than this in one pose is a jump, not a movement.
const JUMP_M: f32 = 0.2;
/// The list is dropped when the script's scan has been silent this long (a load, a menu).
const OLD_S: f64 = 1.0;

const BONES: [&str; 20] = [
    "SKEL_Pelvis", "SKEL_Spine1", "SKEL_Spine3", "SKEL_Neck_1", "SKEL_Head",
    "SKEL_L_UpperArm", "SKEL_L_Forearm", "SKEL_L_Hand", "SKEL_L_Finger21", "SKEL_L_Thigh", "SKEL_L_Calf", "SKEL_L_Foot", "SKEL_L_Toe0",
    "SKEL_R_UpperArm", "SKEL_R_Forearm", "SKEL_R_Hand", "SKEL_R_Finger21", "SKEL_R_Thigh", "SKEL_R_Calf", "SKEL_R_Foot",
];
const R_TOE: &str = "SKEL_R_Toe0";
const NBONES: usize = BONES.len() + 1;
/// Her upper spine in `BONES`.
const CHEST: usize = 2;

/// A body part: from bone `a` towards bone `b` (`past` 1 ends on `b`, 2 as far again beyond it), radius `r`.
struct Part {
    a: usize,
    b: usize,
    past: f32,
    r: f32,
    name: &'static str,
}

const fn part(a: usize, b: usize, r: f32, name: &'static str) -> Part {
    Part { a, b, past: 1.0, r, name }
}

const PARTS: [Part; 18] = [
    Part { a: 3, b: 4, past: 1.9, r: 0.095, name: "head" },
    part(2, 3, 0.060, "neck"),
    part(1, 2, 0.120, "chest"),
    part(0, 1, 0.110, "belly"),
    part(3, 5, 0.065, "left shoulder"),
    part(5, 6, 0.048, "left upper arm"),
    part(6, 7, 0.035, "left forearm"),
    part(7, 8, 0.028, "left hand"),
    part(9, 10, 0.075, "left thigh"),
    part(10, 11, 0.052, "left calf"),
    part(11, 12, 0.045, "left foot"),
    part(3, 13, 0.065, "right shoulder"),
    part(13, 14, 0.048, "right upper arm"),
    part(14, 15, 0.035, "right forearm"),
    part(15, 16, 0.028, "right hand"),
    part(17, 18, 0.075, "right thigh"),
    part(18, 19, 0.052, "right calf"),
    part(19, 20, 0.045, "right foot"),
];

pub(crate) fn part_name(id: u8) -> String {
    let slot = (id as usize).saturating_sub(FIRST_ID);
    let part = STATE.try_lock().ok().and_then(|s| s.slots.get(slot).copied().flatten()).map(|s| PARTS[s.1].name);
    format!("someone's {}", part.unwrap_or("body"))
}

/// Model key to "is a grown person", from NPC Reactions' people table (`npc_people.txt`).
static PEOPLE: LazyLock<HashMap<u64, bool>> = LazyLock::new(|| {
    include_str!("npc_people.txt")
        .lines()
        .filter_map(|l| {
            let key = u64::from_str_radix(l.get(..16)?, 16).ok()?;
            let t = l.get(16..20)?.as_bytes();
            Some((key, t[0] != b'k' && matches!(t[2], b'y' | b'm' | b'o' | b'x')))
        })
        .collect()
});

pub(crate) fn known_adult(model: u64, wears_a_childs: bool) -> bool {
    !wears_a_childs
        && PEOPLE.get(&model) == Some(&true)
        && crate::char_people::CHILD_MODELS.binary_search(&model).is_err()
}

/// Somebody the scan saw.
#[derive(Clone, Copy)]
pub(crate) struct Seen {
    pub(crate) ped: usize,
    pub(crate) handle: u32,
    pub(crate) model: u64,
    pub(crate) distance: f32,
}

/// Who may touch her: nobody when anyone near is not a known adult, else the nearest few.
pub(crate) fn who(seen: &[Seen], wears_a_childs: impl Fn(&Seen) -> bool) -> Result<Vec<Seen>, u64> {
    let mut near = Vec::new();
    for s in seen.iter().filter(|s| s.distance < CHILD_M) {
        if !known_adult(s.model, wears_a_childs(s)) {
            return Err(s.model);
        }
        if s.distance < NEAR_M {
            near.push(*s);
        }
    }
    near.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    near.truncate(MOST_PEOPLE);
    Ok(near)
}

/// A person with a skeleton found: where each bone of `BONES` (and the right toe) lies in its pose buffer.
#[derive(Clone, Copy)]
pub(crate) struct Person {
    pub(crate) ped: usize,
    pub(crate) handle: u32,
    pub(crate) skel: usize,
    pub(crate) slot: [Option<u16>; NBONES],
}

/// Where an entity stands: its own right, forward and up, and its place as sector-packed words.
#[derive(Clone, Copy)]
pub(crate) struct Stands {
    pub(crate) axis: [Vec3; 3],
    pub(crate) place: [u32; 4],
}

impl Stands {
    /// The point `p` of its space, in the space of `other`.
    pub(crate) fn to(&self, other: &Stands, p: Vec3) -> Vec3 {
        // Sectors and what is over apart: two large places are never subtracted.
        let gap = |i: usize, shift: u32| {
            let sector = |s: &Stands| f32::from((s.place[3] >> shift) as u16 as i16);
            f32::from_bits(self.place[i]) - f32::from_bits(other.place[i]) + (sector(self) - sector(other)) * crate::rva::SECTOR_SIZE
        };
        let apart = Vec3::new(gap(0, 0), gap(1, 16), f32::from_bits(self.place[2]) - f32::from_bits(other.place[2]));
        let w = apart.add(self.axis[0].scale(p.x)).add(self.axis[1].scale(p.y)).add(self.axis[2].scale(p.z));
        Vec3::new(w.dot(other.axis[0]), w.dot(other.axis[1]), w.dot(other.axis[2]))
    }
}

struct State {
    her: Option<Person>,
    people: Vec<Person>,
    at: f64,
    /// Which person's (handle) which part holds each id, and where it was at the last pose.
    slots: [Option<(u32, usize, [Vec3; 2])>; SLOTS],
    stopped: Option<bool>,
}

static STATE: Mutex<State> = Mutex::new(State { her: None, people: Vec::new(), at: 0.0, slots: [None; SLOTS], stopped: None });

/// Whether somebody has a child's clothes on. Read once a person: it is a walk through everything they wear.
fn in_a_childs(s: &Seen) -> bool {
    static KNOWN: LazyLock<Mutex<HashMap<(usize, u32, u64), bool>>> = LazyLock::new(Default::default);
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&child) = known.get(&(s.ped, s.handle, s.model)) {
        return child;
    }
    let worn = crate::wardrobe_naked::complete_worn_pieces(s.ped);
    let child = worn.iter().any(|w| crate::char_people::CHILD_ITEMS.binary_search(&w.item).is_ok());
    // Nothing read yet (still streaming): ask again.
    if !worn.is_empty() {
        if known.len() >= 4096 {
            known.clear();
        }
        known.insert((s.ped, s.handle, s.model), child);
    }
    child
}

/// Script thread, every scan. `her`: Lucia; `seen`: everyone else who is human.
///
/// The game is asked everything before the lock is taken: the pose hook waits on it.
pub(crate) fn scan(her: Option<(usize, u32)>, seen: &[Seen]) {
    let near = if her.is_some() { who(seen, in_a_childs) } else { Ok(Vec::new()) };
    let stopped = near.as_ref().err().copied();
    let people: Vec<Person> = near.unwrap_or_default().iter().filter_map(|s| find(s.ped, s.handle)).collect();
    let her = her.filter(|_| !people.is_empty()).and_then(|h| find(h.0, h.1));
    if let Some(first) = people.first() {
        check(first);
    }
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    state.at = crate::jiggle::now_s();
    if state.stopped != Some(stopped.is_some()) {
        state.stopped = Some(stopped.is_some());
        match stopped {
            Some(model) => tracing::info!("vi_body [npc contact]: off, somebody near is a child or not known to be an adult (model {model:016X})"),
            None => tracing::info!("vi_body [npc contact]: on"),
        }
    }
    state.people = people;
    state.her = her;
}

/// Every 5 s with somebody near: what a pose costs, and how far their chest read from memory lies from where the game
/// says it is (it should be a few centimetres at most).
fn check(p: &Person) {
    static LAST: Mutex<f64> = Mutex::new(0.0);
    let now = crate::jiggle::now_s();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if now - *last < 5.0 {
        return;
    }
    *last = now;
    let world = Stands { axis: [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 0.0, 1.0)], place: [0; 4] };
    let (Some(at), Some(stands), Some(game)) = (bones(p), stands(p), crate::rva::entity_bone_world_pos(p.ped, joaat32(BONES[CHEST])))
    else {
        return;
    };
    let Some(chest) = at[CHEST] else { return };
    let off = stands.to(&world, chest).dist(game);
    let (poses, ns, parts) = (POSES.swap(0, Relaxed), NANOS.swap(0, Relaxed), MOST.swap(0, Relaxed));
    tracing::info!(
        "vi_body [npc contact]: a chest from memory is {:.0} mm from the game's, up to {parts} parts near her, {:.0} us a pose over {poses} poses",
        off * 1000.0,
        ns as f64 / 1000.0 / poses.max(1) as f64
    );
}

static POSES: AtomicU64 = AtomicU64::new(0);
static NANOS: AtomicU64 = AtomicU64::new(0);
static MOST: AtomicU64 = AtomicU64::new(0);

/// Where the bones of somebody in a scene were once the scene had written them: (skeleton, bones, when).
static SCENE: Mutex<Vec<(usize, [Option<Vec3>; NBONES], f64)>> = Mutex::new(Vec::new());

/// A scene's pose hook, for everybody in the scene. Kept, because at her turn theirs may be half written: the game
/// poses them first and the scene writes over it.
pub(crate) fn posed(skel: usize, now_s: f64) {
    let person = STATE.lock().ok().and_then(|s| s.people.iter().find(|p| p.skel == skel).copied());
    let Some(at) = person.and_then(|p| bones(&p)) else { return };
    let Ok(mut kept) = SCENE.lock() else { return };
    kept.retain(|k| k.0 != skel && now_s - k.2 < OLD_S);
    kept.push((skel, at, now_s));
}

/// Their bones as the scene last left them, else as their pose buffer has them now.
fn theirs_now(p: &Person, now_s: f64) -> Option<[Option<Vec3>; NBONES]> {
    let kept = SCENE.lock().ok().and_then(|k| k.iter().find(|k| k.0 == p.skel && now_s - k.2 < 0.25).map(|k| k.1));
    kept.or_else(|| bones(p))
}

fn find(ped: usize, handle: u32) -> Option<Person> {
    let skel = crate::rva::entity_skeleton(ped)?;
    let pose = unsafe { crate::jiggle::Pose::read(skel) }?;
    let slot = std::array::from_fn(|i| {
        let name = BONES.get(i).copied().unwrap_or(R_TOE);
        let bone = crate::rva::bone_index_from_tag(skel, joaat32(name))?;
        unsafe { pose.slot(bone) }.map(|s| s as u16)
    });
    Some(Person { ped, handle, skel, slot })
}

/// Six words at most from anywhere, without faulting on somebody who has just gone.
fn words<const N: usize>(at: usize) -> Option<[u64; N]> {
    crate::face_mesh::read_words(at, N)?.try_into().ok()
}

fn stands(p: &Person) -> Option<Stands> {
    if words::<1>(p.ped + crate::rva::ENT_HANDLE_OFF)?[0] as u32 != p.handle {
        return None;
    }
    let m = words::<8>(p.ped + crate::rva::ENT_RIGHT_OFF)?;
    let v = |i: usize| Vec3::new(f32::from_bits(m[i] as u32), f32::from_bits((m[i] >> 32) as u32), f32::from_bits(m[i + 1] as u32));
    let place = [m[6] as u32, (m[6] >> 32) as u32, m[7] as u32, (m[7] >> 32) as u32];
    Some(Stands { axis: [v(0), v(2), v(4)], place })
}

/// The bones of a person in their own space, as their pose buffer has them now.
fn bones(p: &Person) -> Option<[Option<Vec3>; NBONES]> {
    let buf = words::<1>(p.skel)?[0] as usize;
    let count = words::<1>(p.skel + 0x1D8)?[0] as u32 as usize;
    if count == 0 || count > 2048 {
        return None;
    }
    // One read for the whole stretch of the buffer they lie in: each read is a call into the system.
    let used = || p.slot.iter().flatten().map(|&s| s as usize).filter(|&s| s < count);
    let (first, last) = (used().min()?, used().max()?);
    let block = crate::face_mesh::read_words(buf + (count + 1) * 0x30 + first * 0x30, (last - first + 1) * 6)?;
    Some(std::array::from_fn(|i| {
        let slot = p.slot[i].filter(|&s| (s as usize) < count)? as usize;
        let t = &block[(slot - first) * 6 + 2..];
        let v = Vec3::new(f32::from_bits(t[0] as u32), f32::from_bits((t[0] >> 32) as u32), f32::from_bits(t[1] as u32));
        (v.x.abs() < 10.0 && v.y.abs() < 10.0 && v.z.abs() < 10.0).then_some(v)
    }))
}

/// The parts of one person in her space, near her `chest`: (how near, part, capsule ends).
fn parts(at: &[Option<Vec3>; NBONES], chest: Vec3) -> impl Iterator<Item = (f32, usize, [Vec3; 2])> {
    PARTS.iter().enumerate().filter_map(move |(k, part)| {
        let (a, b) = (at[part.a]?, at[part.b]?);
        let b = a.add(b.sub(a).scale(part.past));
        let near = crate::hand_contact::closest(chest, a, b).0.dist(chest) - part.r;
        (near < REACH_M).then_some((near, k, [a, b]))
    })
}

/// Keeps a part on the id it had, gives new ones a free id, and fills `out`.
fn place(
    slots: &mut [Option<(u32, usize, [Vec3; 2])>; SLOTS],
    mut found: Vec<(f32, u32, usize, [Vec3; 2])>,
    fresh: bool,
    again: bool,
    out: &mut [Capsule],
) -> usize {
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.truncate(SLOTS.min(out.len()));
    let held = |s: &Option<(u32, usize, [Vec3; 2])>, f: &(f32, u32, usize, [Vec3; 2])| s.is_some_and(|s| s.0 == f.1 && s.1 == f.2);
    let was_slots = *slots;
    for s in slots.iter_mut() {
        if !found.iter().any(|f| held(s, f)) {
            *s = None;
        }
    }
    let mut n = 0;
    for f in &found {
        let Some(i) = slots.iter().position(|s| held(s, f)).or_else(|| slots.iter().position(Option::is_none)) else { break };
        let now = f.3;
        let was = match slots[i] {
            Some((_, _, w)) if !fresh && w[0].dist(now[0]) < JUMP_M && w[1].dist(now[1]) < JUMP_M => w,
            _ => now,
        };
        // A second pass in the same frame sees the same movement.
        let keep = if again && was_slots[i].is_some() { was } else { now };
        slots[i] = Some((f.1, f.2, keep));
        out[n] = Capsule { was, now, r: PARTS[f.2].r, id: (FIRST_ID + i) as u8 };
        n += 1;
    }
    n
}

/// The pose hook, for `skel`: others' body parts in her space. Nothing unless `skel` is the played Lucia's.
pub(crate) fn capsules(skel: usize, now_s: f64, fresh: bool, again: bool, out: &mut [Capsule]) -> usize {
    let Ok(mut state) = STATE.lock() else { return 0 };
    let Some(her) = state.her.filter(|h| h.skel == skel && now_s - state.at < OLD_S) else { return 0 };
    let start = std::time::Instant::now();
    let (Some(mine), Some(my_bones)) = (stands(&her), bones(&her)) else { return 0 };
    let Some(chest) = my_bones[CHEST] else { return 0 };
    let mut found = Vec::new();
    for p in &state.people {
        let (Some(theirs), Some(at)) = (stands(p), theirs_now(p, now_s)) else { continue };
        let at: [Option<Vec3>; NBONES] = std::array::from_fn(|i| at[i].map(|b| theirs.to(&mine, b)));
        found.extend(parts(&at, chest).map(|(near, k, ends)| (near, p.handle, k, ends)));
    }
    let n = place(&mut state.slots, found, fresh, again, out);
    POSES.fetch_add(1, Relaxed);
    NANOS.fetch_add(start.elapsed().as_nanos() as u64, Relaxed);
    MOST.fetch_max(n as u64, Relaxed);
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROWN: u64 = 0x6B13_B6B4_3F95_9856;

    fn seen(model: u64, distance: f32) -> Seen {
        Seen { ped: 0x10000, handle: 1, model, distance }
    }

    #[test]
    fn nobody_touches_while_a_child_or_an_unknown_is_near() {
        assert!(known_adult(GROWN, false));
        assert!(!known_adult(GROWN, true), "a child's clothes");
        assert!(!known_adult(1, false), "not in the table");
        assert!(!known_adult(crate::char_people::CHILD_MODELS[0], false));
        assert!(PEOPLE.values().any(|&a| !a));
        assert_eq!(who(&[seen(GROWN, 1.0)], |_| false).unwrap().len(), 1);
        assert!(who(&[seen(GROWN, 1.0), seen(1, 29.0)], |_| false).is_err());
        assert_eq!(who(&[seen(GROWN, 1.0), seen(1, 31.0)], |_| false).unwrap().len(), 1);
        for (&model, _) in PEOPLE.iter().filter(|p| !*p.1) {
            assert!(who(&[seen(GROWN, 1.0), seen(model, 10.0)], |_| false).is_err());
        }
    }

    #[test]
    fn a_point_of_theirs_lands_in_her_space() {
        let stand = |right: Vec3, forward: Vec3, at: Vec3| Stands {
            axis: [right, forward, Vec3::new(0.0, 0.0, 1.0)],
            place: crate::rva::pack_world_pos(at),
        };
        let x = Vec3::new(1.0, 0.0, 0.0);
        let y = Vec3::new(0.0, 1.0, 0.0);
        // She looks north at a sector's edge; he stands a metre north of her, across it, looking south.
        let her = stand(x, y, Vec3::new(-5000.0, 31.5, 10.0));
        let him = stand(x.scale(-1.0), y.scale(-1.0), Vec3::new(-5000.0, 32.5, 10.0));
        let p = him.to(&her, Vec3::new(0.1, 0.2, 0.3));
        assert!(p.dist(Vec3::new(-0.1, 0.8, 0.3)) < 0.002, "{p:?}");
    }

    fn same_ends(a: [Vec3; 2], b: [Vec3; 2]) -> bool {
        a[0].dist(b[0]) < 1e-6 && a[1].dist(b[1]) < 1e-6
    }

    #[test]
    fn a_part_keeps_its_id_and_knows_where_it_was() {
        let mut slots = [None; SLOTS];
        let mut out = [Capsule { was: [Vec3::ZERO; 2], now: [Vec3::ZERO; 2], r: 0.0, id: 0 }; SLOTS];
        let at = |x: f32| [Vec3::new(x, 0.0, 0.0), Vec3::new(x, 0.0, 0.1)];
        assert_eq!(place(&mut slots, vec![(0.2, 7, 2, at(0.3))], true, false, &mut out), 1);
        let first = out[0].id;
        assert!(first as usize >= FIRST_ID && same_ends(out[0].was, at(0.3)));
        assert_eq!(place(&mut slots, vec![(0.1, 9, 0, at(0.5)), (0.2, 7, 2, at(0.25))], false, false, &mut out), 2);
        let same = out[..2].iter().find(|c| c.id == first).unwrap();
        assert!(same_ends(same.was, at(0.3)) && same_ends(same.now, at(0.25)));
        // The most that fit, nearest first.
        let many: Vec<_> = (0..40).map(|i| (i as f32, i, 0, at(0.0))).collect();
        assert_eq!(place(&mut slots, many, false, false, &mut out), SLOTS);
    }

    /// The tests that set the module's own state take turns.
    static ONE: Mutex<()> = Mutex::new(());

    /// Fake people in this process's memory: entity, skeleton and pose buffer as the hook reads them.
    fn fake(handle: u32, at: Vec3, keep: &mut Vec<Vec<u64>>) -> Person {
        let n = 200usize;
        let mut buf = vec![0u64; (n + 1) * 6 + n * 6 + 8];
        for i in 0..NBONES {
            let base = (n + 1) * 6 + i * 6 + 2;
            buf[base] = (0.01 * i as f32).to_bits() as u64 | ((0.05f32.to_bits() as u64) << 32);
            buf[base + 1] = (1.0 + 0.02 * i as f32).to_bits() as u64;
        }
        let mut skel = vec![0u64; 0x1E0 / 8];
        skel[0] = buf.as_ptr() as u64;
        skel[0x1D8 / 8] = n as u64;
        let mut ped = vec![0u64; 24];
        let base = ped.as_mut_ptr() as *mut u8;
        unsafe {
            base.add(crate::rva::ENT_HANDLE_OFF).cast::<u32>().write_unaligned(handle);
            let m = base.add(crate::rva::ENT_RIGHT_OFF).cast::<[f32; 12]>();
            m.write_unaligned([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]);
            base.add(crate::rva::ENT_POS_OFF).cast::<[u32; 4]>().write_unaligned(crate::rva::pack_world_pos(at));
        }
        let p = Person { ped: ped.as_ptr() as usize, handle, skel: skel.as_ptr() as usize, slot: std::array::from_fn(|i| Some(i as u16)) };
        keep.extend([buf, skel, ped]);
        p
    }

    #[test]
    fn six_people_around_her_are_read_from_memory_quickly() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut keep = Vec::new();
        let her = fake(1, Vec3::new(100.0, 100.0, 5.0), &mut keep);
        let people = (0..6).map(|i| fake(2 + i, Vec3::new(100.0, 100.3 + 0.01 * i as f32, 5.0), &mut keep)).collect();
        *STATE.lock().unwrap() = State { her: Some(her), people, at: 10.0, slots: [None; SLOTS], stopped: None };
        let mut out = [Capsule { was: [Vec3::ZERO; 2], now: [Vec3::ZERO; 2], r: 0.0, id: 0 }; SLOTS];
        assert_eq!(capsules(her.skel + 8, 10.0, false, false, &mut out), 0, "only hers");
        let start = std::time::Instant::now();
        let mut n = 0;
        for _ in 0..1000 {
            n = capsules(her.skel, 10.0, false, false, &mut out);
        }
        println!("six people: {n} parts, {:.1} us a pose", start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(n, SLOTS);
        assert_eq!(capsules(her.skel, 12.0, false, false, &mut out), 0, "a silent script");
    }

    #[test]
    fn a_scene_pose_is_kept_for_them() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut keep = Vec::new();
        let him = fake(9, Vec3::new(0.0, 0.0, 0.0), &mut keep);
        STATE.lock().unwrap().people = vec![him];
        posed(him.skel, 50.0);
        // The game writes over the buffer: the kept pose is still the scene's, until it is old.
        let chest = theirs_now(&him, 50.1).unwrap()[CHEST].unwrap();
        let buf = keep.len() - 3;
        keep[buf].iter_mut().for_each(|w| *w = 0);
        assert!(theirs_now(&him, 50.1).unwrap()[CHEST].unwrap().dist(chest) < 1e-6);
        assert!(theirs_now(&him, 51.0).unwrap()[CHEST].unwrap().dist(chest) > 0.5);
        STATE.lock().unwrap().people.clear();
    }

    #[test]
    fn parts_far_from_her_chest_are_left_out() {
        let mut at = [None; NBONES];
        at[1] = Some(Vec3::new(0.0, 0.3, 1.1));
        at[2] = Some(Vec3::new(0.0, 0.3, 1.35));
        at[18] = Some(Vec3::new(0.0, 0.3, 0.5));
        at[19] = Some(Vec3::new(0.0, 0.3, 0.1));
        let near: Vec<_> = parts(&at, Vec3::new(0.0, 0.0, 1.3)).collect();
        assert_eq!(near.len(), 1);
        assert_eq!(PARTS[near[0].1].name, "chest");
    }
}
