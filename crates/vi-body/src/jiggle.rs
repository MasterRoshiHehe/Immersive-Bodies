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
//! Her own hands and forearms push her breasts and her butt (`hand_contact.rs`): during each step of the spring the
//! skin (points of her own mesh, skinned to the bones as the game does) is moved out of the capsules of her hands and
//! takes on their speed, so a hand presses it in, carries it along and lets it swing back when it lets go.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use body_core::BodyPhysicsConfig;

use crate::bones::{Quat, compose_slot, get_bone_parent, joaat32};
use crate::breast_meet::{self, Meet, Touch};
use crate::hand_contact::{
    BoneAt, CAPSULES, Capsule, Frame, HAND_TAGS, PER_SIDE, PIECES, SKIN_TAGS, SOFT, Soft, Surface, capsule_name,
};
use crate::rva::{Vec3, bone_index_from_tag, is_valid_ptr, rd};
use crate::skin_room::{Motion, Room};
use crate::top_press::Press;

/// Of the sag slider and physics.json.
pub const SAG_RANGE: (f32, f32) = BodyPhysicsConfig::SAG_RANGE;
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
/// The longest frame that is worked out as it is. After a longer one, up to `FROZEN_S`, the game stood still: a breast goes on
/// from where it was on her, as if nothing had been.
const MAX_STEP_S: f64 = 0.1;
const FROZEN_S: f64 = 1.5;
/// The game makes its poses for even frames, the clock is read a little sooner or later each time: a frame counts as long as
/// they are on average (this much of each new one), unless it is so many times as long.
const EVENS: f64 = 0.15;
const LONG_FRAME: f64 = 1.7;
/// How soon it is seen which of the two she goes by (share of each new frame).
const CLOCKS: f32 = 0.08;
const STEPS_PER_S: f64 = 240.0;
const MAX_BONES: i32 = 4096;
/// The played character and her stand-in in the wardrobe.
const MAX_SETS: usize = 2;
const PROOF_AFTER_S: f64 = 10.0;
/// A hand this far (beyond its own size) from a spring bone cannot reach that breast or butt cheek this frame.
const CLOSE: f32 = 0.35;
/// A hand that starts a pose this deep in the skin is let through until it is out (it did not press there).
const DEEP_START: f32 = 0.03;
/// Skin bones a set can follow (`hand_contact::SKIN_TAGS`).
const MAX_SKIN: usize = 64;
/// The capsule ids of one hand (the left one; shifted by `PIECES.len()` for the right).
use crate::others::{ALL, FIRST_ID};

const SIDE_MASK: u64 = (1 << PIECES.len()) - 1;
/// The forearm of each side (piece 0).
const FOREARMS: u64 = 1 | (1 << PIECES.len());
/// Fastest a hand pushes the shown skin in (m/s). A hand pressing in slower is followed exactly; an arm that swings
/// through faster goes into the skin for a moment instead of shoving the whole breast within one pose (a touch of one
/// or two poses showed as the breast shrinking for a frame).
const PUSH_SPEED: f32 = 0.15;
/// Farthest a forearm pushes a breast or butt cheek (shown, m): it brushes past at her size, it does not press.
const FOREARM_MOST: f32 = 0.015;
/// Metres a hand piece may move in a frame and still only be looked at once in it.
const SLOW_HAND: f32 = 0.01;
/// Turn of a breast at the old full sag (1); extreme sag goes to 25 degrees, a push-up top 5 up (`sag_shape::Hold`).
const MAX_SAG_RAD: f32 = 15.0 * std::f32::consts::PI / 180.0;
/// Time the hang takes to follow a change of clothes or setting.
const SAG_EASE_S: f32 = 0.3;
/// The breasts' inner skin is measured again when their swing could bring it within this much (m) of touching, and
/// every so many poses otherwise.
const MEET_MARGIN: f32 = 0.01;
const MEET_EVERY: u32 = 8;

/// A menu shows her: what a piece of clothing does to her breasts is there at once, it does not ease in.
static AT_ONCE: AtomicBool = AtomicBool::new(false);

pub fn show_at_once(on: bool) {
    AT_ONCE.store(on, Ordering::Relaxed);
}

pub fn at_once() -> bool {
    AT_ONCE.load(Ordering::Relaxed)
}
/// Big breasts (sliders at 2.5 times the game's size): spring this much slower, damping this much lower, this much more
/// free travel, this share less to and fro (`Placed::big`).
const BIG_SLOWER: f32 = 0.35;
const BIG_LOOSER: f32 = 0.3;
const BIG_FURTHER: f32 = 0.3;
const BIG_LESS_FRONT: f32 = 0.4;
/// Bare breasts with soft tissue come to rest by this much sooner.
const SOFT_STILLER: f32 = 1.8;
/// And they are braked by this share against her own way as she goes, by the rest against standing still: heavy flesh goes along
/// with her a moment later, it is not left behind and thrown after her.
const ALONG: f32 = 0.5;
/// From this much soft tissue on a breast goes along in the steps of a pose.
const GOES_ALONG: f32 = 0.25;
/// A free swing starts to ease off at this share of its limit.
const SOFT_START: f32 = 0.6;
/// Tilt of a breast with its free swing: its tip goes this much further across than its root (and more when big).
const SWING: f32 = 0.3;
/// How hard the soft wall of a free swing pulls back (times the spring's own pull) and brakes the outward speed
/// (times its own damping), from `SOFT_START` of the limit on.
const WALL_PULL: f32 = 4.0;
const WALL_BRAKE: f32 = 4.0;
const SWING_BIG: f32 = 0.3;
/// Width (m) over which a heavy breast's harder hold above its place eases in.
const WEIGHT_EASE: f32 = 0.03;
/// Share of the spring's own pull that each step of weight past 1 adds above its place.
const WEIGHT_LIFT: f32 = 0.25;
/// A swing on a range wider than 100% is braked harder the further out it is: from this share of its soft wall on
/// (`SOFT_START`), by up to this many times the spring's own damping per (share past it) squared. It takes the
/// swing's strength smoothly before the wall does, so a wide, soft swing that a walk drives into its wall no longer
/// bangs against it at every turn (the shake at ranges near 200%).
const WIDE_BRAKE_FROM: f32 = 0.4;
const WIDE_BRAKE: f32 = 8.0;
/// The brake comes in over this much range past 100% (100% itself is as before).
const WIDE_BRAKE_IN: f32 = 0.25;
/// Swing (m, in the spring's own measure) over which the range of one side eases into the other's at its place. Wide
/// enough that a side set far narrower than the other does not turn the swing back sharply at its end.
const SIDE_EASE: f32 = 0.04;
/// Gravity in the skeleton's own space.
const DOWN: Vec3 = Vec3 { x: 0.0, y: 0.0, z: -1.0 };
/// Of the three swing-range sliders and physics.json.
pub const SWING_RANGE: (f32, f32) = BodyPhysicsConfig::SWING_RANGE;
pub const WEIGHT_RANGE: (f32, f32) = BodyPhysicsConfig::WEIGHT_RANGE;
pub const TOPS_RANGE: (f32, f32) = BodyPhysicsConfig::TOPS_RANGE;
/// Narrowest range the spring is made for (a stiffer one would need smaller steps); below it that way is held still.
const MIN_RANGE: f32 = 0.05;
/// The middle bone of each breast.
const TIP_TAGS: [u32; 2] = [joaat32("SEC_L_Mid_Breast"), joaat32("SEC_R_Mid_Breast")];

/// Left breast, right breast, left butt, right butt.
const SPRING_TAGS: [u32; 4] = [
    joaat32("SEC_L_Full_Breast"),
    joaat32("SEC_R_Full_Breast"),
    joaat32("BM_L_Butt"),
    joaat32("BM_R_Butt"),
];

/// In [`FOLLOWERS`]: the bone lies between the breasts and takes the middle of both swings.
const BOTH_BREASTS: usize = SPRING_TAGS.len();

/// Garment bones, the spring they lie over and their share of its swing (Modmee's `cf_follow`).
/// The shares over the breasts are fitted offline to 197 of the game's women's tops: how much of the swing the skin
/// under each bone takes. A bra that takes all of it moves further than the skin it lies on.
const FOLLOWERS: [(u32, usize, f32); 39] = [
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
    // The cloth between the breasts goes with the cloth beside it (fitted to 271 tops).
    (joaat32("GM_U01_C_Spine3_CF"), BOTH_BREASTS, 0.28),
    (joaat32("GM_U01_C_Spine4_CF"), BOTH_BREASTS, 0.62),
    (joaat32("GM_U01_C_Spine5_CF"), BOTH_BREASTS, 0.03),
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
/// forearm contact (1/0), hand push in mm, hand grip, hang, how much tops shape the breasts (`f32` bits). Read on the posing thread without a lock.
static CONFIG: [AtomicU32; 26] = [const { AtomicU32::new(0) }; 26];
/// Fast way out for the thousands of other skeletons posed each second.
static SKELS: [AtomicUsize; MAX_SETS] = [const { AtomicUsize::new(0) }; MAX_SETS];
/// Size of the breasts and of the butt under clothes (`skin_room`, `f32` bits), 1 for two layers over the chest, and
/// how much the clothes hold the breasts up (`breast_support`, `f32` bits), then the bounce, softness, settling and sag of
/// the worn top (not a number: none of its own), for each of `SKELS`.
static ROOMS: [[AtomicU32; 16]; MAX_SETS] = [const {
    const NAN: AtomicU32 = AtomicU32::new(f32::NAN.to_bits());
    [
        AtomicU32::new(0x3F80_0000),
        AtomicU32::new(0x3F80_0000),
        AtomicU32::new(0),
        AtomicU32::new(0),
        NAN,
        NAN,
        NAN,
        NAN,
        NAN,
        NAN,
        NAN,
        NAN,
        NAN,
        NAN,
        NAN,
        NAN,
    ]
}; MAX_SETS];
/// Way of each breast (left, right) that the worn top gives it, in its parent bone's axes (`top_press`, `f32` bits).
static PRESSES: [[AtomicU32; 6]; MAX_SETS] = [const { [const { AtomicU32::new(0) }; 6] }; MAX_SETS];
static SETS: [Mutex<Option<Set>>; MAX_SETS] = [const { Mutex::new(None) }; MAX_SETS];
/// Pose passes and largest swing written (1/100 mm) since the last bind, for one line of proof in the log.
static HITS: AtomicU32 = AtomicU32::new(0);
static PEAK: AtomicU32 = AtomicU32::new(0);
/// Poses in which a hand touched a breast and a butt cheek, and the farthest push shown (1/100 mm), for the same line.
static TOUCHES: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
static DEEPEST: AtomicU32 = AtomicU32::new(0);
/// Farthest push since the last touch line (1/100 mm), and what the counters held at that line.
static WINDOW_DEEPEST: AtomicU32 = AtomicU32::new(0);
static WINDOW: Mutex<Option<(f64, [u32; 2], [u32; ALL])>> = Mutex::new(None);
/// Seconds between touch lines in the log (only written when a hand touched).
const TOUCH_LOG_S: f64 = 2.0;
/// Poses each piece of a hand touched in, and hands let through because they started deep in the skin.
static PIECE_TOUCHES: [AtomicU32; ALL] = [const { AtomicU32::new(0) }; ALL];
static IGNORES: AtomicU32 = AtomicU32::new(0);
const NO_CAPSULE: Capsule = Capsule { was: [Vec3::ZERO; 2], now: [Vec3::ZERO; 2], r: 0.0, id: 0 };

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
        sag: v(11),
        top_press: v(12),
        swing_up_down: v(13),
        swing_back_forth: v(14),
        swing_left_right: v(15),
        breast_weight: v(16),
        swing_up: v(17),
        swing_down: v(18),
        swing_forward: v(19),
        swing_back: v(20),
        arm_room: v(21) != 0.0,
        soft_tissue: v(22),
        cleavage_bounce: v(23),
        top_bounce: v(24),
        live_wall: v(25) != 0.0,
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
        c.sag,
        c.top_press,
        c.swing_up_down,
        c.swing_back_forth,
        c.swing_left_right,
        c.breast_weight,
        c.swing_up,
        c.swing_down,
        c.swing_forward,
        c.swing_back,
        flag(c.arm_room),
        c.soft_tissue,
        c.cleavage_bounce,
        c.top_bounce,
        flag(c.live_wall),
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
    /// Hand capsules (by id) that touched it at the last pose: a second pass in the same frame keeps the hand's
    /// limit, and a hand that was touching may go deep.
    touching: u64,
    /// Hand capsules that started deep inside and are let through until they are out.
    ignored: u64,
    /// Middle of its skin from its target, and how far the skin reaches, when it was last measured.
    shape: Option<(Vec3, f32)>,
    /// The bone's turn against its parent as the game made it, and what we put on top (a breast's hang).
    turn: Turn,
    /// Hang shown now, 0..1 of the most (eases towards what the clothes allow).
    sag: f32,
    /// Way that the worn top gives it, shown now (eases towards it), in the parent bone's axes.
    press: [f32; 3],
    /// What the hands pushed the shown skin out by after the spring in the last pose (a second pass shows the same).
    shown_push: Vec3,
    /// Where it belonged in the last pose: in the steps of a pose it goes from there to where it belongs now.
    from: Vec3,
}

/// The turn of one bone: what the game last wrote, and what we last put there. If the game did not write it since,
/// it still holds our value and its base stays (no drift). Compared bit for bit, as read and written.
#[derive(Clone, Copy, Default)]
pub(crate) struct Turn {
    seen: bool,
    pub(crate) base: [f32; 4],
    last: [f32; 4],
}

impl Turn {
    pub(crate) fn take(&mut self, now: [f32; 4]) -> bool {
        if !now.iter().all(|v| v.is_finite()) {
            return false;
        }
        if !self.seen || now != self.last {
            self.base = now;
        }
        true
    }

    fn put(&mut self, q: Quat) -> [f32; 4] {
        self.put_raw(q.to_arr())
    }

    pub(crate) fn put_raw(&mut self, q: [f32; 4]) -> [f32; 4] {
        self.last = q;
        self.seen = true;
        q
    }

    /// The bone still holds something else than the game made of it.
    pub(crate) fn is_ours(&self) -> bool {
        self.seen && self.base != self.last
    }
}

/// A spring bone's place this pose before it swings: its slot, its parent's turn and size, its target, and its own
/// turn, place and size there.
#[derive(Clone, Copy)]
struct Placed {
    slot: usize,
    pq: Quat,
    ps: [f32; 3],
    target: Vec3,
    own: Option<BoneAt>,
    /// The breast's hang: the resting offset that keeps its middle as far forward as before, and how far the turn
    /// moves its middle bone (clothes over it that do not hang from it follow that).
    hang: Vec3,
    turned: Vec3,
    /// The part of `hang` that the worn top makes: the breast moves in its clothes, they do not go along.
    press: Vec3,
    /// How big the breast is, 0 (the game's size) to 1 (2.5 times), from its bone's size with the sliders.
    big: f32,
    /// The way the breast points after its hang (bone to middle bone), and the turn put on its bone then.
    points: Option<Vec3>,
    put: Option<Quat>,
}

#[derive(Clone, Copy)]
struct Follower {
    bone: i32,
    parent: i32,
    spring: usize,
    weight: f32,
    local: Base,
}

struct Set {
    layout: Layout,
    springs: [Option<Spring>; 4],
    followers: Vec<Follower>,
    /// Bone of each skin bone (`hand_contact::SKIN_TAGS`), and the spring it swings with together with the bones
    /// from that spring down to it.
    skin: Vec<Option<i32>>,
    under: Vec<Option<(usize, Vec<i32>)>>,
    /// Skin points of each breast and butt cheek, and their skin as measured at the last pose.
    soft: [Soft; 4],
    surfaces: Box<[Option<Surface>; 4]>,
    /// Bones of the left and right hand (`hand_contact::HAND_TAGS`).
    hands: [[Option<i32>; PER_SIDE]; 2],
    /// The middle bone of each breast, hanging from its spring bone: the way the breast points.
    tips: [Option<i32>; 2],
    /// Where each hand capsule was at the last pose.
    was: [[Option<[Vec3; 2]>; PIECES.len()]; 2],
    /// Every bone we move and everything that hangs from one, parents first: `(bone, parent)`.
    chain: Vec<(i32, i32)>,
    last_s: f64,
    /// How long a frame is on average (seconds), 0: not known yet.
    even: f64,
    /// Does she move as the clock goes, or as even frames do? How unevenly she would go by each, and by what the last frame said.
    by_clock: bool,
    uneven: [f32; 2],
    went: [[Vec3; 2]; 2],
    bound_s: f64,
    proven: bool,
    /// Size of her left breast at the last pose, and what [`SizeWatch::see`] noted since its last line.
    size: SizeWatch,
    /// The inner skin of each breast (`breast_meet`), how far they are pressed together as shown, and the squash and
    /// outward shift each breast bone was given at the last pose (a second pass in the same frame gives the same).
    inner: [&'static [crate::soft_points::SkinPoint]; 2],
    pressed: f32,
    squash: [Option<([f32; 3], Vec3)>; 2],
    /// The way from the left breast to the right one and the nearest their inner skin came, when last measured, and
    /// poses until it is measured again while they are far apart.
    meet_last: Option<(Vec3, f32)>,
    meet_due: u32,
    /// The last measure of their inner skin, for the press to go on easing out after it.
    meet: Option<Meet>,
}

/// Finds poses in which her breasts are suddenly another size: they should only ever ease from one to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SizeWatch {
    last: f32,
    jumps: u32,
    said_s: f64,
}

impl SizeWatch {
    /// More than this from one pose to the next can be seen.
    const JUMP: f32 = 1.03;
    const EVERY_S: f64 = 1.0;

    /// The size before, and how many jumps there were since the last line, when there is something to say.
    fn see(&mut self, size: f32, now_s: f64) -> Option<(f32, u32)> {
        let before = std::mem::replace(&mut self.last, size);
        if !(before > 0.0 && size > 0.0) || (size / before).max(before / size) < Self::JUMP {
            return None;
        }
        self.jumps += 1;
        if now_s - self.said_s < Self::EVERY_S {
            return None;
        }
        self.said_s = now_s;
        Some((before, std::mem::take(&mut self.jumps)))
    }
}

/// Pull and damping of a spring. Soft: slower swing. Settling 0 stops at once, 1 swings on.
fn stiffness(softness: f32, settling: f32) -> (f32, f32) {
    spring(softness, settling, 0.0)
}

/// The breasts' spring for their size (`big` 0..1): up to 35% slower and 30% less damped when big.
fn sized((softness, settling): (f32, f32), big: f32) -> (f32, f32) {
    spring(softness, settling, big)
}

/// A spring held still by `still` (`0..1`): up to twice as fast and settling sooner.
fn stiller((k, c): (f32, f32), still: f32) -> (f32, f32) {
    let f = 1.0 + still.clamp(0.0, 1.0);
    (k * f * f, c * f * (1.0 + 0.5 * still.clamp(0.0, 1.0)))
}

/// The spring of a breast `weight` times as heavy. Light: quicker and smaller (pull up by the weight, damping by its
/// square root). Heavy: the same spring, never slower (a slow spring floats); what weight adds is in `Pull::weighed`.
fn heavier((k, c): (f32, f32), weight: f32) -> (f32, f32) {
    if weight == 1.0 {
        return (k, c);
    }
    if weight < 1.0 { (k / weight, c / weight.sqrt()) } else { (k, c) }
}

fn spring(softness: f32, settling: f32, big: f32) -> (f32, f32) {
    let hz = (6.0 - 3.5 * softness) * (1.0 - BIG_SLOWER * big);
    let zeta = (0.45 - 0.37 * settling) * (1.0 - BIG_LOOSER * big);
    let w = std::f32::consts::TAU * hz;
    (w * w, 2.0 * zeta * w)
}

/// Damped spring towards `target` for `dt` seconds (semi-implicit Euler, 240 steps a second).
/// The breast's own up/down, back/forth and left/right, and how far it swings along each (1 = as before), on each
/// side of its place: up and down, forward and back, and the same both ways to the sides. A wider range is a softer
/// spring along that way (pull / range, damping / sqrt(range): it settles the same), so a swing along it goes further
/// and slower.
#[derive(Clone, Copy)]
struct Ways {
    dir: [Vec3; 3],
    /// Along `dir` (up, forward, to the side), then against it (down, back, to the other side).
    range: [[f32; 2]; 3],
}

impl Ways {
    const SAME: Ways = Ways { dir: [Vec3::ZERO; 3], range: [[1.0; 2]; 3] };

    /// Up (against gravity, square to where it points), forward (where it points), and to the side.
    fn of(points: Option<Vec3>, range: [[f32; 2]; 3]) -> Ways {
        let range = range.map(|way| way.map(|r| if r.is_finite() { r.clamp(SWING_RANGE.0, SWING_RANGE.1) } else { 1.0 }));
        let fw = points.filter(|d| finite(*d) && d.len() > 1e-4).map_or(Vec3::new(0.0, -1.0, 0.0), |d| d.normalize());
        let up = DOWN.scale(-1.0).sub(fw.scale(-DOWN.dot(fw)));
        if range == [[1.0; 2]; 3] || up.len() < 1e-3 {
            return Ways::SAME;
        }
        let up = up.normalize();
        Ways { dir: [up, fw, fw.cross(up)], range }
    }

    fn is_same(&self) -> bool {
        self.range == [[1.0; 2]; 3]
    }

    /// The widest range, for how far the limits go.
    fn widest(&self) -> f32 {
        self.range.iter().flatten().fold(1.0f32, |m, r| m.max(*r))
    }

    /// Range of way `n` where the swing is `x` along it: that side's, eased into the other's within `SIDE_EASE` of its
    /// place, so the spring never changes at once where the swing crosses it (no jerk). Never below `MIN_RANGE`.
    fn at(&self, n: usize, x: f32) -> f32 {
        let [along, against] = self.range[n].map(|r| r.max(MIN_RANGE));
        if along == against {
            return along;
        }
        against + (along - against) * (0.5 + 0.5 * (x / SIDE_EASE).tanh())
    }
}

/// Spring pull and damping, its soft wall (`walled`) and its ways.
#[derive(Clone, Copy)]
struct Pull {
    k: f32,
    c: f32,
    wall: f32,
    /// Pull the soft wall is measured by: the spring's own at 100% weight, so a heavy breast meets as firm a wall.
    wall_k: f32,
    /// Weight past 1 (`heavier`), and up against gravity: above its place the breast is held this much harder.
    heavy: f32,
    up: Vec3,
    ways: Ways,
    /// How fast its place goes along, as far as it is braked against that and not against standing still (`ALONG`).
    goes: Vec3,
    /// Steps per `STEPS_PER_S` step: more for a light breast, whose quicker spring needs smaller ones.
    fine: f64,
    /// The other breast, when they can meet in this pose (`breast_meet`).
    touch: Option<Touch>,
}

impl Pull {
    /// `accel`, and the other breast's push `t` seconds into the pose.
    fn accel_at(&self, d: Vec3, v: Vec3, t: f32) -> Vec3 {
        let a = self.accel(d, v);
        match &self.touch {
            Some(touch) => a.add(touch.accel(d, v, t)),
            None => a,
        }
    }

    fn accel(&self, d: Vec3, v: Vec3) -> Vec3 {
        let (k, c) = (self.k, self.c);
        let v = v.sub(self.goes);
        let own = if self.ways.is_same() {
            d.scale(-k).sub(v.scale(c))
        } else {
            self.ways.dir.iter().enumerate().fold(Vec3::ZERO, |a, (n, e)| {
                let x = d.dot(*e);
                let r = self.ways.at(n, x);
                a.sub(e.scale(k / r * x + c / r.sqrt() * v.dot(*e)))
            })
        };
        let own = if self.heavy > 1.0 { own.add(self.weighed(d, v)) } else { own };
        let own = own.add(walled(d, v, self.wall_k, c, self.wall));
        match self.wide_brake(d, v) {
            Some(brake) => own.add(brake),
            None => own,
        }
    }

    /// The brake of a swing on a wide range (`WIDE_BRAKE`), along each way as its own damping is (damping /
    /// sqrt(range) on the side the swing is on). Its strength goes by the widest range on any side, so a swing that
    /// crosses from a wide side to a narrow one is not let go at the middle.
    /// Measured by the damping of 100% weight for a light breast (heavier ones keep their own), and never more than
    /// one step can take.
    fn wide_brake(&self, d: Vec3, v: Vec3) -> Option<Vec3> {
        if !(self.ways.widest() > 1.0 && self.wall > 0.0 && self.k > 0.0) {
            return None;
        }
        let past = d.len() / self.wall - WIDE_BRAKE_FROM;
        if past.is_nan() || past <= 0.0 {
            return None;
        }
        let most = (STEPS_PER_S * self.fine) as f32;
        let more = ((self.ways.widest() - 1.0) / WIDE_BRAKE_IN).min(1.0);
        Some(self.ways.dir.iter().enumerate().fold(Vec3::ZERO, |a, (n, e)| {
            let r = self.ways.at(n, d.dot(*e));
            let c = self.c * self.wall_k / self.k * WIDE_BRAKE * more * past * past;
            a.sub(e.scale((c / r.sqrt()).min(most) * v.dot(*e)))
        }))
    }

    /// What a heavy breast's weight adds: above its place gravity pulls it back down harder (it rises less and falls
    /// faster), below it the tissue stops it sooner.
    fn weighed(&self, d: Vec3, v: Vec3) -> Vec3 {
        let (du, vu) = (d.dot(self.up), v.dot(self.up));
        // Eased over `WEIGHT_EASE` around its place, so the change of hold is never a jolt.
        let root = (du * du + WEIGHT_EASE * WEIGHT_EASE).sqrt();
        // As the spring is along up (above its place) and down (below it).
        let [up, down] = if self.ways.is_same() { [1.0; 2] } else { self.ways.range[0].map(|r| r.max(MIN_RANGE)) };
        let lift = self.k / up * (self.heavy - 1.0) * WEIGHT_LIFT * 0.5 * (du + root - WEIGHT_EASE);
        let stop = self.c / down.sqrt() * (self.heavy.sqrt() - 1.0) * 0.5 * (1.0 - du / root) * vu;
        self.up.scale(-(lift + stop))
    }

    /// A way with no range on both sides does not move at all: what the step put on it is taken off again. A side
    /// with no range alone is not clamped (that jolts at every turn); its stiff spring (`MIN_RANGE`) holds it.
    fn pin(&self, s: &mut Spring, target: Vec3) {
        for (e, [along, against]) in self.ways.dir.iter().zip(self.ways.range) {
            let x = s.x.sub(target).dot(*e);
            let (held, v) = (s.v.dot(*e), s.v);
            if along < MIN_RANGE && against < MIN_RANGE {
                s.x = s.x.sub(e.scale(x));
                s.v = v.sub(e.scale(held));
            }
        }
    }
}

/// How far a bare breast with soft tissue is shown from its place, pose by pose, while that goes along `targets` (30 a
/// second) and it points along `points`: the free swing alone, for tests of what hangs on it.
#[cfg(test)]
pub(crate) fn swings_along(targets: &[Vec3], points: &[Vec3], cfg: &BodyPhysicsConfig, big: f32) -> Vec<Vec3> {
    let (k, c) = heavier(sized((cfg.softness, cfg.settling), big), cfg.breast_weight);
    let side = [cfg.swing_left_right; 2];
    let (mut x, mut v) = (targets[0], Vec3::ZERO);
    let mut from = targets[0];
    targets.iter().zip(points).map(|(to, points)| {
        let ways = Ways::of(Some(*points), [[cfg.swing_up, cfg.swing_down], [cfg.swing_forward, cfg.swing_back], side]);
        let free = MAX_OFF * (1.0 + BIG_FURTHER * big) * ways.widest();
        let pull = Pull { k, c: c * (1.0 + SOFT_STILLER), wall: SOFT_START * free / cfg.breast.max(1e-3), wall_k: k * cfg.breast_weight.min(1.0), heavy: cfg.breast_weight.max(1.0), up: DOWN.scale(-1.0), ways, goes: to.sub(from).scale(30.0 * ALONG), fine: 1.0, touch: None };
        for step in 0..(STEPS_PER_S / 30.0) as u32 {
            let to = on_its_way(from, *to, step, STEPS_PER_S / 30.0);
            let h = (1.0 / STEPS_PER_S) as f32;
            v = v.add(pull.accel(x.sub(to), v).scale(h));
            x = x.add(v.scale(h));
        }
        from = *to;
        let shown = x.sub(*to).scale(cfg.breast);
        let ahead = points.normalize();
        shown.sub(ahead.scale(shown.dot(ahead) * BIG_LESS_FRONT * big))
    }).collect()
}

#[cfg(test)]
pub(crate) fn hers_now() -> BodyPhysicsConfig {
    // What was tried 12-29 in the morning.
    if std::env::var("HERS").is_ok_and(|v| v == "high") {
        return BodyPhysicsConfig { breast: 1.5, softness: 0.45, settling: 0.0, sag: 0.535, swing_up: 3.0, swing_down: 0.0, swing_forward: 0.673, swing_back: 0.26, swing_left_right: 1.0, breast_weight: 1.0, ..BodyPhysicsConfig::default() };
    }
    // Hers of 12-29, calmer already.
    if std::env::var("HERS").is_ok_and(|v| v == "calm") {
        return BodyPhysicsConfig { breast: 1.0, softness: 0.25, settling: 0.0, sag: 0.535, swing_up: 2.05117, swing_down: 0.0, swing_forward: 0.67347, swing_back: 0.26028, swing_left_right: 1.0, breast_weight: 2.31143, ..BodyPhysicsConfig::default() };
    }
    BodyPhysicsConfig { breast: 1.559, softness: 0.25, settling: 0.25, sag: 0.535, swing_up: 2.05117, swing_down: 0.0, swing_forward: 0.67347, swing_back: 0.26028, swing_left_right: 2.52167, breast_weight: 2.31143, ..BodyPhysicsConfig::default() }
}

/// How far, how far past its place after she stops at 3 s, how long until it stays within 2 mm, how fast at most, and how
/// far a frame lies from a smooth line through the two before and after it (worst, mean), of (seconds, mm).
#[cfg(test)]
pub(crate) fn calm(l: &[(f32, f32)], name: &str) -> String {
    let after: Vec<&(f32, f32)> = l.iter().filter(|p| p.0 > 3.0).collect();
    let most = l.iter().filter(|p| p.0 > 1.0).fold(0.0f32, |a, p| a.max(p.1.abs()));
    let stops = name.contains("stop") || name == "turning";
    // Every turn of it after the stop, the first is how it is left behind.
    let turns: Vec<f32> = after.windows(3).filter(|w| (w[1].1 - w[0].1) * (w[2].1 - w[1].1) < 0.0 && w[1].1.abs() > 1.0 && w[1].0 > 3.1).map(|w| w[1].1).collect();
    let still = after.iter().rev().find(|p| p.1.abs() > 2.0).map_or(0.0, |p| p.0 - 3.0);
    let (mut worst, mut mean, mut many, mut fast) = (0.0f32, 0.0f32, 0, 0.0f32);
    for w in l.windows(5).filter(|w| w[0].0 > 1.0) {
        let at = [0usize, 1, 3, 4].iter().map(|&i| w[i].1 * [0usize, 1, 3, 4].iter().filter(|&&j| j != i).map(|&j| (w[2].0 - w[j].0) / (w[i].0 - w[j].0)).product::<f32>()).sum::<f32>();
        // Around a stop of the whole game nothing can be smooth: how far it goes in one frame there says it.
        if w[4].0 - w[0].0 < 0.2 { worst = worst.max((w[2].1 - at).abs()); mean += (w[2].1 - at).abs(); many += 1; }
    }
    for w in l.windows(2).filter(|w| w[0].0 > 1.0) { fast = fast.max((w[1].1 - w[0].1).abs()); }
    let stop = if stops { format!(" turns {:.0?} still after {still:.2} s", &turns[..turns.len().min(5)]) } else { String::new() };
    format!("most {most:.1} step {fast:.1} jitter {worst:.2}/{:.2}{stop}", mean / many.max(1) as f32)
}

/// Where a breast belongs at a step of a pose: it does not jump there at the first one.
fn on_its_way(from: Vec3, target: Vec3, step: u32, steps: f64) -> Vec3 {
    from.add(target.sub(from).scale(((step + 1) as f64 / steps) as f32))
}

fn swing(s: &mut Spring, target: Vec3, pull: &Pull, dt: f64) {
    if dt <= 0.0 {
        return;
    }
    let steps = (dt * STEPS_PER_S * pull.fine).ceil().max(1.0);
    let h = (dt / steps) as f32;
    let (from, end) = (s.from, target);
    for step in 0..steps as u32 {
        let target = on_its_way(from, end, step, steps);
        let a = pull.accel_at(s.x.sub(target), s.v, step as f32 * h);
        s.v = s.v.add(a.scale(h));
        s.x = s.x.add(s.v.scale(h));
        pull.pin(s, target);
    }
}

/// Both breasts' springs in the same steps, each feeling the other where it is (`breast_meet::Touch::both`).
fn swing_pair(s: [&mut Spring; 2], target: [Vec3; 2], pull: [Pull; 2], touch: &Touch, dt: f64) {
    if dt <= 0.0 {
        return;
    }
    let [a, b] = s;
    let steps = (dt * STEPS_PER_S * pull[0].fine.max(pull[1].fine)).ceil().max(1.0);
    let h = (dt / steps) as f32;
    let (from, end) = ([a.from, b.from], target);
    for step in 0..steps as u32 {
        let target = [0, 1].map(|i| on_its_way(from[i], end[i], step, steps));
        let d = [a.x.sub(target[0]), b.x.sub(target[1])];
        let push = touch.both(d, [a.v, b.v]);
        for (i, s) in [&mut *a, &mut *b].into_iter().enumerate() {
            let acc = pull[i].accel(d[i], s.v).add(push[i]);
            s.v = s.v.add(acc.scale(h));
            s.x = s.x.add(s.v.scale(h));
            pull[i].pin(s, target[i]);
        }
    }
}

/// Pull of the soft wall a free swing meets past `wall` (metres from its place, in the spring's own measure): it
/// grows with the depth and brakes the outward speed, so a big swing slows down before its limit instead of running
/// on and being cut at the limit (that cut shows as a jerk at every turn of a big, soft swing).
fn walled(d: Vec3, v: Vec3, k: f32, c: f32, wall: f32) -> Vec3 {
    let len = d.len();
    if !(wall > 0.0 && len > wall) {
        return Vec3::ZERO;
    }
    let out = d.scale(1.0 / len);
    let depth = (len - wall) / wall;
    let speed = v.dot(out).max(0.0);
    out.scale(-(WALL_PULL * k * (len - wall) * (1.0 + depth) + WALL_BRAKE * c * speed))
}

/// The same spring, and the skin kept out of her hands during every step. `amount` is the share of the swing that is
/// shown and `lift` a resting offset on top: the skin that must stay out is the one shown, so a push is never doubled
/// or lost. Returns the hand capsules (by id) that touched it.
#[allow(clippy::too_many_arguments)]
fn swing_touching(
    s: &mut Spring,
    target: Vec3,
    lift: Vec3,
    pull: &Pull,
    dt: f64,
    surface: &Surface,
    caps: &[Capsule],
    amount: f32,
    grip: f32,
    most: f32,
    budget: &mut f32,
) -> u64 {
    if dt <= 0.0 {
        return 0;
    }
    let steps = (dt * STEPS_PER_S * pull.fine).ceil().max(1.0);
    let h = (dt / steps) as f32;
    // Below this the swing is hardly shown; what is shown is kept out of the hands after the spring instead.
    let moves = amount >= 0.05;
    // Share of a sliding hand's speed the skin takes on in one step, and in the whole frame (a slow hand).
    let hold_step = 1.0 - (1.0 - grip).powf(h * 60.0);
    let hold_frame = 1.0 - (1.0 - grip).powf(dt as f32 * 60.0);
    let mut touched = 0u64;
    // A hand piece that moves less than this in a frame and did not touch at the last pose is only looked at in
    // the last step: it cannot pass the skin. The rest is looked at in every step.
    let slow = |cap: &Capsule| cap.was[0].dist(cap.now[0]).max(cap.was[1].dist(cap.now[1])) < SLOW_HAND;
    let mut fast = s.touching;
    // Where the spring was shown at the end of the last pose: holding the skin back there costs no push.
    let (from, end) = (s.from, target);
    let start = s.x.sub(from).scale(amount);
    for cap in caps {
        if !slow(cap) {
            fast |= 1 << cap.id;
        }
    }
    for step in 0..steps as u32 {
        let target = on_its_way(from, end, step, steps);
        let a = pull.accel_at(s.x.sub(target), s.v, step as f32 * h);
        s.v = s.v.add(a.scale(h));
        s.x = s.x.add(s.v.scale(h));
        // A hand may push it any way, also one with no range of its own.
        if !moves {
            continue;
        }
        let last = step + 1 == steps as u32;
        let u = (step + 1) as f32 / steps as f32;
        for cap in caps {
            let is_fast = fast & (1 << cap.id) != 0;
            if !last && !is_fast {
                continue;
            }
            let hold = if is_fast { hold_step } else { hold_frame };
            let shown = s.x.sub(target).scale(amount).add(lift);
            let Some((n, need, t)) = surface.meets(target, shown, cap, cap.at(u)) else { continue };
            touched |= 1 << cap.id;
            let free = (start.dot(n) - s.x.sub(target).scale(amount).dot(n)).max(0.0);
            let push = need.min(free + *budget).min(forearm_room(cap.id, shown.sub(lift)));
            *budget -= (push - free).max(0.0);
            s.x = s.x.add(n.scale(push / amount));
            if push < need {
                // Held back (too fast, or a forearm at its limit): the hand goes in for now, without throwing the skin.
                let back = s.v.dot(n);
                if back < 0.0 {
                    s.v = s.v.sub(n.scale(back));
                }
                continue;
            }
            // In spring terms: what is shown moves `amount` times as fast as the spring, and no faster in than a
            // hand may push.
            let mut hand = cap.speed(t, dt as f32).scale(1.0 / amount);
            let fastest = PUSH_SPEED / amount;
            let pushing = hand.dot(n);
            if pushing > fastest {
                hand = hand.sub(n.scale(pushing - fastest));
            }
            let mut rel = s.v.sub(hand);
            let into = rel.dot(n);
            if into < 0.0 {
                rel = rel.sub(n.scale(into));
            }
            let slide = rel.sub(n.scale(rel.dot(n)));
            s.v = hand.add(rel.sub(slide.scale(hold)));
        }
    }
    if touched != 0 && moves {
        // Skin pressed far past what is shown must not come back like a catapult.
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

/// How much further a hand piece may push skin that is shown `shown` away from its place: no limit but a forearm's.
fn forearm_room(id: u8, shown: Vec3) -> f32 {
    if FOREARMS & (1 << id) != 0 { (FOREARM_MOST - shown.len()).max(0.0) } else { f32::INFINITY }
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

impl Set {
    /// Looks the bones up. `None` while the body has no springs to offer (still streaming in, or another body).
    unsafe fn resolve(skel: usize, index_of: impl Fn(u32) -> Option<i32>) -> Option<Self> {
        unsafe { Self::resolve_with(skel, index_of, SOFT, &SKIN_TAGS) }
    }

    /// The same with other skin points (`soft`, their bones `skin_tags`), for the tests.
    unsafe fn resolve_with(
        skel: usize,
        index_of: impl Fn(u32) -> Option<i32>,
        soft: [Soft; 4],
        skin_tags: &[u32],
    ) -> Option<Self> {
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
                touching: 0,
                ignored: 0,
                shape: None,
                turn: Turn::default(),
                sag: 0.0,
                press: [0.0; 3],
                shown_push: Vec3::ZERO,
                from: Vec3::ZERO,
            })
        });
        if springs.iter().all(Option::is_none) {
            return None;
        }

        let mut followers: Vec<Follower> = FOLLOWERS
            .iter()
            .filter(|&&(_, spring, _)| match spring {
                BOTH_BREASTS => springs[0].is_some() && springs[1].is_some(),
                one => springs[one].is_some(),
            })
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
        let skin: Vec<Option<i32>> =
            skin_tags.iter().take(MAX_SKIN).map(|&tag| index_of(tag).filter(|&b| b >= 0 && b < layout.total)).collect();
        // Which spring each skin bone swings with: the spring bone itself or a bone below it.
        let under = skin
            .iter()
            .map(|&bone| {
                let mut path = Vec::new();
                let mut cur = bone?;
                for _ in 0..16 {
                    if let Some(j) = springs.iter().position(|s| s.as_ref().is_some_and(|s| s.bone == cur)) {
                        path.reverse();
                        return Some((j, path));
                    }
                    path.push(cur);
                    cur = unsafe { layout.parent(cur) };
                    if cur < 0 {
                        return None;
                    }
                }
                None
            })
            .collect();
        let hands = HAND_TAGS.map(|side| side.map(|tag| index_of(tag).filter(|&b| b >= 0 && b < layout.total)));
        let tips = [0, 1].map(|i| {
            let s = springs[i].as_ref()?;
            known(TIP_TAGS[i]).filter(|&(_, parent)| parent == s.bone).map(|(bone, _)| bone)
        });
        Some(Self {
            layout,
            springs,
            followers,
            skin,
            under,
            soft,
            surfaces: Box::new([None, None, None, None]),
            hands,
            tips,
            was: [[None; PIECES.len()]; 2],
            chain,
            last_s: f64::NEG_INFINITY,
            even: 0.0,
            by_clock: false,
            uneven: [0.0; 2],
            went: [[Vec3::ZERO; 2]; 2],
            size: SizeWatch { said_s: f64::NEG_INFINITY, ..SizeWatch::default() },
            bound_s: 0.0,
            proven: false,
            inner: breast_meet::INNER,
            pressed: 0.0,
            squash: [None; 2],
            meet_last: None,
            meet_due: 0,
            meet: None,
        })
    }

    fn found(&self) -> (usize, usize) {
        (self.springs.iter().flatten().count(), self.followers.len())
    }

    /// Skin bones and hand bones found.
    fn touch_found(&self) -> (usize, usize) {
        (self.skin.iter().flatten().count(), self.hands.iter().flatten().flatten().count())
    }

    /// The skin bones as they are this pose, before anything swings. A bone that swings with a spring is placed from
    /// where that spring belongs (`at`), so an offset left in the pose from the last frame does not count twice.
    unsafe fn skin_bones(&self, pose: &Pose, at: &[Option<Placed>; 4]) -> [Option<Frame>; MAX_SKIN] {
        let mut out = [None; MAX_SKIN];
        for (k, bone) in self.skin.iter().enumerate().take(MAX_SKIN) {
            let Some(bone) = *bone else { continue };
            let got = match &self.under[k] {
                Some((j, path)) => at[*j].and_then(|p| p.own).and_then(|own| {
                    path.iter().try_fold(own, |(q, t, s), &b| {
                        let slot = unsafe { pose.slot(b) }?;
                        let (lq, lt, ls) =
                            (unsafe { pose.local_q(slot) }?, unsafe { pose.local_t(slot) }?, unsafe { pose.local_s(slot) }?);
                        let moved = q.rotate_vec(Vec3::new(s[0] * lt[0], s[1] * lt[1], s[2] * lt[2]));
                        Some((q.mul(lq).normalize(), t.add(moved), [s[0] * ls[0], s[1] * ls[1], s[2] * ls[2]]))
                    })
                }),
                None => unsafe { pose.slot(bone) }.and_then(|slot| unsafe { pose.object(slot) }),
            };
            out[k] = got.filter(|o| finite(o.1) && o.2.iter().all(|v| v.is_finite())).map(Frame::new);
        }
        out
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
                out[n] = Capsule { was, now, r: piece.r, id: (side * PIECES.len() + k) as u8 };
                n += 1;
            }
        }
        n
    }

    /// One pose of this skeleton, after the game (and the bone sliders) finished it. Returns the largest swing.
    /// The breasts' inner skin for this pose and what each breast's spring feels of the other (`breast_meet`), when they
    /// can come together in it. Measured when the swing could bring them that close, and every `MEET_EVERY` poses
    /// otherwise (her pose changes the gap too).
    #[allow(clippy::too_many_arguments)]
    unsafe fn meet(
        &mut self,
        pose: &Pose,
        at: &[Option<Placed>; 4],
        bones: &mut Option<[Option<Frame>; MAX_SKIN]>,
        amount: f32,
        breast: (f32, f32),
        still: f32,
        weight: f32,
        limits: [(f32, f32); 2],
        dt: f64,
        skip: bool,
    ) -> (Option<Meet>, [Option<Touch>; 2]) {
        let none = (None, [None; 2]);
        if skip || amount < 0.05 {
            return none;
        }
        let (Some(pl), Some(pr), Some(sl), Some(sr)) = (at[0], at[1], self.springs[0], self.springs[1]) else { return none };
        let near = |p: &Placed, s: &Spring| s.moving && s.x.sub(p.target).len() <= RESET_DIST;
        if !(near(&pl, &sl) && near(&pr, &sr)) {
            return none;
        }
        let shown = |p: &Placed, s: &Spring| s.x.sub(p.target).scale(amount).add(p.hang);
        let possible = self.meet_last.is_none_or(|(n, nearest)| {
            let reach = (sl.v.len() + sr.v.len()) * amount * dt as f32 * 2.0;
            shown(&pl, &sl).sub(shown(&pr, &sr)).dot(n) + reach + MEET_MARGIN > nearest
        });
        if !possible && self.meet_due > 0 {
            self.meet_due -= 1;
            return none;
        }
        self.meet_due = MEET_EVERY;
        let b = *bones.get_or_insert_with(|| unsafe { self.skin_bones(pose, at) });
        let under = &self.under;
        let moves = |side: usize| move |k: u8| under.get(k as usize).is_some_and(|u| u.as_ref().is_some_and(|u| u.0 == side));
        let (left, right) = (moves(0), moves(1));
        let size = [pl, pr].map(|p| p.own.map_or(1.0, |(_, _, s)| (s[0].abs() + s[1].abs() + s[2].abs()) / 3.0));
        let meet = Meet::new(
            self.inner,
            |k| b.get(k as usize).copied().flatten(),
            [&left, &right],
            [pl.target, pr.target],
            [pl.pq, pr.pq],
            size,
        );
        self.meet_last = meet.map(|m| (m.n, m.nearest()));
        let Some(m) = meet else { return none };
        self.meet = Some(m);
        // The contact goes by the spring at 100% weight: what it weighs only slows how it answers.
        let k = (stiller(sized(breast, pl.big), still).0 + stiller(sized(breast, pr.big), still).0) * 0.5;
        let (k, c) = Touch::pull(k, weight);
        let touch = |side: usize, other: &Spring, other_at: &Placed| Touch {
            meet: m,
            side,
            amount: [amount; 2],
            lift: [pl.hang, pr.hang],
            limits,
            other_x: other.x,
            other_v: other.v,
            other_target: other.from,
            other_goes: if dt > 0.0 { other_at.target.sub(other.from).scale(1.0 / dt as f32) } else { Vec3::ZERO },
            k,
            c,
        };
        (meet, [Some(touch(0, &sr, &pr)), Some(touch(1, &sl, &pl))])
    }

    /// Shows how far the breasts are pressed into each other: each breast bone squashed across (towards the other) and
    /// moved out a little, eased; nothing at all once they are apart. Held off while Top Press reads a new outfit (it
    /// fits to her bones as they are).
    #[allow(clippy::too_many_arguments)]
    unsafe fn press_breasts(
        &mut self,
        pose: &Pose,
        at: &[Option<Placed>; 4],
        meet: Option<Meet>,
        shown: [Option<Vec3>; 2],
        room: &Room,
        dt: f64,
        again: bool,
    ) {
        if !again {
            let want = match (meet, shown) {
                (Some(m), [Some(l), Some(r)]) if !crate::top_press::is_reading() => m.depth([l, r]),
                _ => 0.0,
            };
            self.pressed = breast_meet::eased(self.pressed, want, dt as f32);
            self.squash = [None; 2];
            if let (Some(m), true) = (self.meet, self.pressed > 0.0) {
                let covered = room.layered || room.breasts < 1.0 || room.support > 0.0;
                for (i, sq) in self.squash.iter_mut().enumerate() {
                    let Some(own) = at[i].and_then(|p| p.own) else { continue };
                    let toward = if i == 0 { m.n } else { m.n.scale(-1.0) };
                    let (share, out) = m.squash(i, self.pressed);
                    let local = own.0.conj().rotate_vec(toward);
                    *sq = Some((breast_meet::squashed(local, share, breast_meet::grow(covered)), toward.scale(-out)));
                    breast_meet::MOST.fetch_max((share * 1000.0) as u32, Ordering::Relaxed);
                }
            }
            if want > 0.0 {
                breast_meet::POSES.fetch_add(1, Ordering::Relaxed);
                breast_meet::DEEPEST.fetch_max((want * 100_000.0) as u32, Ordering::Relaxed);
            }
        }
        for i in 0..2 {
            let (Some((sizes, shift)), Some(p), Some(off)) = (self.squash[i], at[i], shown[i]) else { continue };
            let Some(s) = &mut self.springs[i] else { continue };
            let by = room.breasts;
            let [x, y, z] = s.size.base;
            let add = Vec3::new(x * (by * sizes[0] - 1.0), y * (by * sizes[1] - 1.0), z * (by * sizes[2] - 1.0));
            unsafe { pose.set_local_s(p.slot, s.size.put(add)) };
            unsafe { pose.set_local_t(p.slot, s.local.put(into_parent(off.add(shift), p.pq, p.ps))) };
        }
    }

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
        let rests = since <= 0.0 || since > FROZEN_S;
        let frozen = !rests && since > MAX_STEP_S;
        if fresh || frozen {
            self.even = 0.0;
        } else if !again {
            let even = if self.even > 0.0 { self.even } else { since };
            self.even = even + (since.clamp(even * 0.4, even * 2.5) - even) * EVENS;
        }
        let dt = if again {
            0.0
        } else if rests || frozen {
            since.clamp(0.0, 1.0 / 30.0)
        } else if self.by_clock || since > LONG_FRAME * self.even {
            since
        } else {
            self.even
        };

        let ease = if fresh || at_once() { 1.0 } else { 1.0 - (-(dt as f32) / SAG_EASE_S).exp() };
        let own = room.motion;
        let bounce = own.bounce.unwrap_or(cfg.breast);
        let breast = (own.softness.unwrap_or(cfg.softness), own.settling.unwrap_or(cfg.settling));
        // Sag and the clothes' support: the breast bone's turn and how still the breasts are held (`sag_shape`).
        let (sag, support) = room.sag(cfg.sag);
        let hold = crate::sag_shape::hold(sag, support);
        let left_right = own.left_right.unwrap_or(cfg.swing_left_right);
        let swing_ranges = [
            [own.up.unwrap_or(cfg.swing_up), own.down.unwrap_or(cfg.swing_down)],
            [own.forward.unwrap_or(cfg.swing_forward), own.back.unwrap_or(cfg.swing_back)],
            [left_right, left_right],
        ];
        let weight = own.weight.unwrap_or(cfg.breast_weight);
        let weight = if weight.is_finite() { weight.clamp(WEIGHT_RANGE.0, WEIGHT_RANGE.1) } else { 1.0 };
        let butt = stiffness(cfg.butt_softness, cfg.butt_settling);
        // Never raise just one side.
        let both_butt = self.springs[2].is_some() && self.springs[3].is_some();
        let rear = if both_butt { cfg.butt_height_mm * 0.001 } else { 0.0 };

        let mut caps = [NO_CAPSULE; ALL];
        let mut hers = [NO_CAPSULE; CAPSULES];
        let mut ncaps = unsafe { self.capsules(&pose, cfg, fresh, again, &mut hers) };
        caps[..ncaps].copy_from_slice(&hers[..ncaps]);
        // Other people's bodies, for the breasts only (their ids are from `others::FIRST_ID`).
        if cfg.hand_contact {
            ncaps += crate::others::capsules(skel, now_s, fresh, again, &mut caps[ncaps..]);
        }
        let push_most = cfg.hand_push_mm * 0.001;

        // Where each spring bone belongs this pose, before anything swings.
        let mut at: [Option<Placed>; 4] = [None; 4];
        for (i, place) in at.iter_mut().enumerate() {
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
            // The size under clothes first: the skin under her hands is measured with it.
            if unsafe { pose.local_s(slot) }.is_some_and(|size| s.size.take(size)) {
                let by = if i < 2 { room.breasts } else { room.butt } - 1.0;
                let [x, y, z] = s.size.base;
                unsafe { pose.set_local_s(slot, s.size.put(Vec3::new(x * by, y * by, z * by))) };
            }
            // A breast hangs with gravity: turned down about its bone, as far as the clothes let it.
            let (mut hang, mut turned, mut points, mut put_q) = (Vec3::ZERO, Vec3::ZERO, None, None);
            if i < 2 && !again {
                let want = hold.turn;
                s.sag += (want - s.sag) * ease;
            }
            let raw = unsafe { pose.local_q_raw(slot) }.filter(|q| i < 2 && s.turn.take(*q));
            let lq = raw.map(|_| Quat::from_arr(s.turn.base)).or_else(|| unsafe { pose.local_q(slot) });
            let ls = unsafe { pose.local_s(slot) };
            let mut own = match (lq, ls) {
                (Some(lq), Some(ls)) => Some((pq.mul(lq).normalize(), target, [ps[0] * ls[0], ps[1] * ls[1], ps[2] * ls[2]])),
                _ => None,
            };
            if let Some((_, _, s)) = own.filter(|_| i == 0 && !again)
                && let Some((before, times)) = self.size.see((s[0] * s[1] * s[2]).abs().cbrt(), now_s)
            {
                tracing::info!("vi_body [breast size]: {before:.2}x to {:.2}x from one pose to the next, {times} jumps since the last line", self.size.last);
            }
            if let (Some(_), Some(lq)) = (raw, lq) {
                let mut put = lq;
                let tip = self.tips[i].and_then(|b| unsafe { pose.slot(b) }).and_then(|t| unsafe { pose.local_t(t) });
                if let (Some((oq, _, os)), Some(t)) = (own, tip) {
                    // From the breast bone to its middle bone: the way it points, in the skeleton's space.
                    let d = oq.rotate_vec(Vec3::new(t[0] * os[0], t[1] * os[1], t[2] * os[2]));
                    points = finite(d).then_some(d);
                    let axis = d.cross(DOWN);
                    let len = d.len();
                    // Pointing along gravity (lying on her back or front) it has nowhere to turn.
                    let angle = if len > 1e-4 { s.sag * MAX_SAG_RAD * (axis.len() / len).min(1.0) } else { 0.0 };
                    if angle.abs() > 1e-4 && finite(d) {
                        let r = Quat::from_axis_angle(axis, angle);
                        put = pq.conj().mul(r).mul(pq).mul(lq).normalize();
                        turned = r.rotate_vec(d).sub(d);
                        points = Some(d.add(turned));
                        // Its middle keeps as far forward as before: it hangs down, not back into her chest.
                        let fw = d.scale(1.0 / len);
                        hang = fw.scale(-turned.dot(fw));
                        own = own.map(|(_, t, s)| (pq.mul(put).normalize(), t, s));
                    }
                }
                unsafe { pose.set_local_q(slot, s.turn.put(put)) };
                put_q = Some(put);
            }
            let mut press = Vec3::ZERO;
            if i < 2 {
                if !again {
                    for (shown, want) in s.press.iter_mut().zip(room.press.way[i]) {
                        *shown += (if want.is_finite() { want } else { 0.0 } - *shown) * ease;
                    }
                }
                press = pq.rotate_vec(Vec3::new(s.press[0], s.press[1], s.press[2]));
                hang = hang.add(press);
            }
            // Size with the sliders (and the room under clothes): 1 at the game's size, 2.5 counts as fully big.
            let big = match own {
                Some((_, _, sz)) if i < 2 => (((sz[0].abs() + sz[1].abs() + sz[2].abs()) / 3.0 - 1.0) / 1.5).clamp(0.0, 1.0),
                _ => 0.0,
            };
            *place = Some(Placed { slot, pq, ps, target, own, hang, turned, press, big, points, put: put_q });
        }
        if let (false, Some(p), Some(s)) = (again || rests || frozen, &at[0], &self.springs[0]) {
            let went = p.target.sub(s.from);
            for (n, by) in [since, self.even].into_iter().enumerate() {
                let went = went.scale(1.0 / by.max(1e-3) as f32);
                let [last, before] = self.went[n];
                self.uneven[n] += (went.sub(last).sub(last.sub(before)).len().min(3.0) - self.uneven[n]) * CLOCKS;
                self.went[n] = [went, last];
            }
            let [clock, even] = self.uneven;
            self.by_clock = if self.by_clock { clock < even * 1.1 } else { clock < even * 0.8 };
        }
        for (p, s) in at.iter().zip(&mut self.springs) {
            let (Some(p), Some(s)) = (p, s) else { continue };
            let went = p.target.sub(s.from);
            if frozen && s.moving && went.len() <= RESET_DIST {
                s.x = s.x.add(went);
                s.from = p.target;
            }
        }
        // The skin is only measured when a hand is close to a breast or the butt (most poses it is not): within
        // reach of where its skin was last time, or near the bone before it was ever measured.
        let mut close = [false; 4];
        for (i, p) in at.iter().enumerate() {
            let (Some(p), Some(s)) = (p, &self.springs[i]) else { continue };
            let swing = s.x.sub(p.target).len() * bounce.max(cfg.butt).max(1.0) + push_most + 0.05;
            let (mid, reach) = s.shape.map_or((p.target, CLOSE), |(mid, reach)| (p.target.add(mid), reach + swing));
            close[i] = caps[..ncaps].iter().filter(|cap| i < 2 || (cap.id as usize) < FIRST_ID).any(|cap| {
                let (c, r) = cap.bounds();
                c.dist(mid) < r + reach
            });
        }
        let mut bones = (!again && close.contains(&true)).then(|| unsafe { self.skin_bones(&pose, &at) });
        // How far each breast swings freely before it eases into its limit (as shown below).
        let limits = [0, 1].map(|i| match at[i] {
            _ if room.is_stiff() => (SOFT_START * MAX_OFF_LAYERED, MAX_OFF_LAYERED),
            Some(p) => {
                let most = MAX_OFF * (1.0 + BIG_FURTHER * p.big) * Ways::of(p.points, swing_ranges).widest();
                (SOFT_START * most, most)
            }
            None => (0.0, 0.0),
        });
        let gives = crate::top_press::skin::soft::gives();
        let (meet, touches) =
            unsafe { self.meet(&pose, &at, &mut bones, bounce * (1.0 - hold.still), breast, hold.still, weight, limits, dt, rests || again) };
        let mut shown_off: [Option<Vec3>; 2] = [None; 2];
        let from = std::array::from_fn::<Vec3, 4, _>(|i| self.springs[i].map_or(Vec3::ZERO, |s| s.from));
        // In the steps of a pose a breast's place goes along as far as it is soft tissue; the rest is there from the first step.
        for (i, (p, s)) in at.iter().zip(&mut self.springs).enumerate() {
            if let (Some(p), Some(s)) = (p, s) {
                s.from = p.target.add(s.from.sub(p.target).scale(if i < 2 { (gives / GOES_ALONG).min(1.0) } else { 0.0 }));
            }
        }
        // The spring of each bone this pose (`touch`: what a breast feels of the other).
        let pull_of = |i: usize, p: &Placed, touch: Option<Touch>| {
            let (k, c) = if i < 2 { heavier(stiller(sized(breast, p.big), hold.still), weight) } else { butt };
            // With soft tissue on them they are heavy flesh, not a ball on a string: one or two swings and still.
            let c = if i < 2 { c * (1.0 + SOFT_STILLER * gives) } else { c };
            let amount = if i < 2 { bounce * (1.0 - hold.still) } else { cfg.butt };
            // Where its free limit starts to ease in, in the spring's own measure (what is shown is `amount` times it).
            let free = match i {
                0 | 1 if room.is_stiff() => MAX_OFF_LAYERED,
                0 | 1 => MAX_OFF * (1.0 + BIG_FURTHER * p.big),
                _ if room.butt < 1.0 => MAX_OFF_COVERED,
                _ => MAX_OFF,
            };
            // Her own ranges of swing (or the top's): the limits go as far as the widest.
            let ways = if i < 2 { Ways::of(p.points, swing_ranges) } else { Ways::SAME };
            let free = free * ways.widest();
            let fine = if i < 2 { (1.0 / weight as f64).max(1.0).ceil() } else { 1.0 };
            let wall_k = if i < 2 { k * weight.min(1.0) } else { k };
            let heavy = if i < 2 { weight.max(1.0) } else { 1.0 };
            let goes = if i < 2 && dt > 0.0 && !rests && p.target.sub(from[i]).len() <= RESET_DIST { p.target.sub(from[i]).scale(ALONG * gives / dt as f32) } else { Vec3::ZERO };
            Pull { k, c, wall: SOFT_START * free / amount.max(1e-3), wall_k, heavy, up: DOWN.scale(-1.0), ways, goes, fine, touch }
        };
        // No hand near either breast: they swing together, each feeling the other where it really is in every step.
        // With a hand on one, each feels the other as it was moving at the start of the pose.
        let paired = touches[0].is_some() && !close[0] && !close[1];
        if let (true, Some(touch), [Some(pl), Some(pr), ..]) = (paired, touches[0], at) {
            let pulls = [pull_of(0, &pl, None), pull_of(1, &pr, None)];
            if let [Some(a), Some(b), ..] = &mut self.springs {
                swing_pair([a, b], [pl.target, pr.target], pulls, &touch, dt);
            }
        }

        let mut out = [Vec3::ZERO; 4];
        let mut largest = 0.0f32;
        for i in 0..4 {
            let Some(p) = at[i] else { continue };
            let Some(s) = &mut self.springs[i] else { continue };
            let target = p.target;
            if rests || !s.moving || s.x.sub(target).len() > RESET_DIST {
                s.x = target;
                s.from = target;
                s.v = Vec3::ZERO;
                s.moving = true;
                s.touching = 0;
            }
            // Big breasts are heavy on a soft spring: slower, longer swing that settles later (`sized`).
            // Firm breasts and push-up tops hold them still: a stiffer spring and less of its swing shown.
            let amount = if i < 2 { bounce * (1.0 - hold.still) } else { cfg.butt };
            // A resting offset on top of the spring: it never adds momentum.
            let lift = if i >= 2 { Vec3::new(0.0, 0.0, rear) } else { p.hang };
            // A second pass in the same frame finds the same skin.
            if !again {
                let under = &self.under;
                self.surfaces[i] = match &bones {
                    Some(b) if close[i] => Surface::new(
                        self.soft[i],
                        target,
                        |k| b.get(k as usize).copied().flatten(),
                        |k| under.get(k as usize).is_some_and(|u| u.as_ref().is_some_and(|u| u.0 == i)),
                        (i < 2).then_some((p.pq, i)),
                    ),
                    _ => None,
                };
                if let Some(sf) = self.surfaces[i].as_mut().filter(|_| i < 2) {
                    sf.gives = gives;
                }
            }
            let surface = self.surfaces[i].as_ref();
            if let Some(sf) = surface {
                s.shape = Some((sf.mid, sf.reach));
            }
            // Near hands only: the rest cannot reach the skin in this frame.
            let mut near = [NO_CAPSULE; ALL];
            let (mut nnear, mut near_ids) = (0, 0u64);
            if let Some(sf) = surface {
                let reach = s.x.sub(target).len() * amount.max(1.0) + push_most + sf.reach + 0.05;
                let mid = target.add(lift).add(sf.mid);
                for cap in caps[..ncaps].iter().filter(|cap| i < 2 || (cap.id as usize) < FIRST_ID) {
                    let (bc, br) = cap.bounds();
                    if bc.dist(mid) < br + reach {
                        near[nnear] = *cap;
                        nnear += 1;
                        near_ids |= 1 << cap.id;
                    }
                }
            }
            // A hand that is already deep in the skin when this pose starts did not press there (a cut, a snap of
            // the animation, a pose that puts her hand through her): the whole hand is let through until it is out.
            if !again {
                let hands = (0..2).map(|side| SIDE_MASK << (side * PIECES.len()));
                for hand in hands.chain((FIRST_ID..ALL).map(|id| 1u64 << id)) {
                    let mine = || near[..nnear].iter().filter(|c| (1u64 << c.id) & hand != 0);
                    let Some(sf) = surface.filter(|_| near_ids & hand != 0) else {
                        s.ignored &= !hand;
                        continue;
                    };
                    let shown = s.x.sub(target).scale(amount).add(lift);
                    let need = |cap: &Capsule, ends: [Vec3; 2]| sf.meets(target, shown, cap, ends).map_or(0.0, |t| t.1);
                    if s.ignored & hand != 0 {
                        if mine().all(|c| need(c, c.now) <= 0.0) {
                            s.ignored &= !hand;
                        }
                    } else if s.touching & hand == 0 && mine().any(|c| need(c, c.was) > DEEP_START) {
                        s.ignored |= hand;
                        IGNORES.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            let mut kept = 0;
            for j in 0..nnear {
                if s.ignored & (1 << near[j].id) == 0 {
                    near[kept] = near[j];
                    kept += 1;
                }
            }
            let near = &near[..kept];
            // A skirt or trousers hold most of a butt's swing, a hand cannot push it further either.
            let most_touched = if i >= 2 && room.butt < 1.0 { push_most.min(MAX_OFF_COVERED) } else { push_most };
            let mut touched = 0u64;
            // Where its free limit starts to ease in, in the spring's own measure (what is shown is `amount` times it).
            let pull = pull_of(i, &p, if i < 2 { touches[i] } else { None });
            let ways = pull.ways;
            // How far hands may push the shown skin in during this pose (`PUSH_SPEED`).
            let mut budget = PUSH_SPEED * dt as f32;
            match surface {
                Some(sf) if !near.is_empty() => {
                    touched = swing_touching(
                        s, target, lift, &pull, dt, sf, near, amount, cfg.hand_grip, most_touched, &mut budget,
                    );
                }
                // Both breasts already swung together, feeling each other in every step.
                _ if paired && i < 2 => {}
                _ => swing(s, target, &pull, dt),
            }
            let mut swung = s.x.sub(target).scale(amount);
            // Big breasts move up, down and sideways more than to and fro (free swing only, never a hand's push).
            if let (Some(d), true) = (p.points, touched == 0 && p.big > 0.0) {
                let fw = d.normalize();
                swung = swung.sub(fw.scale(swung.dot(fw) * BIG_LESS_FRONT * p.big));
            }
            let mut off = swung.add(lift);
            // What is shown stays out of her hands too (bounce near 0), as far as this pose's push allows. A second
            // pass in the same frame shows what the first one did.
            if again {
                off = off.add(s.shown_push);
            } else {
                let before = off;
                if let Some(sf) = surface {
                    for cap in near {
                        if let Some((n, need, _)) = sf.meets(target, off, cap, cap.now) {
                            off = off.add(n.scale(need.min(forearm_room(cap.id, off.sub(lift)))));
                            touched |= 1 << cap.id;
                        }
                    }
                }
                // It grows from last pose's by no more than this pose's push allows; it goes back at once.
                let full = off.sub(before);
                let most = s.shown_push.len() + budget.max(0.0);
                let len = full.len();
                if len > most {
                    off = before.add(full.scale(most / len));
                }
                s.shown_push = off.sub(before);
            }
            if again {
                touched |= s.touching;
            } else {
                s.touching = touched;
                for (id, count) in PIECE_TOUCHES.iter().enumerate() {
                    if touched & (1 << id) != 0 {
                        count.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            if !finite(off) {
                s.moving = false;
                off = Vec3::ZERO;
            }
            // The hang is where the breast rests, not a swing: the limits are on what comes on top of it.
            let mut off = off.sub(p.hang);
            let len = off.len();
            let hit = touched != 0;
            let most = match i {
                // A jacket over a top does not swing along: a hand cannot push the breast through it either.
                0 | 1 if room.is_stiff() => MAX_OFF_LAYERED,
                _ if hit => most_touched,
                2.. if room.butt < 1.0 => MAX_OFF_COVERED,
                _ => MAX_OFF,
            };
            if hit && !again {
                TOUCHES[i / 2].fetch_add(1, Ordering::Relaxed);
                DEEPEST.fetch_max((len.min(most) * 100_000.0) as u32, Ordering::Relaxed);
                WINDOW_DEEPEST.fetch_max((len.min(most) * 100_000.0) as u32, Ordering::Relaxed);
            }
            // Big breasts travel further when free.
            let most = if i < 2 && !hit && !room.is_stiff() { most * (1.0 + BIG_FURTHER * p.big) * ways.widest() } else { most };
            if hit {
                // A hand's push stops exactly at its limit.
                if len > most {
                    off = off.scale(most / len);
                }
            } else if len > SOFT_START * most {
                // A free swing eases into its limit instead of hitting a wall.
                off = breast_meet::eased_limit(off, SOFT_START * most, most);
            }
            // What a tight top keeps of the swing goes to the skin that is bare beside it.
            if i < 2 {
                use crate::top_press::skin::soft;
                let in_top = own.in_top.unwrap_or(cfg.top_bounce);
                let (kept, further) = soft::kept_of(soft::held_back(), in_top);
                let all = if swung.len() > most { swung.scale(most / swung.len()) } else { swung };
                let swing = all.scale(kept);
                off = off.add(all.scale(further - 1.0));
                soft::keeps_back(i, [swing.x, swing.y, swing.z], [all.x, all.y, all.z], own.cleavage.unwrap_or(cfg.cleavage_bounce), in_top);
                off = off.sub(swing);
            }
            let shown = off.len();
            // The tip lags behind its root: the bone tilts with a free swing as well as moving.
            let mut tilt = Vec3::ZERO;
            if let (Some(d), Some(put), false) = (p.points, p.put, hit) {
                let fw = d.normalize();
                let across = off.sub(fw.scale(off.dot(fw)));
                let angle = (SWING + SWING_BIG * p.big) * across.len() / d.len().max(1e-3);
                if angle > 1e-5 && finite(across) {
                    let r = Quat::from_axis_angle(d.cross(across), angle.min(0.5));
                    unsafe { pose.set_local_q(p.slot, s.turn.put(p.pq.conj().mul(r).mul(p.pq).mul(put).normalize())) };
                    tilt = r.rotate_vec(d).sub(d);
                }
            }
            off = off.add(p.hang);
            out[i] = off.sub(p.press).add(p.turned).add(tilt);
            largest = largest.max(shown);
            unsafe { pose.set_local_t(p.slot, s.local.put(into_parent(off, p.pq, p.ps))) };
            s.from = target;
            if i < 2 {
                shown_off[i] = Some(off);
            }
        }
        unsafe { self.press_breasts(&pose, &at, meet, shown_off, &room, dt, again) };
        let both = out[0].add(out[1]).scale(0.5);
        for f in &mut self.followers {
            let (Some(slot), Some(pslot)) = (unsafe { pose.slot(f.bone) }, unsafe { pose.slot(f.parent) }) else {
                continue;
            };
            let (Some((pq, _, ps)), Some(now)) = (unsafe { pose.object(pslot) }, unsafe { pose.local_t(slot) }) else {
                continue;
            };
            if f.local.take(now) {
                let add = into_parent(out.get(f.spring).copied().unwrap_or(both).scale(f.weight), pq, ps);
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

/// The three hand pieces that touched in the most poses, for the log.
fn top_pieces() -> String {
    let mut counts: Vec<(u32, usize)> =
        PIECE_TOUCHES.iter().enumerate().map(|(i, c)| (c.load(Ordering::Relaxed), i)).filter(|c| c.0 > 0).collect();
    if counts.is_empty() {
        return "no hand".into();
    }
    counts.sort_by(|a, b| b.0.cmp(&a.0));
    counts.iter().take(3).map(|&(n, i)| format!("{} {n}", capsule_name(i as u8))).collect::<Vec<_>>().join(", ")
}

pub(crate) fn now_s() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Her bones at the moment they were posed, springs and all, for the soft tissue: read at another moment they may be from
/// before the springs, or half of them.
pub(crate) struct Posed {
    pub(crate) skel: usize,
    pub(crate) words: Vec<u64>,
    pub(crate) slots: usize,
    pub(crate) at: f64,
    pub(crate) count: u64,
}
pub(crate) static POSED: Mutex<Posed> = Mutex::new(Posed { skel: 0, words: Vec::new(), slots: 0, at: 0.0, count: 0 });
/// The skeleton that is wanted; 0: none.
pub(crate) static POSE_WANTED: AtomicUsize = AtomicUsize::new(0);

fn keep_pose(skel: usize) {
    if POSE_WANTED.load(Ordering::Relaxed) != skel {
        return;
    }
    if let Some((words, slots)) = unsafe { Pose::read(skel) }.and_then(|p| p.whole()) {
        let mut kept = POSED.lock().unwrap_or_else(|e| e.into_inner());
        *kept = Posed { skel, words, slots, at: now_s(), count: kept.count + 1 };
    }
}

/// Called by the pose hook on whatever thread posed this skeleton.
pub fn on_pose(skel: usize) {
    if skel == 0 {
        return;
    }
    let Some(i) = SKELS.iter().position(|s| s.load(Ordering::Acquire) == skel) else { return };
    // A scene writes its own pose after this one: the body goes by that (`on_scene_pose`).
    if in_a_scene(f64::from_bits(SCENE_POSED[i].load(Ordering::Relaxed)), now_s()) {
        return;
    }
    crate::arm_room::on_pose(skel, now_s(), config().arm_room);
    swing_set(i, skel);
}

/// Called by Immersive OStim (`vi_body_after_pose`) once a scene's pose is finished, for everybody in the scene.
pub fn on_scene_pose(skel: usize) {
    if skel == 0 {
        return;
    }
    crate::others::posed(skel, now_s());
    let Some(i) = SKELS.iter().position(|s| s.load(Ordering::Acquire) == skel) else { return };
    SCENE_POSED[i].store(now_s().to_bits(), Ordering::Relaxed);
    swing_set(i, skel);
}

/// Whether a scene posed a skeleton just now: the calls stop when it ends.
fn in_a_scene(last: f64, now: f64) -> bool {
    last > 0.0 && now - last < SCENE_S
}

const SCENE_S: f64 = 0.25;
static SCENE_POSED: [AtomicU64; MAX_SETS] = [const { AtomicU64::new(0) }; MAX_SETS];

fn swing_set(i: usize, skel: usize) {
    let [breasts, butt] = [0, 1].map(|n| f32::from_bits(ROOMS[i][n].load(Ordering::Relaxed)));
    let layered = ROOMS[i][2].load(Ordering::Relaxed) != 0;
    let own = |n: usize| Some(f32::from_bits(ROOMS[i][n].load(Ordering::Relaxed))).filter(|v| v.is_finite());
    let motion = Motion {
        bounce: own(4),
        softness: own(5),
        settling: own(6),
        sag: own(7),
        up: own(8),
        down: own(9),
        forward: own(10),
        back: own(11),
        left_right: own(12),
        weight: own(13),
        cleavage: own(14),
        in_top: own(15),
    };
    let way: [f32; 6] = std::array::from_fn(|n| f32::from_bits(PRESSES[i][n].load(Ordering::Relaxed)));
    let press = Press { way: [[way[0], way[1], way[2]], [way[3], way[4], way[5]]] };
    let room = Room { breasts, butt, layered, support: f32::from_bits(ROOMS[i][3].load(Ordering::Relaxed)), motion, press };
    let mut guard = SETS[i].lock().unwrap_or_else(|e| e.into_inner());
    let Some(set) = guard.as_mut() else { return };
    let _springs = crate::cost::time(crate::cost::Work::PoseSprings);
    if let Some(largest) = unsafe { set.pose(skel, now_s(), &config(), room) } {
        HITS.fetch_add(1, Ordering::Relaxed);
        PEAK.fetch_max((largest * 100_000.0) as u32, Ordering::Relaxed);
    }
    keep_pose(skel);
}

/// Script thread, every scan: the skeletons to put on springs (the played character and her wardrobe stand-in).
pub fn refresh(skels: &[(usize, Room)]) {
    crate::arm_room::refresh(&skels.iter().map(|s| s.0).collect::<Vec<_>>(), bone_index_from_tag);
    refresh_with(skels, bone_index_from_tag);
}

/// Every 2 s in which a hand touched: one line with where, how often and how far, so a touch can be matched to what
/// she was doing at that time.
fn log_touches(now: f64) {
    let mut w = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    let touches = [0, 1].map(|i| TOUCHES[i].load(Ordering::Relaxed));
    let pieces: [u32; ALL] = std::array::from_fn(|i| PIECE_TOUCHES[i].load(Ordering::Relaxed));
    let Some((at, t0, p0)) = *w else {
        *w = Some((now, touches, pieces));
        return;
    };
    if now - at < TOUCH_LOG_S {
        return;
    }
    *w = Some((now, touches, pieces));
    if let Some(line) = breast_meet::line(now - at) {
        tracing::info!("{line}");
    }
    let deepest = WINDOW_DEEPEST.swap(0, Ordering::Relaxed);
    // Counters set back at a new bind: start again from there.
    if touches.iter().zip(&t0).any(|(n, o)| n < o) {
        return;
    }
    let (breast, butt) = (touches[0] - t0[0], touches[1] - t0[1]);
    if breast + butt == 0 {
        return;
    }
    let mut by: Vec<(u32, usize)> =
        (0..ALL).map(|i| (pieces[i].saturating_sub(p0[i]), i)).filter(|c| c.0 > 0).collect();
    by.sort_by(|a, b| b.0.cmp(&a.0));
    let by = by.iter().take(4).map(|&(n, i)| format!("{} {n}", capsule_name(i as u8))).collect::<Vec<_>>().join(", ");
    tracing::info!(
        "vi_body [hand contact]: last {:.0} s: a hand or somebody touched a breast in {breast} poses and the butt in {butt}, farthest push {:.1} mm, by {by}",
        now - at,
        deepest as f32 / 100.0
    );
}

fn refresh_with(skels: &[(usize, Room)], index_of: impl Fn(usize, u32) -> Option<i32>) {
    log_touches(now_s());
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
        let support = ROOMS[i][3].swap(room.support.to_bits(), Ordering::Relaxed) != room.support.to_bits();
        for (at, v) in PRESSES[i].iter().zip(room.press.way.iter().flatten()) {
            at.store(v.to_bits(), Ordering::Relaxed);
        }
        let m = room.motion;
        let all = [m.bounce, m.softness, m.settling, m.sag, m.up, m.down, m.forward, m.back, m.left_right, m.weight, m.cleavage, m.in_top];
        let motion = all.iter().zip(&ROOMS[i][4..]).fold(false, |new, (v, at)| {
            let bits = v.unwrap_or(f32::NAN).to_bits();
            at.swap(bits, Ordering::Relaxed) != bits || new
        });
        if motion && m != Motion::default() {
            tracing::info!("vi_body [skin room]: skel={skel:#x} her top has its own {m:?}");
        }
        if breasts || butt || layered || support {
            let jacket = if room.layered { ", jacket over a top" } else { "" };
            tracing::info!(
                "vi_body [skin room]: skel={skel:#x} under its clothes breasts {:.0}%, butt {:.0}%{jacket}, clothes hold the breasts {:.0}% up",
                room.breasts * 100.0,
                room.butt * 100.0,
                room.support * 100.0
            );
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
                            "vi_body [physics]: {} poses since the bones were found, largest swing {:.1} mm, a hand touched a breast in {} poses and the butt in {}, farthest push {:.1} mm, most by {}; {} hands started deep in the skin and were let through",
                            HITS.load(Ordering::Relaxed),
                            PEAK.load(Ordering::Relaxed) as f32 / 100.0,
                            TOUCHES[0].load(Ordering::Relaxed),
                            TOUCHES[1].load(Ordering::Relaxed),
                            DEEPEST.load(Ordering::Relaxed) as f32 / 100.0,
                            top_pieces(),
                            IGNORES.load(Ordering::Relaxed)
                        );
                    }
                    continue;
                }
            }
        }
        let (springs, followers) = next.found();
        let (skin_bones, hand_bones) = next.touch_found();
        next.bound_s = now;
        *guard = Some(next);
        drop(guard);
        SKELS[i].store(skel, Ordering::Release);
        HITS.store(0, Ordering::Relaxed);
        PEAK.store(0, Ordering::Relaxed);
        for c in TOUCHES.iter().chain(&PIECE_TOUCHES) {
            c.store(0, Ordering::Relaxed);
        }
        DEEPEST.store(0, Ordering::Relaxed);
        IGNORES.store(0, Ordering::Relaxed);
        tracing::info!(
            "vi_body [physics]: skel={skel:#x} {springs}/4 body bones on springs, {followers} clothing bones follow, {skin_bones}/{} skin bones and {hand_bones}/{} hand bones for hand contact, {:?}",
            SKIN_TAGS.len(),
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

    /// The default physics without the hang, for the tests that measure where a bone comes to rest.
    fn still() -> BodyPhysicsConfig {
        BodyPhysicsConfig { sag: 0.0, ..BodyPhysicsConfig::default() }
    }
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

        /// Sets a bone's size as the sliders would, after the game wrote the pose (it writes 1 each pose).
        fn size(&mut self, bone: usize, by: f32) {
            let o = self.slot(bone) * 12 + 8;
            self.buf[o..o + 3].copy_from_slice(&[by; 3]);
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

        fn set_from_hands(&self) -> Set {
            unsafe { Set::resolve_with(self.at(), hindex, soft(), skin_tags()) }.expect("springs")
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
    fn the_cloth_between_the_breasts_swings_with_the_middle_of_both() {
        fn with_middle(tag: u32) -> Option<i32> {
            if tag == joaat32("GM_U01_C_Spine4_CF") { Some(10) } else { index_of(tag) }
        }
        let mut parents = PARENTS.to_vec();
        parents.push(1);
        let mut locals = LOCAL.to_vec();
        locals.push([0.0, 0.15, 0.0]);
        let mut f = Fake::with(&parents, &locals);
        let mut set = unsafe { Set::resolve(f.at(), with_middle) }.expect("springs");
        let cfg = still();
        let (mut t, mut peak, mut apart) = (0.0, 0.0f32, 0.0f32);
        for _ in 0..240 {
            t += DT;
            f.game_pose(bob(t), true);
            // The left breast is bigger, so the two do not swing alike.
            f.size(2, 2.2);
            f.game_pose(0.0, false);
            let rest = [2, 3, 10].map(|b| f.object(b));
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
            let now = [2, 3, 10].map(|b| f.object(b));
            for k in 0..3 {
                let [left, right, middle] = std::array::from_fn(|i| now[i][k] - rest[i][k]);
                assert!((middle - (left + right) / 2.0 * 0.62).abs() < 1e-5, "{left} {right} {middle}");
                peak = peak.max(middle.abs());
                apart = apart.max((left - right).abs());
            }
        }
        assert!(peak > 0.003 && apart > 0.001, "middle {peak} m, breasts {apart} m apart");
    }

    #[test]
    fn body_lags_swings_and_comes_to_rest_exactly_where_the_game_put_it() {
        let mut f = Fake::new();
        let mut set = f.set();
        assert_eq!(set.found(), (4, 1), "the bra hangs from the breast and must not get the swing twice");
        let cfg = still();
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
        let soft = BodyPhysicsConfig { softness: 1.0, settling: 1.0, butt_softness: 1.0, butt_settling: 1.0, ..still() };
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
        let cfg = still();
        unsafe { set.pose(f.at(), 1.0, &cfg, NONE) };
        f.game_pose(0.02, true);
        let rest = f.object(2);
        unsafe { set.pose(f.at(), 1.0 + DT, &cfg, NONE) };
        let now = f.object(2);
        assert!(now[2] < rest[2] - 0.005, "lags below: {rest:?} {now:?}");
        assert!((now[0] - rest[0]).abs() < 1e-5 && (now[1] - rest[1]).abs() < 1e-5);
    }

    #[test]
    fn a_jump_in_size_is_told_once_a_second() {
        let mut w = SizeWatch { said_s: f64::NEG_INFINITY, ..SizeWatch::default() };
        assert_eq!([1.70, 1.71, 1.72].map(|s| w.see(s, 0.0)), [None; 3]);
        assert_eq!(w.see(1.47, 0.03), Some((1.72, 1)));
        assert_eq!((w.see(1.72, 0.06), w.see(1.47, 0.5)), (None, None));
        assert_eq!(w.see(1.72, 1.1), Some((1.47, 3)));
    }

    #[test]
    fn a_pose_the_game_does_not_rewrite_never_drifts() {
        let mut f = Fake::new();
        let mut set = f.set();
        let cfg = BodyPhysicsConfig { butt_height_mm: 10.0, ..still() };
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
        let cfg = still();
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
        let off = BodyPhysicsConfig { breast: 0.0, butt: 0.0, ..still() };
        let wild = BodyPhysicsConfig { breast: 2.0, butt: 2.0, softness: 1.0, settling: 1.0, ..still() };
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
        let cfg = BodyPhysicsConfig { butt_height_mm: 20.0, ..still() };
        unsafe { ((f.at() + 0x1D4) as *mut i32).write(9) };
        assert!(unsafe { set.pose(f.at(), 1.0, &cfg, NONE) }.is_none());
        assert_eq!(f.local(5), LOCAL[5]);
        f.game_pose(0.0, true);
    }

    #[test]
    fn only_bound_skeletons_move_and_unbound_ones_stop() {
        let mut f = Fake::new();
        let mut other = Fake::new();
        set_config(BodyPhysicsConfig { butt_height_mm: 20.0, ..still() });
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
        let cfg = BodyPhysicsConfig { breast: 0.0, butt: 0.0, butt_height_mm: 0.0, ..still() };
        let size = |bone: usize| unsafe {
            let p = Pose::read(f.at()).unwrap();
            let slot = p.slot(bone as i32).unwrap();
            (p.local_s(slot).unwrap(), p.object(slot).unwrap().2)
        };
        let room = Room { breasts: 0.92, butt: 0.90, ..NONE };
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
        let cfg = BodyPhysicsConfig { breast: 2.0, butt: 2.0, softness: 1.0, butt_softness: 1.0, ..still() };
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
        let cfg = BodyPhysicsConfig { breast: 2.0, butt: 2.0, softness: 1.0, butt_softness: 1.0, ..still() };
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
        let under = Room { layered: true, breasts: 0.75, ..NONE };
        assert!(peak(NONE, 2) > MAX_OFF_LAYERED + 0.005 && peak(under, 2) <= MAX_OFF_LAYERED + 1e-5);
        assert_eq!(peak(NONE, 2), peak(Room { layered: true, ..NONE }, 2), "as in any top where both are kept off her");
        assert_eq!(peak(NONE, 5), peak(under, 5), "the butt swings as before");
    }

    // ---- Her hands on her breasts --------------------------------------------------------------------------------

    // root 0, chest 1 (turned a quarter about X: in object space the front is -y and up is +z), breasts 2 3, their
    // middle and lower bones 4 5 (left) 6 7 (right), a bra piece on the chest 8, then the left forearm 9, hand 10 and
    // index finger 11-14, hanging from the root so a test can put them anywhere, and the butt 15 16 (behind is +y).
    const HPARENTS: [i16; 17] = [-1, 0, 1, 1, 2, 2, 3, 3, 1, 0, 0, 0, 0, 0, 0, 0, 0];
    const HLOCAL: [[f32; 3]; 17] = [
        [0.0, 0.0, 1.0], [0.0, 0.0, 0.4], [-0.07, 0.1, 0.0], [0.07, 0.1, 0.0],
        [0.0, 0.0, 0.0741], [0.0, -0.061, 0.044], [0.0, 0.0, 0.0741], [0.0, -0.061, 0.044],
        [-0.1, 0.1, 0.0], [-0.9, -1.0, 0.0], [-0.7, -1.0, 0.0], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3],
        [-0.1, 0.12, -0.1], [0.1, 0.12, -0.1],
    ];
    const FINGER_R: f32 = 0.009; // F12 -> F13, the piece that crosses the breast
    /// The test body's skin: a ball on each breast (as in the game, half held by the middle breast bone) and on each
    /// butt cheek. Centre in the bone's own space and radius.
    const BREAST_MID: [f32; 3] = [0.0, -0.00933, 0.00332];
    const BREAST_R: f32 = 0.0711;
    const BUTT_MID: [f32; 3] = [0.0, 0.03, 0.0];
    const BUTT_R: f32 = 0.07;

    fn skin_tags() -> &'static [u32] {
        Box::leak(Box::new([
            SPRING_TAGS[0], joaat32("SEC_L_Mid_Breast"), SPRING_TAGS[1], joaat32("SEC_R_Mid_Breast"),
            SPRING_TAGS[2], SPRING_TAGS[3],
        ]))
    }

    /// 200 points on a ball, facing out, held by skin bone `a` (and half by `b`, which sits at `b_at` in `a`'s space).
    fn ball_of(n_points: usize, mid: [f32; 3], r: f32, a: u8, b: Option<(u8, [f32; 3])>) -> Soft {
        use crate::soft_points::SkinPoint;
        #[allow(non_snake_case)]
        let N = n_points;
        let mut pts: Vec<SkinPoint> = Vec::new();
        let mut at = Vec::new();
        for i in 0..N {
            let y = 1.0 - 2.0 * (i as f32 + 0.5) / N as f32;
            let ring = (1.0 - y * y).sqrt();
            let phi = i as f32 * 2.399_963;
            let n = [ring * phi.cos(), y, ring * phi.sin()];
            let p = [mid[0] + r * n[0], mid[1] + r * n[1], mid[2] + r * n[2]];
            let mut e = [(0u8, 0.0f32, [0.0f32; 3], [0.0f32; 3]); 8];
            match b {
                Some((b, o)) => {
                    e[0] = (a, 0.5, p, n);
                    e[1] = (b, 0.5, [p[0] - o[0], p[1] - o[1], p[2] - o[2]], n);
                }
                None => e[0] = (a, 1.0, p, n),
            }
            pts.push(e);
            at.push(Vec3::new(p[0], p[1], p[2]));
        }
        // As the game's tables: 0.6 of the farthest of a point's 4 nearest.
        let disk: Vec<f32> = at
            .iter()
            .map(|p| {
                let mut d: Vec<f32> = at.iter().map(|q| q.dist(*p)).collect();
                d.sort_by(f32::total_cmp);
                0.6 * d[4]
            })
            .collect();
        (Box::leak(pts.into_boxed_slice()), Box::leak(disk.into_boxed_slice()))
    }

    fn soft() -> [Soft; 4] {
        soft_of(200)
    }

    /// The game's tables have 65 points a breast and 47 a butt cheek.
    fn soft_of(n: usize) -> [Soft; 4] {
        let mid = Some((1, HLOCAL[4]));
        let mid_r = Some((3, HLOCAL[6]));
        [
            ball_of(n, BREAST_MID, BREAST_R, 0, mid),
            ball_of(n, BREAST_MID, BREAST_R, 2, mid_r),
            ball_of(n * 47 / 65, BUTT_MID, BUTT_R, 4, None),
            ball_of(n * 47 / 65, BUTT_MID, BUTT_R, 5, None),
        ]
    }

    fn hindex(tag: u32) -> Option<i32> {
        let l = HAND_TAGS[0];
        let pairs = [
            (SPRING_TAGS[0], 2), (SPRING_TAGS[1], 3), (joaat32("SEC_L_Mid_Breast"), 4), (joaat32("SEC_R_Mid_Breast"), 6),
            (SPRING_TAGS[2], 15), (SPRING_TAGS[3], 16), (joaat32("GM_BRA_L_Breast01_C"), 8),
            (l[0], 9), (l[1], 10), (l[5], 11), (l[6], 12), (l[7], 13), (l[8], 14),
        ];
        pairs.iter().find(|p| p.0 == tag).map(|p| p.1)
    }

    fn hfake() -> (Fake, Set) {
        let f = Fake::with(&HPARENTS, &HLOCAL);
        let set = unsafe { Set::resolve_with(f.at(), hindex, soft(), skin_tags()) }.expect("springs");
        assert_eq!(set.touch_found(), (6, 6));
        assert_eq!(set.under[1].as_ref().map(|u| (u.0, u.1.clone())), Some((0, vec![4])), "mid breast bone swings with it");
        (f, set)
    }

    fn add(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
        [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
    }

    fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    /// The left breast's ball as shown: centre and radius, from the posed breast bone (turned with the chest).
    fn sphere(f: &Fake) -> ([f32; 3], f32) {
        let m = BREAST_MID;
        (add(f.object(2), [m[0], -m[2], m[1]], 1.0), BREAST_R)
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
    fn the_test_ball_sits_on_the_breast_bones() {
        let (f, _) = hfake();
        let (c, r) = sphere(&f);
        assert!((r - 0.0711).abs() < 1e-3, "{r}");
        assert!((c[1] - -0.00332).abs() < 1e-4 && (c[2] - 1.49067).abs() < 1e-4, "{c:?}");
    }

    #[test]
    fn a_hand_pushes_the_breast_in_and_it_swings_back_when_it_lets_go() {
        let (mut f, mut set) = hfake();
        let cfg = still();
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
            assert!(gap(&f) > -0.0025, "frame {n}: the finger is {} mm inside", -gap(&f) * 1000.0);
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
            let cfg = BodyPhysicsConfig { breast: amount, ..still() };
            press(&mut f, &mut set, &cfg, NONE, 0.025, 30, 1.0);
            let g = gap(&f);
            assert!(g.abs() < 0.0025, "bounce {amount}: gap {} mm", g * 1000.0);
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
                finger(&mut f, front() - FINGER_R - 0.005 + deep * (n as f32 / 30.0).min(1.0), 0.0);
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
        let off = BodyPhysicsConfig { hand_contact: false, ..still() };
        let far = run(still(), -0.3, false);
        assert_eq!(run(off, 0.03, false), far, "hand contact off: the finger passes through");
        let no_forearm = BodyPhysicsConfig { forearm_contact: false, ..still() };
        assert_eq!(run(no_forearm, -0.3, true), far, "forearm off: crossed arms pass through");
        assert_ne!(run(still(), -0.3, true), far, "crossed arms push");
    }

    #[test]
    fn a_second_pass_in_a_frame_does_not_push_again() {
        let (mut f, mut set) = hfake();
        let cfg = still();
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
            // Pressed in over 2/3 s and held as long (a push grows at `PUSH_SPEED`).
            let t = press(&mut f, &mut set, &cfg, room, 0.08, 40, 1.0);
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
        let (held, peak) = deepest(still(), NONE);
        assert!((held - 0.045).abs() < 1e-4 && peak <= MAX_OFF + 1e-5, "{held} {peak}");
        let (held, _) = deepest(BodyPhysicsConfig { hand_push_mm: 10.0, ..still() }, NONE);
        assert!((held - 0.010).abs() < 1e-4, "{held}");
        let (held, peak) = deepest(still(), Room { layered: true, breasts: 0.75, ..NONE });
        assert!(held <= MAX_OFF_LAYERED + 1e-5 && peak <= MAX_OFF_LAYERED + 1e-5, "{held} {peak}");
    }

    #[test]
    fn a_hand_that_jumps_into_the_breast_does_not_fling_it() {
        let (mut f, mut set) = hfake();
        let cfg = BodyPhysicsConfig { breast: 2.0, softness: 1.0, settling: 1.0, ..still() };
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
            let cfg = still();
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
            let cfg = BodyPhysicsConfig { hand_grip: grip, ..still() };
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

    #[test]
    fn a_hand_that_appears_deep_inside_is_let_through_until_it_is_out() {
        let (mut f, mut set) = hfake();
        let cfg = still();
        let rest = f.object(2);
        let mut t = 1.0;
        for _ in 0..10 {
            t += DT;
            finger(&mut f, -1.5, 0.0);
            f.game_pose(0.0, true);
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
        }
        // From far away to 4 cm in at once (an animation that snaps her hand through her): not pushed.
        for _ in 0..30 {
            t += DT;
            finger(&mut f, front() - FINGER_R + 0.04, 0.0);
            f.game_pose(0.0, true);
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
            assert!(dist(f.object(2), rest) < 1e-6, "pushed {}", dist(f.object(2), rest));
        }
        // Out, then pressed in slowly: now it pushes.
        finger(&mut f, -1.5, 0.0);
        t += DT;
        f.game_pose(0.0, true);
        unsafe { set.pose(f.at(), t, &cfg, NONE) };
        press(&mut f, &mut set, &cfg, NONE, 0.02, 20, t);
        assert!(dist(f.object(2), rest) > 0.01, "{}", dist(f.object(2), rest));
        assert!(gap(&f) > -0.0025);
    }

    /// Puts the index finger level across the back of the left butt cheek, `y` behind it (behind is +y).
    fn finger_behind(f: &mut Fake, y: f32) {
        for (b, x) in [(11, -0.22), (12, -0.16), (13, -0.11), (14, -0.08)] {
            f.locals[b] = [x, y, -0.1];
        }
    }

    #[test]
    fn a_hand_pushes_the_butt_and_less_far_under_a_skirt() {
        let pushed = |room: Room| {
            let (mut f, mut set) = hfake();
            let cfg = still();
            let rest = f.object(15);
            let other = f.object(16);
            let back = rest[1] + BUTT_MID[1] + BUTT_R + FINGER_R;
            let mut t = 1.0;
            for n in 0..60 {
                t += DT;
                let u = (n as f32 / 30.0).min(1.0);
                finger_behind(&mut f, back + 0.05 - 0.07 * u);
                f.game_pose(0.0, true);
                unsafe { set.pose(f.at(), t, &cfg, room) };
                assert!(dist(f.object(16), other) < 1e-6, "the other cheek is left alone");
            }
            let d = sub(f.object(15), rest);
            assert!(d[1] < 0.0 && d[0].abs() < 0.004, "{d:?}");
            dist(d, [0.0; 3])
        };
        let bare = pushed(NONE);
        assert!(bare > 0.015 && bare < 0.0225, "{bare}");
        let covered = pushed(Room { butt: 0.9, ..NONE });
        assert!(covered <= MAX_OFF_COVERED + 1e-5 && covered > 0.005, "{covered}");
    }

    /// Cost of a pose with a finger pressing a breast and the rest of the hand near (--ignored; timing, not a check).
    #[test]
    #[ignore]
    fn timing_of_poses_with_a_hand_on_the_breast() {
        let (mut f, _) = hfake();
        let mut set = unsafe { Set::resolve_with(f.at(), hindex, soft_of(65), skin_tags()) }.unwrap();
        let cfg = still();
        let mut t = press(&mut f, &mut set, &cfg, NONE, 0.01, 10, 1.0);
        let (mut spent, n) = (0.0, 2000);
        for i in 0..n {
            t += DT;
            finger(&mut f, front() - FINGER_R + 0.01 + 0.005 * ((i as f32) * 0.2).sin(), 0.0);
            f.game_pose(0.0, true);
            let start = std::time::Instant::now();
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
            spent += start.elapsed().as_secs_f64();
        }
        let (mut idle, _) = hfake();
        finger(&mut idle, -1.5, 0.0);
        let mut set2 = idle.set_from_hands();
        let start = std::time::Instant::now();
        for i in 0..n {
            idle.game_pose(0.0, true);
            unsafe { set2.pose(idle.at(), 1.0 + i as f64 * DT, &cfg, NONE) };
        }
        let far = start.elapsed().as_secs_f64() * 1e6 / n as f64;
        let off = BodyPhysicsConfig { hand_contact: false, ..still() };
        let start = std::time::Instant::now();
        for i in 0..n {
            idle.game_pose(0.0, true);
            unsafe { set2.pose(idle.at(), 100.0 + i as f64 * DT, &off, NONE) };
        }
        let none = start.elapsed().as_secs_f64() * 1e6 / n as f64;
        println!(
            "TIMING pose with a hand on the breast: {:.2} us, hands far away: {far:.2} us, hand contact off: {none:.2} us",
            spent * 1e6 / n as f64,
        );
    }

    // ---- The hang ------------------------------------------------------------------------------------------------

    fn hang_run(f: &mut Fake, set: &mut Set, cfg: &BodyPhysicsConfig, room: Room, frames: u32, write: bool, t: &mut f64) {
        for _ in 0..frames {
            *t += DT;
            finger(f, -1.5, 0.0);
            f.game_pose(0.0, write);
            unsafe { set.pose(f.at(), *t, cfg, room) };
        }
    }

    #[test]
    fn breasts_hang_with_gravity_as_far_as_the_clothes_let_them() {
        let full = BodyPhysicsConfig { sag: 1.0, ..still() };
        let (mut f, mut set) = hfake();
        let (mid_rest, bone_rest, bra_rest) = (f.object(4), f.object(2), f.object(8));
        let mut t = 1.0;
        hang_run(&mut f, &mut set, &full, NONE, 120, true, &mut t);
        // 15 degrees down about the breast bone: its middle (7.41 cm out) goes 19.2 mm down and stays as far forward.
        let d = sub(f.object(4), mid_rest);
        let down = 0.0741 * MAX_SAG_RAD.sin();
        assert!(d[0].abs() < 1e-5 && d[1].abs() < 1e-4 && (d[2] + down).abs() < 1e-4, "{d:?}");
        let back = 0.0741 * (1.0 - MAX_SAG_RAD.cos());
        let b = sub(f.object(2), bone_rest);
        assert!((b[1] + back).abs() < 1e-4 && b[2].abs() < 1e-5, "the bone moves forward by what the turn takes back: {b:?}");
        // The bra on the chest takes its share of how the breast's middle moved.
        let bra = sub(f.object(8), bra_rest);
        assert!((bra[2] + 0.61 * down).abs() < 1e-4 && bra[1].abs() < 1e-4, "{bra:?}");
        // No drift while the game does not write the pose again.
        let held = f.object(4);
        hang_run(&mut f, &mut set, &full, NONE, 60, false, &mut t);
        assert!(dist(f.object(4), held) < 1e-5);
        // Half held up: about half as far. Fully held: the game's own shape.
        hang_run(&mut f, &mut set, &full, Room { support: 0.5, ..NONE }, 120, true, &mut t);
        let half = mid_rest[2] - f.object(4)[2];
        assert!((half - 0.0741 * (MAX_SAG_RAD * 0.5).sin()).abs() < 2e-4, "{half}");
        hang_run(&mut f, &mut set, &full, Room { support: 1.0, ..NONE }, 300, true, &mut t);
        let (m, b) = (dist(f.object(4), mid_rest), dist(f.object(2), bone_rest));
        assert!(m < 1e-5 && b < 1e-5, "held up: {m} {b}");
        // Back to no hang: exactly where the game puts it, also when the game had stopped writing the pose.
        hang_run(&mut f, &mut set, &full, NONE, 120, true, &mut t);
        hang_run(&mut f, &mut set, &still(), NONE, 30, false, &mut t);
        hang_run(&mut f, &mut set, &still(), NONE, 300, true, &mut t);
        let (m, b) = (dist(f.object(4), mid_rest), dist(f.object(2), bone_rest));
        assert!(m < 1e-5 && b < 1e-5, "after: {m} {b}");
    }

    #[test]
    fn a_top_shifts_the_breast_in_its_clothes_and_lets_go_again() {
        let (mut f, mut set) = hfake();
        let (mid, bone, bra) = (f.object(4), f.object(2), f.object(8));
        let mut t = 1.0;
        let worn = Room { press: Press { way: [[0.003, 0.0, -0.004], [0.0; 3]] }, ..NONE };
        hang_run(&mut f, &mut set, &still(), NONE, 30, true, &mut t);
        let mut last = f.object(2);
        for n in 0..300 {
            hang_run(&mut f, &mut set, &still(), worn, 1, true, &mut t);
            assert!(dist(f.object(2), last) < 0.001, "frame {n} snaps");
            last = f.object(2);
        }
        assert!((dist(last, bone) - 0.005).abs() < 1e-4 && (dist(f.object(4), mid) - 0.005).abs() < 1e-4);
        assert!(dist(f.object(8), bra) < 1e-5, "the clothes stay where they are");
        // No drift while the game does not write the pose again.
        hang_run(&mut f, &mut set, &still(), worn, 60, false, &mut t);
        assert!(dist(f.object(2), last) < 1e-5);
        // Nonsense counts as nothing.
        let broken = Room { press: Press { way: [[f32::NAN; 3]; 2] }, ..NONE };
        hang_run(&mut f, &mut set, &still(), broken, 300, true, &mut t);
        assert!(dist(f.object(2), bone) < 1e-5 && dist(f.object(4), mid) < 1e-5);
    }

    #[test]
    fn the_hang_comes_on_gently_and_a_hand_still_pushes_the_breast() {
        let full = BodyPhysicsConfig { sag: 1.0, ..still() };
        let (mut f, mut set) = hfake();
        let mid_rest = f.object(4);
        let mut t = 1.0;
        hang_run(&mut f, &mut set, &still(), NONE, 30, true, &mut t);
        // A change eases in over a few tenths of a second, it does not snap.
        let mut last = mid_rest[2];
        for n in 0..40 {
            hang_run(&mut f, &mut set, &full, NONE, 1, true, &mut t);
            let z = f.object(4)[2];
            assert!(last - z < 0.004 && z <= last + 1e-6, "frame {n}: {last} -> {z}");
            last = z;
        }
        assert!(mid_rest[2] - last > 0.015);
        hang_run(&mut f, &mut set, &full, NONE, 120, true, &mut t);
        // A finger pressing in moves the hanging breast back, and lets go again.
        let rest = f.object(2);
        let t2 = press(&mut f, &mut set, &full, NONE, 0.015, 20, t);
        assert!(f.object(2)[1] - rest[1] > 0.01, "{:?}", sub(f.object(2), rest));
        t = t2;
        hang_run(&mut f, &mut set, &full, NONE, 240, true, &mut t);
        assert!(dist(f.object(2), rest) < 1e-4);
    }

    // ---- Big breasts -----------------------------------------------------------------------------------------------

    /// Left breast's sideways offset (object x) after a sideways step of the chest, for a breast `size` times as big.
    fn side_swing(size: f32) -> (Vec<f32>, Vec<f32>) {
        side_swing_with(size, &still(), NONE)
    }

    fn side_swing_with(size: f32, cfg: &BodyPhysicsConfig, room: Room) -> (Vec<f32>, Vec<f32>) {
        let (mut f, mut set) = hfake();
        let mut t = 1.0;
        let (mut bone, mut tip) = (Vec::new(), Vec::new());
        for n in 0..120 {
            t += DT;
            finger(&mut f, -1.5, 0.0);
            // The whole body moves 4 cm to the side at frame 10.
            f.locals[0][0] = if n >= 10 { 0.04 } else { 0.0 };
            f.game_pose(0.0, true);
            f.size(2, size);
            let (rest, rest_tip) = (f.object(2), f.object(4));
            unsafe { set.pose(f.at(), t, cfg, room) };
            bone.push(f.object(2)[0] - rest[0]);
            tip.push(f.object(4)[0] - rest_tip[0]);
        }
        (bone, tip)
    }

    #[test]
    fn big_breasts_swing_slower_and_further_and_the_tip_lags_more() {
        let (normal, normal_tip) = side_swing(1.0);
        let (big, big_tip) = side_swing(2.5);
        let peak = |v: &[f32]| v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        // First time it swings back through its place after the step.
        let back = |v: &[f32]| v.iter().skip(11).position(|x| *x > 0.0).unwrap_or(999);
        assert!(peak(&big) > peak(&normal) * 1.05, "big {} normal {}", peak(&big), peak(&normal));
        assert!(back(&big) > back(&normal), "big swings back at frame {} normal at {}", back(&big), back(&normal));
        // The middle of the breast goes further across than its bone: it tilts, more when big.
        assert!(peak(&normal_tip) > peak(&normal) * 1.1, "{} {}", peak(&normal_tip), peak(&normal));
        assert!(peak(&big_tip) / peak(&big) > peak(&normal_tip) / peak(&normal));
        // And it comes to rest where the game put it.
        assert!(big[119].abs() < 1e-3 && big_tip[119].abs() < 1e-3, "{} {}", big[119], big_tip[119]);
    }

    #[test]
    fn firm_breasts_and_push_up_tops_hold_the_bounce_still() {
        let peak = |v: &[f32]| v.iter().skip(10).fold(0.0f32, |m, x| m.max(x.abs()));
        // The breast's swing after the step, measured from where it rests at the end.
        let swing = |cfg: &BodyPhysicsConfig, room: Room| {
            let (bone, _) = side_swing_with(1.0, cfg, room);
            let end = bone[119];
            peak(&bone.iter().map(|x| x - end).collect::<Vec<_>>())
        };
        let normal = swing(&still(), NONE);
        let firm = swing(&BodyPhysicsConfig { sag: -1.0, ..still() }, NONE);
        let push_up = swing(&still(), Room { support: 2.0, ..NONE });
        let held = swing(&still(), Room { support: 1.0, ..NONE });
        // A top's own values take the place of the body's, and its sag is not held up.
        let own = |motion| swing(&BodyPhysicsConfig { sag: 1.0, ..still() }, Room { support: 1.0, motion, ..NONE });
        let top = own(Motion { sag: Some(-1.0), ..Default::default() });
        assert!((top - firm).abs() < normal * 0.02, "a firm top {top}, a firm body {firm}");
        let quiet = own(Motion { sag: Some(0.0), bounce: Some(0.1), ..Default::default() });
        assert!(quiet < normal * 0.2, "{quiet}");
        assert!(normal > 0.004, "{normal}");
        assert!(firm < normal * 0.5, "firm {firm} normal {normal}");
        assert!(push_up < normal * 0.4, "push-up {push_up} normal {normal}");
        assert!((held - normal).abs() < normal * 0.02, "full support alone does not change the bounce: {held} {normal}");
    }

    #[test]
    fn extreme_sag_turns_further_and_a_push_up_top_turns_the_breasts_up() {
        let (mut f, mut set) = hfake();
        let mid_rest = f.object(4);
        let mut t = 1.0;
        let drop = |f: &Fake| mid_rest[2] - f.object(4)[2];
        hang_run(&mut f, &mut set, &BodyPhysicsConfig { sag: 2.0, ..still() }, NONE, 300, true, &mut t);
        let extreme = drop(&f);
        assert!((extreme - 0.0741 * 25f32.to_radians().sin()).abs() < 3e-4, "{extreme}");
        hang_run(&mut f, &mut set, &BodyPhysicsConfig { sag: 1.0, ..still() }, Room { support: 2.0, ..NONE }, 300, true, &mut t);
        let up = drop(&f);
        assert!((up + 0.0741 * 5f32.to_radians().sin()).abs() < 3e-4, "{up}");
        hang_run(&mut f, &mut set, &still(), NONE, 300, true, &mut t);
        assert!(dist(f.object(4), mid_rest) < 1e-5);
    }

    /// What she does all day, on big breasts with the user's sliders (12-28): how far they go from their place, how far past
    /// it and how long after she stops, and how unevenly from frame to frame, at 30 frames a second, with uneven ones and
    /// with a stop of the whole game. ORDINARY: a folder to write every frame to, for the skin.
    fn day(name: &str, s: f32) -> [f32; 3] {
        let turn = |hz: f32| std::f32::consts::TAU * hz * s;
        let ease = |x: f32| { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
        let go = |hz: f32, by: [f32; 3], on: f32| [by[0] * turn(hz).sin() * on, by[1] * turn(2.0 * hz).cos() * on, by[2] * turn(2.0 * hz).sin() * on];
        match name {
            "standing" => [0.006 * turn(0.2).sin(), 0.002 * turn(0.27).sin(), 0.003 * turn(0.25).sin()],
            "walking" => go(0.9, [0.03, 0.02, 0.025], 1.0),
            "running" => go(1.4, [0.035, 0.025, 0.040], 1.0),
            "turning" => [0.10 * ease((s - 3.0) / 0.35), 0.02 * ease((s - 3.0) / 0.35), 0.0],
            "walk-stop" => go(0.9, [0.03, 0.02, 0.025], 1.0 - ease((s - 3.0) / 0.25)),
            _ => { let on = 1.0 - ease((s - 3.0) / 0.25); let mut v = go(1.4, [0.035, 0.025, 0.040], on); v[1] += 0.06 * (1.0 - on); v }
        }
    }

    #[test]
    fn ordinary_motion_is_calm() {
        crate::top_press::skin::soft::set_gives(1.0);
        for name in ["standing", "walking", "running", "turning", "walk-stop", "run-stop"] {
            for time in ["even", "clock", "uneven", "freeze240", "freeze300"] {
                let (mut f, mut set) = hfake();
                let cfg = hers_now();
                let (mut s, mut rows, mut seed) = (0.0f32, Vec::<[f32; 7]>::new(), 7u32);
                while s < 6.0 {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let dt = match time {
                        "uneven" => 0.022 + 0.025 * (seed >> 16) as f32 / 65536.0,
                        "freeze240" | "freeze300" if s < 2.6 && s + 1.0 / 30.0 >= 2.6 => if time == "freeze240" { 0.24 } else { 0.30 },
                        _ => 1.0 / 30.0,
                    };
                    s += dt;
                    finger(&mut f, -1.5, 0.0);
                    let body = day(name, s);
                    f.locals[0] = body;
                    f.game_pose(0.0, true);
                    f.size(2, 2.5);
                    f.size(3, 2.5);
                    let rest = f.object(2);
                    let late = if time == "clock" { 0.006 * ((seed >> 16) as f64 / 65536.0 - 0.5) * 2.0 } else { 0.0 };
                    unsafe { set.pose(f.at(), 1.0 + s as f64 + late, &cfg, NONE) };
                    let off = sub(f.object(2), rest);
                    rows.push([s, body[0], body[1], body[2], off[0], off[1], off[2]]);
                }
                if let Ok(dir) = std::env::var("ORDINARY") {
                    let text: String = rows.iter().map(|r| r.map(|v| v.to_string()).join(" ") + "\n").collect();
                    std::fs::write(format!("{dir}/{name}.{time}.txt"), text).unwrap();
                }
                let line = |c: usize| -> Vec<(f32, f32)> { let hung = if c == 4 { 0.0 } else { rows[..].iter().map(|r| r[c]).sum::<f32>() / rows.len() as f32 }; let hung = if name.contains("stop") || name == "turning" { rows.last().unwrap()[c] } else { hung }; rows.iter().map(|r| (r[0], (r[c] - hung) * 1e3)).collect() };
                println!("ORDINARY {name:9} {time:9} side {}  up {}", calm(&line(4), name), calm(&line(6), name));
            }
        }
        crate::top_press::skin::soft::set_gives(0.0);
    }

    #[test]
    fn a_big_soft_swing_stays_smooth_while_she_walks() {
        // The user's settings at 22:20 UTC (bounce 2, softness 1, sag 1) on big breasts: the breast's path stays within
        // 1 mm of a smooth curve through the poses around it (it was 4.7 mm before the soft wall).
        let user = BodyPhysicsConfig { breast: 2.0, softness: 1.0, settling: 0.4158, sag: 1.0, ..still() };
        let (bone, middle, follower, game) = walk_roughness(&user, 2.5);
        assert!(bone.1 < 1.0 && middle.1 < 1.0 && follower.1 < 1.0, "{bone:?} {middle:?} {follower:?} (game {game:?})");
        let (bone, ..) = walk_roughness(&still(), 1.0);
        assert!(bone.1 < 0.3, "{bone:?}");
    }

    /// Worst and mean distance (mm) of the breast bone, its middle, a follower and the game's own breast from a
    /// smooth path (the cubic through the two poses before and the two after, what the cloth thread measures), while
    /// she walks at the game's 30 poses a second.
    fn walk_roughness(cfg: &BodyPhysicsConfig, size: f32) -> ((f32, f32), (f32, f32), (f32, f32), (f32, f32)) {
        walk_roughness_at(cfg, size, 1.0)
    }

    /// The same at `pace` times the walk's pace.
    fn walk_roughness_at(cfg: &BodyPhysicsConfig, size: f32, pace: f32) -> ((f32, f32), (f32, f32), (f32, f32), (f32, f32)) {
        let (mut f, mut set) = hfake();
        let mut t = 1.0;
        let mut paths: [Vec<[f32; 3]>; 4] = Default::default();
        for n in 0..300 {
            t += 1.0 / 30.0;
            finger(&mut f, -1.5, 0.0);
            let w = std::f32::consts::TAU * pace * (n as f32 / 30.0);
            f.locals[0] = [0.03 * (w * 0.9).sin(), 0.02 * (w * 1.8).cos(), 0.025 * (w * 1.8).sin()];
            f.game_pose(0.0, true);
            f.size(2, size);
            f.size(3, size);
            let rest = f.object(4);
            unsafe { set.pose(f.at(), t, cfg, NONE) };
            paths[0].push(f.object(2));
            paths[1].push(f.object(4));
            paths[2].push(f.object(8));
            paths[3].push(rest);
        }
        let rough = |v: &[[f32; 3]]| {
            let d: Vec<f32> = (32..v.len() - 2)
                .map(|i| {
                    let c = [0, 1, 2].map(|k| (-v[i - 2][k] + 4.0 * v[i - 1][k] + 4.0 * v[i + 1][k] - v[i + 2][k]) / 6.0);
                    dist(v[i], c) * 1000.0
                })
                .collect();
            (d.iter().sum::<f32>() / d.len() as f32, d.iter().fold(0.0f32, |m, x| m.max(*x)))
        };
        let [b, m, w, r] = [&paths[0], &paths[1], &paths[2], &paths[3]].map(|p| rough(p));
        (b, m, w, r)
    }

    /// Floating: in a walk (60 poses a second, big breasts), for each highest point above rest the time back down to rest
    /// over free fall's time for that height; the share of time spent above rest; travel up and down from rest (mm).
    fn floating(cfg: &BodyPhysicsConfig) -> (f32, f32, f32, f32) {
        let (mut f, mut set) = hfake();
        let mut t = 1.0;
        let mut z = Vec::new();
        for n in 0..600 {
            t += 1.0 / 60.0;
            finger(&mut f, -1.5, 0.0);
            let w = std::f32::consts::TAU * 1.8 * (n as f32 / 60.0);
            f.locals[0] = [0.02 * (w * 0.5).sin(), 0.01 * w.cos(), 0.022 * w.sin()];
            f.game_pose(0.0, true);
            f.size(2, 2.5);
            f.size(3, 2.5);
            let rest = f.object(2);
            unsafe { set.pose(f.at(), t, cfg, NONE) };
            if n >= 120 {
                z.push(f.object(2)[2] - rest[2]);
            }
        }
        let mut ratios = Vec::new();
        for n in 1..z.len() - 1 {
            if z[n] > 0.002 && z[n] >= z[n - 1] && z[n] > z[n + 1] {
                if let Some(m) = (n..z.len()).find(|&m| z[m] <= 0.0) {
                    let down = (m - n) as f32 / 60.0;
                    ratios.push(down / (2.0 * z[n] / 9.81).sqrt());
                }
            }
        }
        let ratio = if ratios.is_empty() { f32::NAN } else { ratios.iter().sum::<f32>() / ratios.len() as f32 };
        let above = z.iter().filter(|d| **d > 0.0).count() as f32 / z.len() as f32;
        let up = z.iter().fold(0.0f32, |m, d| m.max(*d));
        let down = z.iter().fold(0.0f32, |m, d| m.max(-*d));
        (ratio, above, up * 1000.0, down * 1000.0)
    }

    /// Prints the same for several settings.
    #[test]
    #[ignore]
    fn jitter_of_a_walk() {
        let user = BodyPhysicsConfig { breast: 2.0, softness: 1.0, settling: 0.4158, sag: 1.0, ..still() };
        let cases: [(&str, BodyPhysicsConfig, f32); 5] = [
            ("default, normal size", still(), 1.0),
            ("user, normal size, no sag", BodyPhysicsConfig { sag: 0.0, ..user }, 1.0),
            ("user, big, no sag", BodyPhysicsConfig { sag: 0.0, ..user }, 2.5),
            ("user, big, sag 1", user, 2.5),
            ("user, big, sag 2", BodyPhysicsConfig { sag: 2.0, ..user }, 2.5),
        ];
        for (name, cfg, size) in cases {
            let (b, m, w, r) = walk_roughness(&cfg, size);
            println!(
                "JITTER {name:28} bone {:.2}/{:.2} mm  middle {:.2}/{:.2}  follower {:.2}/{:.2}  game's own {:.2}/{:.2}",
                b.0, b.1, m.0, m.1, w.0, w.1, r.0, r.1
            );
        }
    }

    #[test]
    fn a_hand_that_flicks_through_in_a_pose_or_two_hardly_moves_the_breast() {
        // At the game's 30 poses a second: out, 4 cm into the breast for `poses`, out again.
        let flick = |poses: u32| {
            let (mut f, mut set) = hfake();
            let cfg = still();
            let rest = f.object(2);
            let mut t = 1.0;
            let mut peak = 0.0f32;
            for n in 0..40 {
                t += 1.0 / 30.0;
                let inside = (10..10 + poses).contains(&n);
                finger(&mut f, front() - FINGER_R + if inside { 0.04 } else { -0.03 }, 0.0);
                f.game_pose(0.0, true);
                unsafe { set.pose(f.at(), t, &cfg, NONE) };
                peak = peak.max(dist(f.object(2), rest));
            }
            peak
        };
        let (one, two) = (flick(1), flick(2));
        // It was 41 mm for both before pushes grew at `PUSH_SPEED`.
        assert!(one < 0.011 && two < 0.014, "one pose {one}, two poses {two}");
        // Held there, it is pushed out of the hand within two thirds of a second.
        let held = flick(20);
        assert!(held > 0.03, "{held}");
    }

    #[test]
    fn a_forearm_brushes_the_breast_but_does_not_shove_it() {
        let (mut f, mut set) = hfake();
        let cfg = still();
        let rest = f.object(2);
        let mut t = 1.0;
        for n in 0..90 {
            t += DT;
            finger(&mut f, -1.5, 0.0);
            // The forearm across her chest, 4 cm into the breasts after half a second.
            f.locals[9] = [-0.3, front() - 0.03 + 0.04 * (n as f32 / 30.0).min(1.0), 0.49];
            f.locals[10] = [0.3, f.locals[9][1], 0.49];
            f.game_pose(0.0, true);
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
        }
        let moved = dist(f.object(2), rest);
        assert!(moved > 0.005 && moved <= FOREARM_MOST + 1e-4, "{moved}");
    }

    /// Her body drops 2 cm at once and stays there: the breast's way up and down over 3 s after it (one per pose).
    fn after_a_drop(cfg: &BodyPhysicsConfig, room: Room) -> Vec<f32> {
        let (mut f, mut set) = hfake();
        let mut t = 1.0;
        let mut out = Vec::new();
        for n in 0..120 {
            t += 1.0 / 30.0;
            finger(&mut f, -1.5, 0.0);
            f.locals[0] = [0.0, 0.0, if n < 30 { 0.0 } else { -0.02 }];
            f.game_pose(0.0, true);
            let rest = f.object(2);
            unsafe { set.pose(f.at(), t, cfg, room) };
            if n >= 30 {
                out.push(f.object(2)[2] - rest[2]);
            }
        }
        out
    }

    /// Farthest it went, the pose it first swung past its place (the slower, the later), and the last pose it was still over a tenth of a mm out.
    fn drop_motion(way: &[f32]) -> (f32, usize, usize) {
        let peak = way.iter().fold(0.0f32, |m, d| m.max(d.abs()));
        let turn = (1..way.len()).find(|&n| way[n].signum() != way[0].signum()).unwrap_or(way.len());
        let calm = way.iter().rposition(|d| d.abs() > 1e-4).unwrap_or(0);
        (peak, turn, calm)
    }

    #[test]
    fn heavy_breasts_drop_hard_and_rise_less_without_floating() {
        let base = after_a_drop(&still(), NONE);
        assert_eq!(base, after_a_drop(&BodyPhysicsConfig { breast_weight: 1.0, ..still() }, NONE));
        let at = |w: f32| drop_motion(&after_a_drop(&BodyPhysicsConfig { breast_weight: w, ..still() }, NONE));
        let (b, heavy, light) = (drop_motion(&base), at(4.0), at(0.25));
        // Never slower than at 100%: back past its place as soon, and still as soon.
        assert!(heavy.1 <= b.1 && heavy.2 <= b.2, "heavy {heavy:?} against {b:?}");
        assert!(light.0 < b.0 * 0.8 && light.1 <= b.1 && light.2 < b.2, "light {light:?} against {b:?}");
        // In a walk a heavy breast spends less time above its place and goes up less far than down.
        let user = BodyPhysicsConfig { breast: 1.0, softness: 0.91, settling: 0.10, sag: 0.4, ..BodyPhysicsConfig::default() };
        let (_, above_1, up_1, down_1) = floating(&user);
        let (_, above_4, up_4, down_4) = floating(&BodyPhysicsConfig { breast_weight: 4.0, ..user });
        assert!((up_1 - down_1).abs() < 2.0 && above_1 > 0.47, "100%: {above_1} {up_1} {down_1}");
        assert!(above_4 < 0.45 && up_4 < down_4 * 0.9 && up_4 < up_1 * 0.75, "400%: {above_4} {up_4} {down_4}");
        // The lightest on the firmest hold (the quickest spring there is) stays calm, the heaviest inside its limit.
        let quick = after_a_drop(&BodyPhysicsConfig { breast_weight: WEIGHT_RANGE.0, sag: -1.0, ..still() }, Room { support: 2.0, ..NONE });
        assert!(quick.iter().all(|d| d.is_finite() && d.abs() < 0.02), "{quick:?}");
        let most = (MAX_OFF * (1.0 + BIG_FURTHER)) * 2.0;
        let heaviest = drop_motion(&after_a_drop(&BodyPhysicsConfig { breast_weight: WEIGHT_RANGE.1, breast: 2.0, ..still() }, NONE));
        assert!(heaviest.0 <= most + 1e-4, "{heaviest:?} {most}");
        // A top's own weight wins over hers.
        let top = after_a_drop(&BodyPhysicsConfig { breast_weight: 4.0, ..still() }, Room { motion: Motion { weight: Some(1.0), ..Default::default() }, ..NONE });
        assert_eq!(top, base);
    }

    #[test]
    fn heavy_breasts_on_wide_ranges_stay_smooth_while_she_walks() {
        for w in [WEIGHT_RANGE.0, WEIGHT_RANGE.1] {
            let user = BodyPhysicsConfig {
                breast: 2.0,
                softness: 1.0,
                settling: 0.4158,
                sag: 1.0,
                swing_up: 3.0, swing_down: 3.0,
                swing_forward: 3.0, swing_back: 3.0,
                swing_left_right: 3.0,
                breast_weight: w,
                ..still()
            };
            let (bone, middle, follower, game) = walk_roughness(&user, 2.5);
            assert!(bone.1 < 1.0 && middle.1 < 1.0 && follower.1 < 1.0, "weight {w}: {bone:?} {middle:?} {follower:?} (game {game:?})");
            let (bone, middle, follower, _) = walk_roughness(&BodyPhysicsConfig { swing_up: 1.0, swing_down: 1.0, swing_forward: 1.0, swing_back: 1.0, swing_left_right: 1.0, ..user }, 2.5);
            // A heavy breast's hard stop at Bounce 200 and Softness 100 shows up to 1.2 mm here (0.75 at 100%).
            assert!(bone.1 < 1.2 && middle.1 < 1.2 && follower.1 < 1.2, "weight {w}, ranges 1: {bone:?} {middle:?} {follower:?}");
        }
    }

    #[test]
    fn each_way_of_swinging_has_its_own_range() {
        // The body bobs up and down and sways to the side; the breast's swing along each way, against her own path.
        let run = |cfg: BodyPhysicsConfig| {
            let (mut f, mut set) = hfake();
            let mut t = 1.0;
            let (mut up, mut side) = (0.0f32, 0.0f32);
            for n in 0..240 {
                t += 1.0 / 30.0;
                finger(&mut f, -1.5, 0.0);
                let w = std::f32::consts::TAU * (n as f32 / 30.0);
                f.locals[0] = [0.02 * (w * 0.8).sin(), 0.0, 0.02 * (w * 1.6).sin()];
                f.game_pose(0.0, true);
                let rest = f.object(2);
                unsafe { set.pose(f.at(), t, &cfg, NONE) };
                let d = sub(f.object(2), rest);
                if n > 60 {
                    up = up.max(d[2].abs());
                    side = side.max(d[0].abs());
                }
            }
            (up, side)
        };
        let base = run(still());
        assert_eq!(base, run(BodyPhysicsConfig { swing_up: 1.0, swing_down: 1.0, swing_forward: 1.0, swing_back: 1.0, swing_left_right: 1.0, ..still() }));
        let tall = run(BodyPhysicsConfig { swing_up: 2.0, swing_down: 2.0, ..still() });
        assert!(tall.0 > base.0 * 1.3 && (tall.1 - base.1).abs() < base.1 * 0.25, "up/down 2: {tall:?} against {base:?}");
        let flat = run(BodyPhysicsConfig { swing_up: 0.0, swing_down: 0.0, ..still() });
        assert!(flat.0 < base.0 * 0.3, "up/down 0: {flat:?} against {base:?}");
        let wide = run(BodyPhysicsConfig { swing_left_right: 3.0, ..still() });
        assert!(wide.1 > base.1 * 1.3, "left/right 3: {wide:?} against {base:?}");
        // A top's own range wins over hers.
        let (mut f, mut set) = hfake();
        let room = Room { motion: Motion { up: Some(0.0), down: Some(0.0), ..Default::default() }, ..NONE };
        let mut t = 1.0;
        let mut up = 0.0f32;
        for n in 0..240 {
            t += 1.0 / 30.0;
            finger(&mut f, -1.5, 0.0);
            f.locals[0] = [0.0, 0.0, 0.02 * (std::f32::consts::TAU * 1.6 * n as f32 / 30.0).sin()];
            f.game_pose(0.0, true);
            let rest = f.object(2);
            unsafe { set.pose(f.at(), t, &BodyPhysicsConfig { swing_up: 3.0, swing_down: 3.0, ..still() }, room) };
            if n > 60 {
                up = up.max((f.object(2)[2] - rest[2]).abs());
            }
        }
        assert!(up < base.0 * 0.3, "{up}");
    }

    /// The user's sliders with each side of the swing set on its own: up, down, forward, back, left/right.
    fn sides(r: [f32; 5]) -> BodyPhysicsConfig {
        BodyPhysicsConfig {
            breast: 2.0,
            softness: 1.0,
            settling: 0.4158,
            sag: 1.0,
            swing_up: r[0],
            swing_down: r[1],
            swing_forward: r[2],
            swing_back: r[3],
            swing_left_right: r[4],
            ..still()
        }
    }

    #[test]
    fn up_down_and_forward_back_set_apart_walk_smoothly() {
        // Each side alone, wide or narrow; at 100% all round it is 1.9 mm.
        for (r, most) in [
            ([2.0, 1.0, 1.0, 1.0, 1.0], 1.2),
            ([3.0, 0.5, 1.0, 1.0, 1.0], 1.5),
            ([2.0, 1.0, 2.0, 0.5, 2.0], 1.5),
            ([0.25, 1.0, 1.0, 1.0, 1.0], 3.0),
            ([1.0, 0.25, 1.0, 1.0, 1.0], 3.0),
            ([0.0, 1.0, 1.0, 1.0, 1.0], 4.5),
            ([1.0, 1.0, 1.0, 0.0, 1.0], 4.5),
        ] {
            let worst = [0.8f32, 1.0, 1.2].iter().fold(0.0f32, |m, &pace| {
                let (b, md, f, _) = walk_roughness_at(&sides(r), 2.5, pace);
                m.max(b.1).max(md.1).max(f.1)
            });
            assert!(worst < most, "{r:?}: {worst} mm");
        }
    }

    /// Farthest (mm) the breast bone goes up and down from where it starts while her chest rises and falls slowly.
    fn slow_up_down(cfg: &BodyPhysicsConfig) -> [f32; 2] {
        let (mut f, mut set) = hfake();
        let mut t = 1.0;
        let (mut hi, mut lo, mut start) = (f32::MIN, f32::MAX, 0.0);
        for n in 0..600 {
            t += 1.0 / 30.0;
            finger(&mut f, -1.5, 0.0);
            f.locals[0] = [0.0, 0.0, 0.12 * (std::f32::consts::TAU * 0.6 * (n as f32 / 30.0)).sin()];
            f.game_pose(0.0, true);
            f.size(2, 2.5);
            f.size(3, 2.5);
            let rest = f.object(2)[2];
            unsafe { set.pose(f.at(), t, cfg, NONE) };
            let z = f.object(2)[2] - rest;
            if n == 5 {
                start = z;
            } else if n > 150 {
                (hi, lo) = (hi.max(z), lo.min(z));
            }
        }
        [(hi - start) * 1000.0, (start - lo) * 1000.0]
    }

    #[test]
    fn each_side_of_the_swing_has_its_own_range() {
        let [up, down] = slow_up_down(&sides([1.0; 5]));
        let [less_up, same_down] = slow_up_down(&sides([0.25, 1.0, 1.0, 1.0, 1.0]));
        assert!(less_up < 0.7 * up && same_down > 0.6 * down, "{up} {down} -> {less_up} {same_down}");
        let [none_up, _] = slow_up_down(&sides([0.0, 1.0, 1.0, 1.0, 1.0]));
        assert!(none_up < 0.6 * up, "{up} -> {none_up}");
        let [same_up, less_down] = slow_up_down(&sides([1.0, 0.25, 1.0, 1.0, 1.0]));
        assert!(same_up > 0.5 * up && less_down < 0.85 * down, "{up} {down} -> {same_up} {less_down}");
        let [more_up, _] = slow_up_down(&sides([2.0, 1.0, 1.0, 1.0, 1.0]));
        assert!(more_up > 1.5 * up, "{up} -> {more_up}");
    }

    /// Worst distance (mm) from a smooth path of the breast bone, its middle and a follower over walking paces from
    /// 0.8 to 1.2 times the test walk, the user's sliders on big breasts.
    fn worst_walk(ranges: f32, weight: f32, paces: &[f32]) -> f32 {
        let user = BodyPhysicsConfig {
            breast: 2.0,
            softness: 1.0,
            settling: 0.4158,
            sag: 1.0,
            swing_up: ranges, swing_down: ranges,
            swing_forward: ranges, swing_back: ranges,
            swing_left_right: ranges,
            breast_weight: weight,
            ..still()
        };
        paces.iter().fold(0.0f32, |m, &pace| {
            let (b, md, f, _) = walk_roughness_at(&user, 2.5, pace);
            m.max(b.1).max(md.1).max(f.1)
        })
    }

    #[test]
    fn ranges_near_200_percent_stay_smooth_at_any_walking_pace() {
        // Before the wide-range brake (worst over these paces): 100% weight 2.2-5.5 mm from 125% to 225%, 400% weight
        // up to 4.2, 25% weight 0.9-2.1 (growing with the range).
        let paces = [0.8, 0.9, 1.0, 1.1, 1.2];
        for r in [1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 3.0] {
            for (w, most) in [(WEIGHT_RANGE.0, 1.6), (1.0, 1.15), (2.0, 1.3), (WEIGHT_RANGE.1, 1.35)] {
                let worst = worst_walk(r, w, &paces);
                assert!(worst < most, "range {r}, weight {w}: {worst} mm");
            }
        }
    }

    #[test]
    fn a_wide_range_braked_in_a_run_shakes_far_less() {
        // Quicker paces (a run): before the brake 100% weight at range 175-200% showed 20-26 mm.
        let paces = [1.3, 1.4, 1.5, 1.6];
        for r in [1.5, 2.0, 2.5] {
            for w in [1.0, WEIGHT_RANGE.1] {
                let worst = worst_walk(r, w, &paces);
                assert!(worst < 2.5, "range {r}, weight {w}: {worst} mm");
            }
        }
    }

    #[test]
    fn the_wide_range_brake_leaves_most_of_the_swing() {
        // At 200% the swing still goes most of its way (it was 96 mm in the test walk, 48 at 100%).
        let travel = |r: f32| {
            let cfg = BodyPhysicsConfig {
                breast: 2.0,
                softness: 1.0,
                settling: 0.4158,
                sag: 1.0,
                swing_up: r, swing_down: r,
                swing_forward: r, swing_back: r,
                swing_left_right: r,
                ..still()
            };
            let (mut f, mut set) = hfake();
            let mut t = 1.0;
            let mut most = 0.0f32;
            for n in 0..300 {
                t += 1.0 / 30.0;
                finger(&mut f, -1.5, 0.0);
                let w = std::f32::consts::TAU * (n as f32 / 30.0);
                f.locals[0] = [0.03 * (w * 0.9).sin(), 0.02 * (w * 1.8).cos(), 0.025 * (w * 1.8).sin()];
                f.game_pose(0.0, true);
                f.size(2, 2.5);
                f.size(3, 2.5);
                let rest = f.object(2);
                unsafe { set.pose(f.at(), t, &cfg, NONE) };
                if n > 150 {
                    most = most.max(dist(f.object(2), rest));
                }
            }
            most
        };
        let (one, two) = (travel(1.0), travel(2.0));
        assert!(two > 1.4 * one && two > 0.07, "100%: {one}, 200%: {two}");
    }

    #[test]
    fn wide_ranges_stay_smooth_while_she_walks() {
        let user = BodyPhysicsConfig {
            breast: 2.0,
            softness: 1.0,
            settling: 0.4158,
            sag: 1.0,
            swing_up: 3.0, swing_down: 3.0,
            swing_forward: 3.0, swing_back: 3.0,
            swing_left_right: 3.0,
            ..still()
        };
        let (bone, middle, follower, game) = walk_roughness(&user, 2.5);
        assert!(bone.1 < 1.0 && middle.1 < 1.0 && follower.1 < 1.0, "{bone:?} {middle:?} {follower:?} (game {game:?})");
    }

    #[test]
    fn a_free_swing_eases_into_its_limit() {
        let (mut f, mut set) = hfake();
        let cfg = BodyPhysicsConfig { breast: 2.0, softness: 1.0, settling: 1.0, ..still() };
        let mut t = 1.0;
        let mut peak = 0.0f32;
        for n in 0..200 {
            t += DT;
            finger(&mut f, -1.5, 0.0);
            // Hard jolts up and down, far past the limit.
            f.game_pose(if (n / 6) % 2 == 0 { 0.0 } else { 0.25 }, true);
            let rest = f.object(2);
            unsafe { set.pose(f.at(), t, &cfg, NONE) };
            peak = peak.max(dist(f.object(2), rest));
        }
        assert!(peak <= MAX_OFF + 1e-5 && peak > SOFT_START * MAX_OFF, "{peak}");
    }
    /// The inner side of each test ball (the side that faces the other breast), as `breast_inner` has the game's.
    fn inner_of(ball: Soft, toward: f32) -> &'static [crate::soft_points::SkinPoint] {
        let pts: Vec<_> = ball.0.iter().filter(|p| p[0].3[0] * toward > 0.6).step_by(2).take(16).copied().collect();
        Box::leak(pts.into_boxed_slice())
    }

    /// The hand test body with the inner skin of its balls; the balls touch at rest (2 mm into each other).
    fn mfake() -> (Fake, Set) {
        let (f, mut set) = hfake();
        let s = soft();
        set.inner = [inner_of(s[0], 1.0), inner_of(s[1], -1.0)];
        (f, set)
    }

    fn local_size(f: &Fake, bone: usize) -> [f32; 3] {
        let o = f.slot(bone) * 12 + 8;
        [f.buf[o], f.buf[o + 1], f.buf[o + 2]]
    }

    /// The breasts swing at each other (left at `left`, right at `right` m/s along the way between them, in the spring's
    /// measure) after a still second. Per pose: how far they are pressed (m), the left bone's size across, both bones'
    /// place across (object x), and whether anything differs from the same run without their inner skin.
    struct Clap {
        pressed: Vec<f32>,
        across: Vec<f32>,
        x: Vec<[f32; 2]>,
    }

    fn clap(cfg: &BodyPhysicsConfig, room: Room, left: f32, right: f32, inner: bool) -> Clap {
        let (mut f, mut set) = if inner { mfake() } else { hfake() };
        let mut t = 1.0;
        let mut out = Clap { pressed: Vec::new(), across: Vec::new(), x: Vec::new() };
        for n in 0..150 {
            t += DT;
            finger(&mut f, -1.5, 0.0);
            f.game_pose(0.0, true);
            f.size(2, 1.0);
            f.size(3, 1.0);
            if n == 60 {
                for (i, v) in [(0, left), (1, right)] {
                    set.springs[i].as_mut().unwrap().v = Vec3::new(v, 0.0, 0.0);
                }
            }
            unsafe { set.pose(f.at(), t, cfg, room) };
            out.pressed.push(set.pressed);
            out.across.push(local_size(&f, 2)[0]);
            out.x.push([f.object(2)[0], f.object(3)[0]]);
        }
        out
    }

    #[test]
    fn breasts_that_touch_at_rest_are_not_pressed() {
        let a = clap(&still(), NONE, 0.0, 0.0, true);
        let b = clap(&still(), NONE, 0.0, 0.0, false);
        assert!(a.pressed.iter().all(|p| *p == 0.0));
        assert_eq!(a.x, b.x, "standing still, the touch at rest changes nothing");
        assert_eq!(a.across, b.across);
    }

    #[test]
    fn breasts_that_do_not_come_closer_are_left_exactly_as_they_were() {
        // The test breasts touch at rest. Swinging away from each other, nothing changes until they come back.
        let a = clap(&still(), NONE, -0.4, 0.4, true);
        let b = clap(&still(), NONE, -0.4, 0.4, false);
        let back = b.x.iter().position(|x| x[1] - x[0] < b.x[0][1] - b.x[0][0] - 1e-5).unwrap();
        assert!(back > 62 && a.pressed[..back].iter().all(|p| *p == 0.0));
        assert_eq!(a.x[..back], b.x[..back]);
        assert_eq!(a.across[..back], b.across[..back]);
        // Both bouncing up and down (or forward) together: they slide along each other, never pressed.
        for v in [Vec3::new(0.0, 0.0, 0.8), Vec3::new(0.0, 0.8, 0.0)] {
            let run = |inner: bool| {
                let (mut f, mut set) = if inner { mfake() } else { hfake() };
                let (mut t, mut out) = (1.0, Vec::new());
                for n in 0..120 {
                    t += DT;
                    finger(&mut f, -1.5, 0.0);
                    f.game_pose(0.0, true);
                    if n == 60 {
                        set.springs[0].as_mut().unwrap().v = v;
                        set.springs[1].as_mut().unwrap().v = v;
                    }
                    unsafe { set.pose(f.at(), t, &still(), NONE) };
                    assert_eq!(set.pressed, 0.0, "{v:?} pose {n}");
                    out.push((f.object(2), f.object(3), local_size(&f, 2)));
                }
                out
            };
            assert_eq!(run(true), run(false));
        }
    }

    fn deepest(c: &Clap) -> f32 {
        c.pressed.iter().fold(0.0f32, |m, p| m.max(*p))
    }

    fn flattest(c: &Clap) -> f32 {
        c.across.iter().fold(1.0f32, |m, p| m.min(*p))
    }

    /// How much closer the two bones came than at rest (m), and how far the right one went out past its place.
    fn closer(c: &Clap) -> f32 {
        c.x.iter().map(|x| x[0] - x[1]).fold(f32::MIN, f32::max) - (c.x[0][0] - c.x[0][1])
    }

    fn right_out(c: &Clap) -> f32 {
        c.x.iter().skip(60).take(30).map(|x| x[1] - c.x[59][1]).fold(0.0f32, f32::max)
    }

    #[test]
    fn a_clap_stops_both_presses_them_flat_and_they_part_softly() {
        let free = clap(&still(), NONE, 0.8, -0.8, false);
        let met = clap(&still(), NONE, 0.8, -0.8, true);
        // Without the contact they swing 40 mm into each other; with it they stop once the skin meets (13 mm apart on
        // the test body) and a few mm of press.
        assert!(closer(&met) < 0.6 * closer(&free), "bones came {} mm closer, {} without", closer(&met) * 1e3, closer(&free) * 1e3);
        assert!(deepest(&met) > 0.002 && deepest(&met) < 0.03, "pressed {} mm", deepest(&met) * 1e3);
        assert!(flattest(&met) < 0.95 && flattest(&met) >= 0.7, "squashed to {}", flattest(&met));
        // They part softly: each bounces back out less far than it swings out on its own.
        assert!(right_out(&met) < 0.7 * right_out(&free), "{} mm out, {} alone", right_out(&met) * 1e3, right_out(&free) * 1e3);
        // From the flattest pose on the size only grows back, never by more than a few percent a pose: no trembling,
        // no snap.
        let low = met.across.iter().position(|a| *a == flattest(&met)).unwrap();
        for w in met.across[low..].windows(2) {
            assert!(w[1] >= w[0] && w[1] - w[0] < 0.07, "{:?}", &met.across[low..low + 12]);
        }
        // And all back as it was a second later.
        assert_eq!(*met.pressed.last().unwrap(), 0.0);
        assert_eq!(*met.across.last().unwrap(), 1.0);
    }

    #[test]
    fn a_harder_clap_presses_flatter_and_heavier_breasts_flatter_still() {
        let soft = clap(&still(), NONE, 0.5, -0.5, true);
        let hard = clap(&still(), NONE, 1.2, -1.2, true);
        let heavy = clap(&BodyPhysicsConfig { breast_weight: 3.0, ..still() }, NONE, 1.2, -1.2, true);
        let light = clap(&BodyPhysicsConfig { breast_weight: 0.5, ..still() }, NONE, 1.2, -1.2, true);
        assert!(deepest(&soft) > 0.0 && deepest(&hard) > 2.0 * deepest(&soft), "{} {}", deepest(&soft), deepest(&hard));
        assert!(flattest(&hard) < flattest(&soft));
        assert!(deepest(&heavy) > 1.3 * deepest(&hard) && deepest(&light) < 0.8 * deepest(&hard));
        // Heavier ones stay pressed together longer.
        let long = |c: &Clap| c.pressed.iter().filter(|p| **p > 0.0005).count();
        assert!(long(&heavy) > long(&hard) && long(&hard) > long(&light), "{} {} {}", long(&light), long(&hard), long(&heavy));
    }

    #[test]
    fn a_breast_that_swings_into_a_still_one_pushes_it_along() {
        let met = clap(&still(), NONE, 1.6, 0.0, true);
        let free = clap(&still(), NONE, 1.6, 0.0, false);
        assert!(right_out(&met) > 0.005 && right_out(&free) < 1e-6, "pushed {} mm", right_out(&met) * 1e3);
        // The hit slows the one that swung in: it comes less far than alone.
        assert!(closer(&met) < 0.7 * closer(&free));
    }

    #[test]
    fn under_a_top_the_press_grows_less_into_the_other_ways() {
        let top = Room { support: 0.5, ..NONE };
        let bare = flattest(&clap(&still(), NONE, 1.2, -1.2, true));
        let worn = flattest(&clap(&still(), top, 1.2, -1.2, true));
        assert!(bare < 1.0 && worn < 1.0, "{bare} {worn}");
        let up = |room: Room| {
            let (mut f, mut set) = mfake();
            let mut t = 1.0;
            let mut most = 0.0f32;
            for n in 0..100 {
                t += DT;
                finger(&mut f, -1.5, 0.0);
                f.game_pose(0.0, true);
                if n == 60 {
                    set.springs[0].as_mut().unwrap().v = Vec3::new(1.2, 0.0, 0.0);
                    set.springs[1].as_mut().unwrap().v = Vec3::new(-1.2, 0.0, 0.0);
                }
                unsafe { set.pose(f.at(), t, &still(), room) };
                most = most.max(local_size(&f, 2)[2]);
            }
            most
        };
        let (bare_up, worn_up) = (up(NONE), up(top));
        assert!(bare_up > 1.0 && worn_up > 1.0 && worn_up - 1.0 < 0.5 * (bare_up - 1.0), "{bare_up} {worn_up}");
    }

    #[test]
    fn the_press_works_with_sides_set_apart_and_with_a_hand_on_the_breast() {
        let sides = BodyPhysicsConfig { swing_up: 2.0, swing_down: 0.5, swing_forward: 1.5, swing_back: 0.25, swing_left_right: 1.5, ..still() };
        let c = clap(&sides, NONE, 1.2, -1.2, true);
        assert!(deepest(&c) > 0.0 && c.x.iter().flatten().all(|v| v.is_finite()));
        assert_eq!(*c.across.last().unwrap(), 1.0);
        // No swing to the sides: they cannot clap.
        let none = clap(&BodyPhysicsConfig { swing_left_right: 0.0, ..still() }, NONE, 1.2, -1.2, true);
        assert!(none.pressed.iter().all(|p| *p == 0.0));
        // A hand resting on the left breast while they meet.
        let (mut f, mut set) = mfake();
        let mut t = 1.0;
        let mut most = 0.0f32;
        for n in 0..120 {
            t += DT;
            finger(&mut f, front() - FINGER_R + 0.005, 0.0);
            f.game_pose(0.0, true);
            if n == 60 {
                set.springs[0].as_mut().unwrap().v = Vec3::new(1.2, 0.0, 0.0);
                set.springs[1].as_mut().unwrap().v = Vec3::new(-1.2, 0.0, 0.0);
            }
            unsafe { set.pose(f.at(), t, &still(), NONE) };
            most = most.max(set.pressed);
            assert!(f.object(2).iter().chain(&f.object(3)).all(|v| v.is_finite()));
        }
        assert!(most > 0.0);
    }

    #[test]
    fn the_press_is_held_off_on_a_second_pass_and_shows_the_same() {
        let (mut f, mut set) = mfake();
        let mut t = 1.0;
        for n in 0..63 {
            t += DT;
            finger(&mut f, -1.5, 0.0);
            f.game_pose(0.0, true);
            if n == 60 {
                set.springs[0].as_mut().unwrap().v = Vec3::new(1.2, 0.0, 0.0);
                set.springs[1].as_mut().unwrap().v = Vec3::new(-1.2, 0.0, 0.0);
            }
            unsafe { set.pose(f.at(), t, &still(), NONE) };
        }
        assert!(set.pressed > 0.0);
        let (size, place) = (local_size(&f, 2), f.local(2));
        f.game_pose(0.0, true);
        unsafe { set.pose(f.at(), t + 0.0005, &still(), NONE) };
        assert_eq!((local_size(&f, 2), f.local(2)), (size, place), "the same press again within the frame");
    }

    /// Cost of a pose while the breasts swing into each other, against the same without their inner skin (run with
    /// --ignored; timing, not a check).
    #[test]
    #[ignore]
    fn timing_of_poses_with_the_breasts_meeting() {
        for inner in [false, true] {
            let (mut f, mut set) = if inner { mfake() } else { hfake() };
            let mut t = 1.0;
            let runs = 20_000;
            let mut spent = std::time::Duration::ZERO;
            for n in 0..runs {
                t += DT;
                finger(&mut f, -1.5, 0.0);
                f.game_pose(0.0, true);
                if n % 30 == 0 {
                    set.springs[0].as_mut().unwrap().v = Vec3::new(1.2, 0.0, 0.0);
                    set.springs[1].as_mut().unwrap().v = Vec3::new(-1.2, 0.0, 0.0);
                }
                let start = std::time::Instant::now();
                unsafe { set.pose(f.at(), t, &still(), NONE) };
                spent += start.elapsed();
            }
            eprintln!("inner {inner}: {:.2} us a pose", spent.as_secs_f64() * 1e6 / runs as f64);
        }
    }
}
#[cfg(test)]
mod amp {
    use super::*;
    /// Up and down of a free breast while she runs, mm, for some settings.
    #[test]
    fn amp_up_down() {
        let n = 30 * 8;
        let to: Vec<Vec3> = (0..n).map(|k| { let t = k as f32 / 30.0; Vec3::new(0.0, 0.0, 0.035 * (std::f32::consts::TAU * 2.8 * t).sin()) }).collect();
        let at: Vec<Vec3> = (0..n).map(|_| Vec3::new(0.0, -0.12, 0.0)).collect();
        let c = |bounce: f32, soft: f32, up: f32, down: f32, weight: f32| BodyPhysicsConfig { breast: bounce, softness: soft, settling: 0.0, sag: 0.535, swing_up: up, swing_down: down, swing_forward: 0.67, swing_back: 0.26, swing_left_right: 1.0, breast_weight: weight, ..Default::default() };
        for (b, s, u, d, w) in [(1.0,0.25,3.0,0.0,2.311),(1.0,0.25,1.0,0.0,2.311),(1.0,0.25,3.0,1.0,2.311),(1.0,0.25,3.0,1.0,1.0),(1.5,0.45,2.0,1.0,1.5),(1.5,0.45,3.0,1.0,1.5),(1.5,0.45,3.0,0.5,1.0),(2.0,0.45,3.0,1.0,1.0),(1.5,0.25,3.0,0.0,2.311),(1.5,0.25,3.0,0.0,1.0),(1.5,0.45,3.0,0.0,1.0),(1.5,0.45,1.0,3.0,1.0)] {
            let o = swings_along(&to, &at, &c(b, s, u, d, w), 1.0);
            let z: Vec<f32> = o[n / 2..].iter().map(|p| p.z * 1e3).collect();
            println!("AMP bounce {b} soft {s} up {u} down {d} weight {w}: up {:.0} down {:.0}", z.iter().fold(0.0f32, |a, b| a.max(*b)), z.iter().fold(0.0f32, |a, b| a.min(*b)));
        }
    }
}
