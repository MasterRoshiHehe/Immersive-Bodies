//! Room for her arms: with bigger breasts the game's poses leave her upper arms in her own side, by up to 2 cm over the
//! upper half of the arm, and what she wears there comes out through the arm. No cloth can help that. So the elbow gives
//! way, around the line from her shoulder to her wrist: shoulder and hand stay where the game has them.
//! How far is in `arm_bend.rs`, where her sides are in `arm_side.rs`.
//!
//! With crossed arms the elbows go out to her sides, further the bigger her breasts are (`arm_cross.rs`), hands and all.
//!
//! Other than that only arms that hang down while she stands or walks. `physics.json`, `"arm_room": false` switches it off.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use crate::arm_bend::{Arm, between, eased, free};
use crate::arm_cross::{Limb, apart as elbows_apart, crossed, room};
use crate::arm_side::{SIDE_BONES, SIDES};
use crate::bones::{Quat, compose_slot, joaat32};
use crate::hand_contact::Frame;
use crate::jiggle::{Layout, Pose, Turn};
use crate::rva::Vec3;

const ARMS: [[u32; 3]; 2] = [
    [joaat32("SKEL_L_UpperArm"), joaat32("SKEL_L_Forearm"), joaat32("SKEL_L_Hand")],
    [joaat32("SKEL_R_UpperArm"), joaat32("SKEL_R_Forearm"), joaat32("SKEL_R_Hand")],
];
const LEGS: [[u32; 2]; 2] =
    [[joaat32("SKEL_L_Thigh"), joaat32("SKEL_L_Calf")], [joaat32("SKEL_R_Thigh"), joaat32("SKEL_R_Calf")]];
/// Two passes this close together are the same picture: the arm is where it was.
const SAME: f64 = 0.002;
/// After a longer gap than this it starts anew.
const GAP: f64 = 0.5;
/// The elbows of crossed arms go out and back in about this many seconds.
const CROSSES: f32 = 0.15;

/// Farthest an elbow went (1/10 mm) and poses in which one was moved, for the log.
static FARTHEST: AtomicU32 = AtomicU32::new(0);
static MOVED: AtomicUsize = AtomicUsize::new(0);

pub(crate) struct Room {
    layout: Layout,
    arms: [[i32; 3]; 2],
    up: [i32; 2],
    legs: [[i32; 2]; 2],
    side: [i32; SIDE_BONES.len()],
    /// The bones that hang on each upper arm but not on its hand, with what they hang on, parents first.
    chain: [Vec<(i32, i32)>; 2],
    /// The hand and what hangs on that.
    hand: [Vec<(i32, i32)>; 2],
    /// Between her shoulders: its x is up her chest and its y to the front. -1: a body without it.
    chest: i32,
    turns: [[Turn; 3]; 2],
    by: [f32; 2],
    /// How far the elbows of arms that lie across go out now, metres.
    ahead: f32,
    /// How far each arm lies across in front of her now, 0..1.
    across: [f32; 2],
    carried: [bool; 2],
    at: f64,
}

/// How big her breasts are, 1 the game's own.
static SIZE: AtomicU32 = AtomicU32::new(1f32.to_bits());
pub(crate) fn breasts_are(size: f32) {
    SIZE.store(size.to_bits(), Ordering::Relaxed);
}

fn arr(v: Vec3) -> [f32; 3] {
    [v.x, v.y, v.z]
}

fn quat(q: [f32; 4]) -> Quat {
    Quat::from_arr(q).normalize()
}

impl Room {
    /// Looks the bones up. `None` for a body without them.
    pub(crate) unsafe fn resolve(skel: usize, index_of: impl Fn(u32) -> Option<i32>) -> Option<Self> {
        let layout = unsafe { Layout::read(skel) }?;
        let find = |tag: u32| index_of(tag).filter(|&b| b >= 0 && b < layout.total);
        let mut arms = [[0; 3]; 2];
        let mut legs = [[0; 2]; 2];
        for k in 0..2 {
            for (to, tag) in arms[k].iter_mut().zip(ARMS[k]) {
                *to = find(tag)?;
            }
            for (to, tag) in legs[k].iter_mut().zip(LEGS[k]) {
                *to = find(tag)?;
            }
        }
        let up = arms.map(|a| unsafe { layout.parent(a[0]) });
        let whole = arms.iter().all(|a| unsafe { layout.parent(a[1]) == a[0] && layout.parent(a[2]) == a[1] });
        if !whole || up.iter().any(|&u| u < 0) {
            return None;
        }
        let chain = arms.map(|[upper, _, hand]| {
            let mut hangs = vec![false; layout.total as usize];
            let mut all = Vec::new();
            for b in 0..layout.total {
                let parent = unsafe { layout.parent(b) };
                if b != hand && (b == upper || (parent >= 0 && hangs[parent as usize])) {
                    hangs[b as usize] = true;
                    all.push((b, parent));
                }
            }
            all
        });
        let hand = arms.map(|[_, _, hand]| {
            let mut hangs = vec![false; layout.total as usize];
            let mut all = Vec::new();
            for b in 0..layout.total {
                let parent = unsafe { layout.parent(b) };
                if b == hand || (parent >= 0 && hangs[parent as usize]) {
                    hangs[b as usize] = true;
                    all.push((b, parent));
                }
            }
            all
        });
        let side = SIDE_BONES.map(|t| find(t).unwrap_or(-1));
        let chest = find(joaat32("SKEL_Spine4")).unwrap_or(-1);
        Some(Self { layout, arms, up, legs, side, chain, hand, chest, turns: Default::default(), by: [0.0; 2], ahead: 0.0, across: [0.0; 2], carried: [false; 2], at: f64::MIN })
    }

    pub(crate) fn same_as(&self, o: &Self) -> bool {
        self.layout == o.layout && self.arms == o.arms && self.side == o.side && self.chain == o.chain && self.chest == o.chest
    }

    /// Moves the elbows of this pose. `on`: whether they may.
    pub(crate) unsafe fn pose(&mut self, skel: usize, now: f64, on: bool) {
        if !on && self.by == [0.0; 2] && self.across == [0.0; 2] {
            return;
        }
        if unsafe { Layout::read(skel) } != Some(self.layout) {
            return;
        }
        let Some(pose) = (unsafe { Pose::read(skel) }) else { return };
        let since = now - self.at;
        if !(0.0..GAP).contains(&since) {
            self.by = [0.0; 2];
            self.across = [0.0; 2];
        }
        let again = (0.0..SAME).contains(&since);
        if !again {
            self.at = now;
        }
        // The arms as the game has them: where it left our turns, from the turns it had before.
        let mut had = [None; 2];
        for k in 0..2 {
            had[k] = unsafe { self.arm(&pose, k) };
        }
        let [Some(left), Some(right)] = had else { return };
        let place = |b: i32| unsafe { pose.slot(b).and_then(|s| pose.object(s)) }.map(|o| arr(o.1));
        let leg = |k: usize| Some([place(self.legs[k][0])?, place(self.legs[k][1])?]);
        let (Some(l), Some(r)) = (leg(0), leg(1)) else { return };
        let may = if on { free(&[left.arm, right.arm], &[l, r]) } else { 0.0 };
        let limbs: [Limb; 2] = [left.arm, right.arm].map(|a| [a.shoulder, a.elbow, a.wrist]);
        let chest = (self.chest >= 0).then(|| unsafe { pose.slot(self.chest).and_then(|s| pose.object(s)) }).flatten().map(|c| [c.0.rotate_vec(Vec3::new(1.0, 0.0, 0.0)), c.0.rotate_vec(Vec3::new(0.0, 1.0, 0.0))].map(arr));
        if !again {
            let room = if on { room(f32::from_bits(SIZE.load(Ordering::Relaxed))) } else { 0.0 };
            let wants = match chest {
                Some([up, front]) if room > 0.0 => crossed(&limbs, up, front),
                _ => [0.0; 2],
            };
            let dt = if since < GAP { since.clamp(0.0, 0.1) as f32 } else { 0.0 };
            let share = 1.0 - (-dt / CROSSES).exp();
            // A new size is there at once while nothing of it shows.
            if self.across == [0.0; 2] { self.ahead = room; } else if room > 0.0 { self.ahead += (room - self.ahead) * share; }
            for (now, wants) in self.across.iter_mut().zip(wants) {
                *now += (wants - *now) * share;
                if !now.is_finite() || (wants == 0.0 && *now < 0.002) { *now = 0.0; }
            }
        }
        let new = chest.filter(|_| self.across != [0.0; 2]).map(|[_, front]| elbows_apart(&limbs, front, self.across, self.ahead));
        let mut frames: Option<Vec<Option<Frame>>> = None;
        for (k, had) in [left, right].into_iter().enumerate() {
            let most = may * had.arm.hangs();
            if !again {
                let wants = if most > 0.0 {
                    let frames = frames.get_or_insert_with(|| {
                        self.side.iter().map(|&b| unsafe { pose.slot(b).and_then(|s| pose.object(s)) }.map(Frame::new)).collect()
                    });
                    let skin: Vec<[f32; 3]> = SIDES[k].iter().filter_map(|p| {
                        let (mut at, mut all) = (Vec3::ZERO, 0.0);
                        for &(b, w, own) in p.iter().filter(|b| b.1 > 0.0) {
                            if let Some(f) = &frames[b as usize] {
                                at = at.add(f.point(own).scale(w));
                                all += w;
                            }
                        }
                        (all > 0.7).then(|| arr(at.scale(1.0 / all)))
                    }).collect();
                    had.arm.wants(&skin, had.thick) * most
                } else {
                    0.0
                };
                self.by[k] = eased(self.by[k], wants, if since < GAP { since.max(0.0) as f32 } else { 0.0 });
            }
            if !self.by[k].is_finite() {
                self.by[k] = 0.0;
            }
            unsafe { self.put(&pose, k, &had, new.map(|n| n[k])) };
        }
    }

    unsafe fn arm(&mut self, pose: &Pose, k: usize) -> Option<Had> {
        let (uq, ut, us) = unsafe { pose.object(pose.slot(self.up[k])?) }?;
        let (mut q, mut t, mut s) = (uq, ut, us);
        let (mut turns, mut places) = ([uq; 3], [ut; 3]);
        for i in 0..3 {
            let slot = unsafe { pose.slot(self.arms[k][i]) }?;
            if !self.turns[k][i].take(unsafe { pose.local_q_raw(slot) }?) {
                return None;
            }
            let own = unsafe { pose.local_t(slot) }?;
            let (_, _, size) = unsafe { pose.object(slot) }?;
            t = t.add(q.rotate_vec(Vec3::new(s[0] * own[0], s[1] * own[1], s[2] * own[2])));
            q = q.mul(quat(self.turns[k][i].base)).normalize();
            s = size;
            (turns[i], places[i]) = (q, t);
        }
        let (_, _, size) = unsafe { pose.object(pose.slot(self.arms[k][0])?) }?;
        let arm = Arm { shoulder: arr(places[0]), elbow: arr(places[1]), wrist: arr(places[2]) };
        let sound = [arm.shoulder, arm.elbow, arm.wrist].iter().flatten().all(|v| v.is_finite());
        sound.then_some(Had { arm, up: uq, turns, thick: size.iter().map(|v| v.abs()).sum::<f32>() / 3.0 })
    }

    unsafe fn put(&mut self, pose: &Pose, k: usize, had: &Had, crosses: Option<Limb>) {
        let by = self.by[k];
        // Never moved, or not any more and the game has written its own turns again.
        let still = by == 0.0 && crosses.is_none();
        if still && !self.turns[k].iter().any(Turn::is_ours) {
            return;
        }
        let slots = self.arms[k].map(|b| unsafe { pose.slot(b) });
        let [Some(a), Some(b), Some(c)] = slots else { return };
        let new = if still {
            self.turns[k].map(|t| Some(t.base))
        } else {
            let arm = had.arm;
            let [elbow, wrist] = crosses.map_or_else(|| [arm.turned(by), arm.wrist], |c| [c[1], c[2]]);
            let way = |a: [f32; 3], b: [f32; 3]| -> [f32; 3] { std::array::from_fn(|i| b[i] - a[i]) };
            let upper = Quat::from_arr(between(way(arm.shoulder, arm.elbow), way(arm.shoulder, elbow))).mul(had.turns[0]).normalize();
            let fore = Quat::from_arr(between(way(arm.elbow, arm.wrist), way(elbow, wrist))).mul(had.turns[1]).normalize();
            let went = way(arm.elbow, elbow).iter().map(|v| v * v).sum::<f32>().sqrt();
            FARTHEST.fetch_max((went * 1e4) as u32, Ordering::Relaxed);
            MOVED.fetch_add(1, Ordering::Relaxed);
            [
                Some(had.up.conj().mul(upper).normalize().to_arr()),
                Some(upper.conj().mul(fore).normalize().to_arr()),
                // The hand keeps its turn in the whole.
                Some(fore.conj().mul(had.turns[2]).normalize().to_arr()),
            ]
        };
        for ((turn, slot), q) in self.turns[k].iter_mut().zip([a, b, c]).zip(new) {
            let q = q.filter(|q| q.iter().all(|v| v.is_finite()));
            unsafe { pose.set_local_q(slot, turn.put_raw(q.unwrap_or(turn.base))) };
        }
        // The hand stays where it is but when it goes along with crossed arms, or comes back from there.
        let hand = if crosses.is_some() || self.carried[k] { &self.hand[k][..] } else { &[] };
        self.carried[k] = crosses.is_some();
        for &(bone, parent) in self.chain[k].iter().chain(hand) {
            if let (Some(slot), Some(pslot)) = (unsafe { pose.slot(bone) }, unsafe { pose.slot(parent) }) {
                unsafe { compose_slot(pose.buf, pose.obj, slot, pslot) };
            }
        }
    }
}

/// One arm in the skeleton's own space: its places, the turn of what it hangs on and of its three bones.
#[derive(Clone, Copy)]
struct Had {
    arm: Arm,
    up: Quat,
    turns: [Quat; 3],
    thick: f32,
}

static ROOMS: Mutex<Vec<(usize, Room)>> = Mutex::new(Vec::new());

/// Script thread: the skeletons of the played character. The same as get springs.
pub(crate) fn refresh(skels: &[usize], index_of: impl Fn(usize, u32) -> Option<i32>) {
    // Looked up outside the lock: the posing thread never waits for it.
    let found: Vec<(usize, Room)> =
        skels.iter().filter_map(|&s| Some((s, unsafe { Room::resolve(s, |t| index_of(s, t)) }?))).collect();
    let mut all = ROOMS.lock().unwrap_or_else(|e| e.into_inner());
    let fresh = found.iter().any(|f| !all.iter().any(|o| o.0 == f.0));
    let old = std::mem::take(&mut *all);
    let mut old: Vec<_> = old.into_iter().map(Some).collect();
    *all = found.into_iter().map(|(s, next)| {
        let kept = old.iter_mut().find(|o| o.as_ref().is_some_and(|o| o.0 == s && o.1.same_as(&next))).and_then(Option::take);
        kept.unwrap_or((s, next))
    }).collect();
    drop(all);
    if fresh {
        let n = MOVED.swap(0, Ordering::Relaxed);
        let far = FARTHEST.swap(0, Ordering::Relaxed);
        tracing::info!("vi_body [arm room]: elbows give way when an arm hangs in her side; until now in {n} poses, by {:.1} mm at most", far as f32 / 10.0);
    }
}

/// The pose hook, on whatever thread posed this skeleton, before her breasts swing.
pub(crate) fn on_pose(skel: usize, now: f64, on: bool) {
    let mut all = ROOMS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, room)) = all.iter_mut().find(|r| r.0 == skel) {
        unsafe { room.pose(skel, now, on) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::arm_side::POSE;

    const N: usize = POSE.len() + 1;
    /// In `POSE`, one further on in the skeleton: bone 0 is the middle of her.
    const HAND: [usize; 2] = [4, 9];
    const DT: f64 = 1.0 / 60.0;

    fn parent(b: usize) -> i16 {
        match b {
            0 => -1,
            2..=5 | 7..=10 => b as i16 - 1,
            _ => 0,
        }
    }

    fn index_of(tag: u32) -> Option<i32> {
        POSE.iter().position(|p| p.0 == tag).map(|i| i as i32 + 1)
    }

    /// A skeleton in memory, laid out like the game's.
    struct Fake {
        skel: Vec<usize>,
        buf: Vec<f32>,
        _parents: Vec<i16>,
        _data: Vec<usize>,
    }

    impl Fake {
        fn new() -> Self {
            let parents: Vec<i16> = (0..N).map(parent).collect();
            let data = vec![0, 0, 0, 0, 0, 0, 0, 0, parents.as_ptr() as usize];
            let mut buf = vec![0f32; N * 24 + 12 + N];
            let remap = unsafe { (buf.as_mut_ptr() as *mut u8).add(N * 0x60 + 0x30) as *mut i16 };
            (0..N).for_each(|i| unsafe { remap.add(i).write(i as i16) });
            let mut skel = vec![0usize; 0x200 / 8];
            (skel[0], skel[3], skel[0x198 / 8]) = (buf.as_ptr() as usize, data.as_ptr() as usize, parents.as_ptr() as usize);
            let f = Self { skel, buf, _parents: parents, _data: data };
            [0x1D0, 0x1D4, 0x1D8].iter().for_each(|o| unsafe { ((f.at() + o) as *mut i32).write(N as i32) });
            f
        }

        fn at(&self) -> usize {
            self.skel.as_ptr() as usize
        }

        /// What the game does with every pose.
        fn game(&mut self) {
            let whole = |b: usize| if b == 0 { [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0] } else { POSE[b - 1].1 };
            for b in 0..N {
                let o = whole(b);
                let up = whole(parent(b).max(0) as usize);
                let (uq, q) = (quat([up[0], up[1], up[2], up[3]]), quat([o[0], o[1], o[2], o[3]]));
                let t = uq.conj().rotate_vec(Vec3::new(o[4] - up[4], o[5] - up[5], o[6] - up[6]));
                let l = if b == 0 { q } else { uq.conj().mul(q).normalize() }.to_arr();
                self.buf[b * 12..b * 12 + 12].copy_from_slice(&[
                    l[0], l[1], l[2], l[3], t.x / up[7], t.y / up[8], t.z / up[9], 0.0, o[7] / up[7], o[8] / up[8], o[9] / up[9], 0.0,
                ]);
            }
            self.whole();
        }

        fn whole(&mut self) {
            self.buf.copy_within(0..12, (N + 1) * 12);
            let buf = self.buf.as_mut_ptr() as usize;
            (1..N).for_each(|b| unsafe { compose_slot(buf, buf + (N + 1) * 0x30, b, parent(b) as usize) });
        }

        fn object(&self, b: usize) -> [f32; 7] {
            std::array::from_fn(|k| self.buf[(N + 1 + b) * 12 + k])
        }
    }

    fn apart(a: [f32; 7], b: [f32; 7]) -> f32 {
        (4..7).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt() * 1e3
    }

    fn run(f: &mut Fake, r: &mut Room, t: &mut f64, poses: usize, on: bool) {
        for _ in 0..poses {
            f.game();
            *t += DT;
            unsafe { r.pose(f.at(), *t, on) };
        }
    }

    #[test]
    fn her_elbows_move_out_of_her_sides_and_her_hands_stay() {
        let mut f = Fake::new();
        f.game();
        let game: Vec<_> = (0..N).map(|b| f.object(b)).collect();
        let mut r = unsafe { Room::resolve(f.at(), index_of) }.expect("arms");
        let (mut t, mut before) = (0.0, [0.0; 2]);
        for _ in 0..90 {
            run(&mut f, &mut r, &mut t, 1, true);
            for (side, hand) in HAND.into_iter().enumerate() {
                let went = apart(f.object(hand - 1), game[hand - 1]);
                assert!(went - before[side] < 3.0, "it pops: {} to {went}", before[side]);
                before[side] = went;
            }
        }
        for (hand, went) in HAND.into_iter().zip(before) {
            assert!((25.0..60.0).contains(&went), "elbow {went} mm");
            for b in [hand - 2, hand, hand + 1] {
                assert!(apart(f.object(b), game[b]) < 0.1, "bone {b} moved {} mm", apart(f.object(b), game[b]));
            }
            let (a, b) = (f.object(hand), game[hand]);
            assert!((0..4).map(|k| a[k] * b[k]).sum::<f32>().abs() > 0.99999, "the hand turned");
        }
        assert!(apart(f.object(3), f.object(8)) > apart(game[3], game[8]) + 40.0, "the elbows went apart");
        // Built anew from the locals, as the game does later in the picture, it is the same.
        let shown: Vec<_> = (0..N).map(|b| f.object(b)).collect();
        f.whole();
        (0..N).for_each(|b| assert!(apart(f.object(b), shown[b]) < 0.1, "bone {b}"));
        // A second pass on a pose that already holds it adds nothing.
        unsafe { r.pose(f.at(), t + 0.0005, true) };
        (0..N).for_each(|b| assert!(apart(f.object(b), shown[b]) < 0.1, "bone {b} drifts"));
    }

    #[test]
    fn switched_off_it_goes_back_and_then_touches_nothing() {
        let mut f = Fake::new();
        f.game();
        let game = f.buf.clone();
        let mut r = unsafe { Room::resolve(f.at(), index_of) }.expect("arms");
        let mut t = 0.0;
        run(&mut f, &mut r, &mut t, 60, false);
        assert!(f.buf[..] == game[..], "off from the start");
        run(&mut f, &mut r, &mut t, 60, true);
        assert!(f.buf[..] != game[..]);
        run(&mut f, &mut r, &mut t, 120, false);
        assert!(f.buf[..] == game[..], "off again");
    }

    #[test]
    fn crossed_arms_make_room_for_bigger_breasts_and_come_back() {
        // Crossed as in the game, x up and y to the front, which the middle bone stands for here.
        let arms = [
            [[0.12, 0.0, 0.03], [0.148, 0.035, 0.158], [-0.084, 0.177, 0.179], [-0.099, 0.162, -0.083], [-0.10, 0.15, -0.14]],
            [[0.12, 0.0, -0.03], [0.149, 0.037, -0.157], [-0.073, 0.194, -0.162], [-0.049, 0.234, 0.097], [-0.04, 0.22, 0.15]],
        ];
        let game = |f: &mut Fake| {
            f.game();
            for (k, arm) in arms.iter().enumerate() {
                for (j, p) in arm.iter().enumerate() {
                    let up = if j == 0 { [0.0; 3] } else { arm[j - 1] };
                    let b = 1 + k * 5 + j;
                    f.buf[b * 12..b * 12 + 12].copy_from_slice(&[0.0, 0.0, 0.0, 1.0, p[0] - up[0], p[1] - up[1], p[2] - up[2], 0.0, 1.0, 1.0, 1.0, 0.0]);
                }
            }
            f.whole();
        };
        let mut f = Fake::new();
        game(&mut f);
        let made: Vec<_> = (0..N).map(|b| f.object(b)).collect();
        let mut r = unsafe { Room::resolve(f.at(), index_of) }.expect("arms");
        r.chest = 0;
        let mut t = 0.0;
        let mut go = |f: &mut Fake, r: &mut Room, size: f32, on: bool, poses: usize| {
            breasts_are(size);
            let mut fastest = 0.0f32;
            for i in 0..poses {
                let was = f.object(3);
                game(f);
                t += DT;
                unsafe { r.pose(f.at(), t, on) };
                if i > 0 { fastest = fastest.max(apart(f.object(3), was)); }
            }
            fastest
        };
        go(&mut f, &mut r, 1.0, true, 30);
        (0..N).for_each(|b| assert!(apart(f.object(b), made[b]) < 0.01, "the game's own size moves nothing"));
        assert!(go(&mut f, &mut r, 2.2, true, 90) < 5.0, "it does not jump");
        for k in 0..2 {
            let of = |j: usize| (f.object(1 + k * 5 + j), made[1 + k * 5 + j]);
            assert!(apart(of(1).0, of(1).1) < 0.01, "the shoulder stays");
            let out = (of(2).0[6] - of(2).1[6]) * 1e3 * [1.0, -1.0][k];
            assert!((25.0..38.0).contains(&out), "elbow {out} mm");
            assert!((of(3).0[5] - of(3).1[5]) * 1e3 > 15.0, "the hand goes over the arm it lies on");
            // Fingers keep their place on the hand, and the hand its turn.
            let (a, b) = (of(3), of(4));
            assert!((4..7).all(|c| ((b.0[c] - a.0[c]) - (b.1[c] - a.1[c])).abs() < 1e-4) && (0..4).map(|c| a.0[c] * a.1[c]).sum::<f32>().abs() > 0.9999);
        }
        let shown: Vec<_> = (0..N).map(|b| f.object(b)).collect();
        f.whole();
        (0..N).for_each(|b| assert!(apart(f.object(b), shown[b]) < 0.1, "bone {b}"));
        go(&mut f, &mut r, 2.2, false, 120);
        (0..N).for_each(|b| assert!(apart(f.object(b), made[b]) < 0.05, "bone {b} is back, {}", apart(f.object(b), made[b])));
        breasts_are(1.0);
    }

    #[test]
    fn arms_that_do_something_are_left_alone() {
        let arm = |x: f32, elbow: [f32; 3], wrist: [f32; 3]| Arm { shoulder: [x, 0.0, 0.36], elbow, wrist };
        let hangs = arm(0.16, [0.17, 0.03, 0.10], [0.2, 0.0, -0.15]);
        assert_eq!(hangs.hangs(), 1.0);
        // Aims ahead; holds a wheel; phone at the ear.
        for (e, w) in [([0.18, 0.2, 0.25], [0.1, 0.45, 0.3]), ([0.2, 0.05, 0.1], [0.18, 0.3, 0.15]), ([0.2, 0.1, 0.12], [0.12, 0.05, 0.36])] {
            assert_eq!(arm(0.16, e, w).hangs(), 0.0);
        }
        let other = arm(-0.16, [-0.17, 0.03, 0.10], [-0.2, 0.0, -0.15]);
        let stands = [[[0.1, 0.0, 0.0], [0.1, 0.02, -0.4]]; 2];
        let sits = [[[0.1, 0.0, 0.0], [0.1, 0.4, 0.0]]; 2];
        assert_eq!(free(&[hangs, other], &stands), 1.0);
        assert_eq!(free(&[hangs, other], &sits), 0.0);
        let held = arm(-0.16, [-0.1, 0.05, 0.12], [0.05, 0.05, -0.12]);
        assert_eq!(free(&[hangs, held], &stands), 0.0);
    }
}
