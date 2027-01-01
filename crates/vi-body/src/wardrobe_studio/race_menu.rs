//! The race menu: Body Studio's rows and the face shape sliders, edited anywhere in the world.
//!
//! This is the half without a picture. `racemenu.luau` draws the menu and reads the controller; `racemenu.asi` carries
//! its commands here and the state back, through the three exports at the end. Everything that touches the game or a
//! preset runs in [`tick`], on the script thread.
//!
//! A row does here exactly what it does in the wardrobe (`step_row`, `reset_single_row`, `commit_current_draft`, ...).
//! New here are the face shape rows, setting a value directly, choosing from a list, and undo.
//!
//! One difference: a body preset is opened here without being worn. What the lead wears, and which presets the workout
//! body grows into, changes only through "Use as" (see [`Place`]), so every one of them can be edited.

use std::collections::HashSet;
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use body_core::face_shape::{self, FACE_CONTROLS, How};

use super::*;
use crate::ALONE;
use crate::obody_target::{self, TargetedPed};
use crate::char_people::KINDS;
use crate::physics_presets::{self, BODY, Part};
use crate::{breast_support, face_mesh, obody_naked, obody_ui, underwear};

/// The heading of the presets for the "Motion" sliders.
const PHYSICS: &str = "Physics Presets";

/// The menu's tabs, and under each one its headings in order. A heading belongs to one tab.
const TABS: &[(&str, &[&str])] = &[
    ("Presets", &["Body Preset", "Open One of Your Bodies", "Use This Preset as", "Face Preset", "Everything", "The Woman You Looked At", OBODY, POOL]),
    ("Character", &["Character Swap", "Skin Colour"]),
    ("Body", &["Clothes", "Chest", "Waist", "Hips and Butt", "Legs", "Shoulders and Back", "Arms", "Anatomy", PHYSICS, "Motion", "Limits"]),
    ("Skin", &["Skin Details", "Body Hair"]),
    ("Head", &["Head", "Ears", "Neck"]),
    ("Face", &["Jaw", "Chin", "Cheeks", "Nose"]),
    ("Eyes", &["Eyes", "Brows", "Lashes"]),
    ("Mouth", &["Lips", "Mouth"]),
    ("Hair", &["Hair", "Facial Hair"]),
    ("Makeup", &["Makeup", "Lip Makeup", "Face Paint", "Nails"]),
    ("Piercings", &["Piercings"]),
    ("Tattoos", &["Tattoos"]),
    #[cfg(not(feature = "standalone"))]
    ("Workout", &["Workout", "Skin maps"]),
];

/// What RaceMenu on its own leaves to the body mod: clothes, physics, training, other people, and what only shows on a
/// bare body.
const NOT_ALONE: [&str; 10] = [
    "Clothes", "Open One of Your Bodies", "The Woman You Looked At", OBODY, POOL, PHYSICS, "Motion", "Anatomy", "Workout",
    "Skin maps",
];

fn is_offered(row: Row, heading: &str) -> bool {
    use WardrobeRowKind as W;
    !ALONE
        || !(NOT_ALONE.contains(&heading)
            || matches!(row, Row::Act(Act::UseMuscular | Act::UseFat | Act::UseBoth))
            || matches!(row, Row::Studio(_, W::PubicHairStyle | W::PubicHairColor)))
}

/// Presses on one row closer together than this are one step of undo.
const SAME_EDIT_MS: u64 = 1_200;
const MOST_UNDO: usize = 60;
/// The menu asks for news all the time. After this many ticks without a word its script is gone.
const SILENT_TICKS: u32 = 900;
/// Things also change by themselves (a character that streams in), so the state is read again this often.
const REREAD_MS: u64 = 200;
/// The same while pictures are made, which wait for each choice to be on.
const REREAD_TRYING_MS: u64 = 30;
/// A swapped body streams in piece by piece. Only a character who stays another one for this long is one.
const OTHER_SELF_MS: u64 = 4_000;
/// The bones the camera follows; hands and feet have the tags of `wardrobe_cam`.
const LOOK_BONES: [(&str, u32); 8] = [
    ("head", bones::SKEL_HEAD_TAG),
    ("pelvis", bones::SKEL_PELVIS_TAG),
    ("larm", bones::SKEL_L_UPPERARM_TAG),
    ("rarm", bones::SKEL_R_UPPERARM_TAG),
    ("lhand", 0xA49B_BD43),
    ("rhand", 0xB35A_BA83),
    ("lfoot", 0x3EC3_BB37),
    ("rfoot", 0xAFCE_3373),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    SaveBody,
    NewBody,
    RenameBody,
    DeleteBody,
    SaveFace,
    NewFace,
    RenameFace,
    DeleteFace,
    ResetAll,
    ClearMakeup,
    RemoveHair,
    // The menu's script knows some of these by number, so new ones go to the end.
    OpenDefault,
    OpenMuscular,
    OpenFat,
    OpenBoth,
    UseDefault,
    UseMuscular,
    UseFat,
    UseBoth,
    Bare,
    HideUnderwear,
    BottomLayer,
    RandomBody,
    HerBody,
    HerBare,
    // The presets of `physics_presets.rs`: the list, save over, save as new, delete.
    BreastPhysics,
    SaveBreastPhysics,
    NewBreastPhysics,
    DeleteBreastPhysics,
    ButtPhysics,
    SaveButtPhysics,
    NewButtPhysics,
    DeleteButtPhysics,
    // The settings of the OBody bodies for the people in the street.
    ObodyRandom,
    ObodyWindow,
    ObodyHold,
    ObodyKey,
    ObodyPad,
    ObodyRange,
    ObodyClear,
    ObodyUse,
    ObodyUseAll,
    ObodyUseNone,
    // Under a tight top the soft breasts stop at it as drawn.
    LiveWall,
}

const OBODY: &str = "Bodies on Adult Women";
const POOL: &str = "Which Presets Random Bodies Use";
const RANGES: [&str; 8] = ["6 m", "8 m", "10 m", "12 m", "14 m", "16 m", "18 m", "20 m"];

/// The choices of an OBody setting that is a list, and the one that is set.
fn obody_list(act: Act) -> Option<(usize, Vec<&'static str>)> {
    use crate::mod_settings as m;
    Some(match act {
        Act::ObodyKey => (m::get_obody_kb(), m::KB_KEY_OPTIONS.iter().map(|o| o.0).collect()),
        Act::ObodyPad => (m::get_obody_pad(), m::PAD_COMBO_OPTIONS.iter().map(|o| o.0).collect()),
        Act::ObodyRange => (m::get_obody_range(), RANGES.to_vec()),
        _ => return None,
    })
}

fn obody_set(act: Act, to: usize) {
    use crate::mod_settings as m;
    match act {
        Act::ObodyKey => m::set_obody_kb(to),
        Act::ObodyPad => m::set_obody_pad(to),
        Act::ObodyRange if to < RANGES.len() => m::set_obody_range(to),
        _ => {}
    }
}

fn obody_on(act: Act) -> bool {
    let c = state::obody_config();
    match act {
        Act::ObodyRandom => c.auto_distribute,
        Act::ObodyWindow => c.enabled,
        _ => c.hold_npc_still,
    }
}

fn obody_toggle(act: Act) {
    let on = !obody_on(act);
    state::update_obody_config(|c| match act {
        Act::ObodyRandom => c.auto_distribute = on,
        Act::ObodyWindow => c.enabled = on,
        _ => c.hold_npc_still = on,
    });
}

/// The presets a random body can be, by slug. There are hundreds with imported ones: never one row for each.
fn pool() -> Vec<String> {
    state::preset_list_for_gender(false).into_iter().map(|(slug, _)| slug).filter(|s| !s.is_empty()).collect()
}

fn left_out() -> HashSet<String> {
    state::obody_config().auto_distribute_blacklist.iter().map(|s| s.to_ascii_lowercase()).collect()
}

/// Lets the random bodies use this preset, or no longer.
fn pool_toggle(slug: &str) {
    state::update_obody_config(|c| {
        let out = &mut c.auto_distribute_blacklist;
        let had = out.len();
        out.retain(|s| !s.eq_ignore_ascii_case(slug));
        if out.len() == had {
            out.push(slug.to_owned());
        }
    });
}

/// What a row of the physics presets does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Preset {
    Choose,
    Save,
    New,
    Delete,
}

impl Act {
    /// Not of the character the menu is open for, but of the woman in front of them.
    fn is_hers(self) -> bool {
        matches!(self, Self::HerBody | Self::HerBare)
    }

    #[cfg(feature = "standalone")]
    fn physics(self) -> Option<(Part, Preset)> {
        None
    }

    #[cfg(not(feature = "standalone"))]
    fn physics(self) -> Option<(Part, Preset)> {
        Some(match self {
            Self::BreastPhysics => (Part::Breasts, Preset::Choose),
            Self::SaveBreastPhysics => (Part::Breasts, Preset::Save),
            Self::NewBreastPhysics => (Part::Breasts, Preset::New),
            Self::DeleteBreastPhysics => (Part::Breasts, Preset::Delete),
            Self::ButtPhysics => (Part::Butt, Preset::Choose),
            Self::SaveButtPhysics => (Part::Butt, Preset::Save),
            Self::NewButtPhysics => (Part::Butt, Preset::New),
            Self::DeleteButtPhysics => (Part::Butt, Preset::Delete),
            _ => return None,
        })
    }

    fn is_obody_switch(self) -> bool {
        matches!(self, Self::ObodyRandom | Self::ObodyWindow | Self::ObodyHold)
    }

    fn is_switch(self) -> bool {
        matches!(self, Self::Bare | Self::HideUnderwear | Self::HerBare | Self::LiveWall) || self.is_obody_switch()
    }
}

/// A preset is one of the lead's bodies when it stands in one of these places: the body worn, and the three that the
/// workout body grows into.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    Default,
    Muscular,
    Fat,
    Both,
}

impl Place {
    #[cfg(not(feature = "standalone"))]
    const ALL: [Self; 4] = [Self::Default, Self::Muscular, Self::Fat, Self::Both];
    /// Without the training body there is only the one that is worn.
    #[cfg(feature = "standalone")]
    const ALL: [Self; 1] = [Self::Default];

    fn name(self) -> &'static str {
        match self {
            Self::Default if ALONE => "Worn",
            Self::Default => "Default",
            Self::Muscular => "Muscular",
            Self::Fat => "Fat",
            Self::Both => "Muscular + Fat",
        }
    }

    fn open(self) -> Act {
        [Act::OpenDefault, Act::OpenMuscular, Act::OpenFat, Act::OpenBoth][self as usize]
    }

    fn take(self) -> Act {
        [Act::UseDefault, Act::UseMuscular, Act::UseFat, Act::UseBoth][self as usize]
    }

    fn of(kind: WardrobeRowKind) -> Option<Self> {
        Some(match kind {
            WardrobeRowKind::WorkoutMuscular => Self::Muscular,
            WardrobeRowKind::WorkoutFat => Self::Fat,
            WardrobeRowKind::WorkoutBoth => Self::Both,
            _ => return None,
        })
    }

    fn field(self, c: &mut WorkoutConfig) -> Option<&mut String> {
        match self {
            Self::Default => None,
            Self::Muscular => Some(&mut c.muscular_preset),
            Self::Fat => Some(&mut c.fat_preset),
            Self::Both => Some(&mut c.muscular_fat_preset),
        }
    }

    fn slug(self, slot: CharacterSlot) -> String {
        let mut c = state::workout(workout_lead(slot));
        self.field(&mut c).map_or_else(|| state::assigned_slug(slot), |s| s.clone())
    }

    fn put(self, slot: CharacterSlot, slug: &str) {
        let lead = workout_lead(slot);
        let mut c = state::workout(lead);
        match self.field(&mut c) {
            Some(at) => {
                *at = slug.to_owned();
                state::set_workout(lead, c);
            }
            None => state::assign_preset_slug(slot, slug.to_owned()),
        }
    }

    /// The places a preset stands in. Stock is only ever worn: in the other places it means that there is none.
    fn having(slot: CharacterSlot, slug: &str) -> Vec<Self> {
        Self::ALL.into_iter().filter(|p| p.slug(slot) == slug && (*p == Self::Default || !slug.is_empty())).collect()
    }

    /// The name of the preset in this place.
    fn shown(self, slot: CharacterSlot) -> String {
        match (state::load_preset_by_slug(&self.slug(slot)), self) {
            (Some(p), _) => p.name,
            (None, Self::Default) => "Vanilla Stock".to_owned(),
            (None, Self::Both) => "Mix of both".to_owned(),
            (None, _) => "None".to_owned(),
        }
    }
}

/// `Default, Muscular`
fn listed(places: &[Place]) -> String {
    places.iter().map(|p| p.name()).collect::<Vec<_>>().join(", ")
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Studio(usize, WardrobeRowKind),
    Face(usize),
    Act(Act),
}

impl Row {
    fn id(self) -> String {
        match self {
            Row::Studio(i, _) => format!("s{i}"),
            Row::Face(i) => format!("f{i}"),
            Row::Act(a) => format!("a{}", a as u8),
        }
    }

    fn from_id(id: &str, slot: CharacterSlot) -> Option<Self> {
        // "hair" is the hairstyles, wherever they stand: the lists of other mods are made from them.
        rows(slot).into_iter().map(|(r, _)| r).find(|r| match r {
            Row::Studio(_, WardrobeRowKind::Groom(GroomCategory::Hairstyle)) if id == "hair" => true,
            _ => r.id() == id,
        })
    }
}

/// The heading a Body Studio row stands under. `None`: the menu has its own way for it.
fn heading(row: WardrobeRowKind) -> Option<&'static str> {
    use GroomCategory as G;
    use WardrobeRowKind as W;
    Some(match row {
        W::PresetCycle => "Body Preset",
        W::FacePresetCycle => "Face Preset",
        W::SaveNewPreset | W::SaveCurrentPreset | W::RenamePreset | W::DeleteCustomPreset | W::SaveNewFacePreset
        | W::SaveCurrentFacePreset | W::RenameFacePreset | W::DeleteFacePreset | W::ResetAll | W::ClearAllMakeup
        | W::RemoveAllBodyHair => return None,
        W::CharFace | W::CharHair | W::CharBody => "Character Swap",
        W::HeadEthnicity | W::BodySkinShade | W::Groom(G::SkinTone) => "Skin Colour",
        W::Morph(id, _) => {
            let has = |parts: &[&str]| parts.iter().any(|p| id.contains(p));
            if has(&["breast", "cleavage", "chest"]) {
                "Chest"
            } else if has(&["butt", "hip"]) {
                "Hips and Butt"
            } else if has(&["belly", "muffin"]) {
                "Waist"
            } else if has(&["thigh", "calf"]) {
                "Legs"
            } else if has(&["arm", "biceps", "triceps"]) {
                "Arms"
            } else {
                "Shoulders and Back"
            }
        }
        W::BreastBone => "Chest",
        W::ButtBone => "Hips and Butt",
        W::WaistBone => "Waist",
        W::ThighBone | W::CalfBone => "Legs",
        W::PenisLength | W::PenisGirth | W::PenisHead | W::ScrotumSize => "Anatomy",
        W::BreastBounce | W::BreastSoftness | W::BreastSettling | W::BreastWeight | W::CleavageBounce | W::TopBounce | W::SoftTissue | W::BreastSag | W::BreastUp | W::BreastDown
        | W::BreastForward | W::BreastBack | W::BreastLeftRight | W::ButtBounce | W::ButtSoftness | W::ButtSettling | W::ButtHeight => "Motion",
        W::Uncapped => "Limits",
        W::NormalTier | W::Cellulite | W::StretchmarksStyle | W::Stretchmarks | W::TanlinesStyle | W::Tanlines
        | W::BodySweat | W::BodyOil => "Skin Details",
        W::PubicHairStyle | W::PubicHairColor | W::ArmpitHairStyle | W::ArmpitHairColor | W::ArmHair
        | W::Groom(G::ChestHair | G::LegHair | G::FullBodyHair) => "Body Hair",
        W::EyeColor => "Eyes",
        W::EyebrowColor | W::Groom(G::Eyebrows | G::EyebrowColor) => "Brows",
        W::Groom(G::Eyelashes | G::EyelashColor) => "Lashes",
        W::LipPreset | W::LipFullness | W::LipUpper | W::LipLower | W::LipWidth | W::LipCorners => "Lips",
        W::Groom(G::TeethGrills) => "Mouth",
        W::Groom(G::Hairstyle | G::HairColor) => "Hair",
        W::Groom(G::FacialHair | G::FacialHairColor) => "Facial Hair",
        W::Groom(G::MakeupPreset | G::Eyeshadow | G::Eyeliner | G::FaceMakeup | G::Blush) => "Makeup",
        W::Groom(G::Lips | G::LipGloss | G::LipLiner) => "Lip Makeup",
        W::FacepaintStyle | W::FacepaintColor | W::FacepaintFinish | W::FacepaintOpacity => "Face Paint",
        W::Groom(G::Fingernails | G::Toenails) => "Nails",
        W::Groom(
            G::Earrings | G::PiercingsUpperEarL | G::PiercingsUpperEarR | G::PiercingsNose | G::PiercingsLip
            | G::PiercingsBrowL | G::PiercingsBrowR,
        ) => "Piercings",
        W::Groom(
            G::TattooHead | G::TattooLeftArm | G::TattooRightArm | G::TattooHands | G::TattooChest | G::TattooBack
            | G::TattooLeftLeg | G::TattooRightLeg,
        ) => "Tattoos",
        W::WorkoutBody | W::WorkoutMuscular | W::WorkoutFat | W::WorkoutBoth | W::WorkoutBreasts
        | W::WorkoutSpeed => "Workout",
        W::SkinMaps | W::SkinMapMuscle(_) | W::SkinMapFat(_) => "Skin maps",
    })
}

/// Every row of the menu for this character with its heading, in the order of [`TABS`].
fn rows(slot: CharacterSlot) -> Vec<(Row, &'static str)> {
    let studio = rows_for_slot(slot).iter().enumerate();
    let studio = studio.filter_map(|(i, &r)| heading(r).map(|h| (Row::Studio(i, r), h)));
    let face = FACE_CONTROLS.iter().enumerate().map(|(i, c)| (Row::Face(i), c.section));
    let acts = [
        (Act::Bare, "Clothes"),
        (Act::HideUnderwear, "Clothes"),
        (Act::BottomLayer, "Clothes"),
        (Act::LiveWall, "Motion"),
        (Act::RandomBody, "Body Preset"),
        (Act::SaveBody, "Body Preset"),
        (Act::NewBody, "Body Preset"),
        (Act::RenameBody, "Body Preset"),
        (Act::DeleteBody, "Body Preset"),
        (Act::OpenDefault, "Open One of Your Bodies"),
        (Act::OpenMuscular, "Open One of Your Bodies"),
        (Act::OpenFat, "Open One of Your Bodies"),
        (Act::OpenBoth, "Open One of Your Bodies"),
        (Act::UseDefault, "Use This Preset as"),
        (Act::UseMuscular, "Use This Preset as"),
        (Act::UseFat, "Use This Preset as"),
        (Act::UseBoth, "Use This Preset as"),
        (Act::SaveFace, "Face Preset"),
        (Act::NewFace, "Face Preset"),
        (Act::RenameFace, "Face Preset"),
        (Act::DeleteFace, "Face Preset"),
        (Act::ResetAll, "Everything"),
        (Act::ClearMakeup, "Makeup"),
        (Act::RemoveHair, "Body Hair"),
        (Act::HerBody, "The Woman You Looked At"),
        (Act::HerBare, "The Woman You Looked At"),
        (Act::BreastPhysics, PHYSICS),
        (Act::SaveBreastPhysics, PHYSICS),
        (Act::NewBreastPhysics, PHYSICS),
        (Act::DeleteBreastPhysics, PHYSICS),
        (Act::ButtPhysics, PHYSICS),
        (Act::SaveButtPhysics, PHYSICS),
        (Act::NewButtPhysics, PHYSICS),
        (Act::DeleteButtPhysics, PHYSICS),
        (Act::ObodyRandom, OBODY),
        (Act::ObodyClear, OBODY),
        (Act::ObodyWindow, OBODY),
        (Act::ObodyHold, OBODY),
        (Act::ObodyKey, OBODY),
        (Act::ObodyPad, OBODY),
        (Act::ObodyRange, OBODY),
        (Act::ObodyUse, POOL),
        (Act::ObodyUseAll, POOL),
        (Act::ObodyUseNone, POOL),
    ];
    // The physics are Lucia's, as their sliders.
    let acts = acts.into_iter().filter(|(a, _)| a.physics().is_none() || !slot.is_male());
    let mut all: Vec<_> = studio.chain(face).chain(acts.map(|(a, h)| (Row::Act(a), h))).collect();
    all.retain(|&(r, h)| is_offered(r, h));
    let order: HashMap<&str, usize> = TABS.iter().flat_map(|(_, h)| h.iter().copied()).zip(0..).collect();
    all.sort_by_key(|(_, h)| order.get(h).copied().unwrap_or(usize::MAX));
    all
}

fn tab_of(heading: &str) -> usize {
    TABS.iter().position(|(_, h)| h.contains(&heading)).unwrap_or(0)
}

/// A value on a slider. `base`: where the game has it.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Number {
    value: f32,
    min: f32,
    max: f32,
    base: f32,
}

impl Number {
    /// `(fine, normal, big)` steps, each a round number of about 1, 4 and 10 parts of a hundred.
    fn steps(&self) -> [f32; 3] {
        [0.01, 0.04, 0.10].map(|part| {
            let raw = (self.max - self.min) * part;
            let ten = 10f32.powf(raw.log10().floor());
            let lead = raw / ten;
            ten * if lead < 1.5 { 1.0 } else if lead < 3.5 { 2.0 } else if lead < 7.5 { 5.0 } else { 10.0 }
        })
    }
}

/// The sliders of a preset that are a plain number: the field, its range, and where the game has it.
fn field(row: WardrobeRowKind, d: &mut BodyPreset) -> Option<(&mut f32, f32, f32, f32)> {
    use WardrobeRowKind as W;
    let (b, x, l) = (&mut d.bones, &mut d.details, &mut d.lips);
    Some(match row {
        W::LipFullness => (&mut l.fullness, -1.0, 1.0, 0.0),
        W::LipUpper => (&mut l.upper_lip, -1.0, 1.0, 0.0),
        W::LipLower => (&mut l.lower_lip, -1.0, 1.0, 0.0),
        W::LipWidth => (&mut l.width, -1.0, 1.0, 0.0),
        W::LipCorners => (&mut l.corners, -1.0, 1.0, 0.0),
        W::PenisLength => (&mut b.penis_length, 0.45, 2.50, 1.0),
        W::PenisGirth => (&mut b.penis_girth, 0.50, 2.20, 1.0),
        W::PenisHead => (&mut b.penis_head, 0.60, 2.00, 1.0),
        W::ScrotumSize => (&mut b.scrotum_size, 0.50, 2.20, 1.0),
        W::BreastBone => (&mut b.breast_bone_scale, 0.60, 1.90, 1.0),
        W::ButtBone => (&mut b.butt_bone_scale, 0.60, 1.90, 1.0),
        W::WaistBone => (&mut b.waist_bone_scale, 0.65, 1.60, 1.0),
        W::ThighBone => (&mut b.thigh_bone_scale, 0.70, 1.75, 1.0),
        W::CalfBone => (&mut b.calf_bone_scale, 0.70, 1.75, 1.0),
        W::Cellulite => (&mut x.cellulite, 0.0, 1.0, 0.0),
        W::Stretchmarks => (&mut x.stretchmarks, 0.0, 1.0, 0.0),
        W::Tanlines => (&mut x.tanlines, 0.0, 1.0, 0.0),
        W::BodySweat => (&mut x.body_sweat, 0.0, 1.0, 0.0),
        W::BodyOil => (&mut x.body_oil, 0.0, 1.0, 0.0),
        W::FacepaintOpacity => (&mut x.facepaint_opacity, 0.0, 1.0, 0.0),
        _ => return None,
    })
}

/// The bounce settings belong to the character, not to a preset.
fn motion(row: WardrobeRowKind, c: &mut BodyPhysicsConfig) -> Option<(&mut f32, f32, f32)> {
    use WardrobeRowKind as W;
    Some(match row {
        W::BreastBounce => (&mut c.breast, 0.0, 2.0),
        W::ButtBounce => (&mut c.butt, 0.0, 2.0),
        W::BreastSoftness => (&mut c.softness, 0.0, 1.0),
        W::BreastSettling => (&mut c.settling, 0.0, 1.0),
        W::BreastWeight => (&mut c.breast_weight, jiggle::WEIGHT_RANGE.0, jiggle::WEIGHT_RANGE.1),
        W::CleavageBounce => (&mut c.cleavage_bounce, jiggle::TOPS_RANGE.0, jiggle::TOPS_RANGE.1),
        W::TopBounce => (&mut c.top_bounce, jiggle::TOPS_RANGE.0, jiggle::TOPS_RANGE.1),
        W::SoftTissue => (&mut c.soft_tissue, 0.0, 1.0),
        W::BreastSag => (&mut c.sag, jiggle::SAG_RANGE.0, jiggle::SAG_RANGE.1),
        W::BreastUp => (&mut c.swing_up, jiggle::SWING_RANGE.0, jiggle::SWING_RANGE.1),
        W::BreastDown => (&mut c.swing_down, jiggle::SWING_RANGE.0, jiggle::SWING_RANGE.1),
        W::BreastForward => (&mut c.swing_forward, jiggle::SWING_RANGE.0, jiggle::SWING_RANGE.1),
        W::BreastBack => (&mut c.swing_back, jiggle::SWING_RANGE.0, jiggle::SWING_RANGE.1),
        W::BreastLeftRight => (&mut c.swing_left_right, jiggle::SWING_RANGE.0, jiggle::SWING_RANGE.1),
        W::ButtSoftness => (&mut c.butt_softness, 0.0, 1.0),
        W::ButtSettling => (&mut c.butt_settling, 0.0, 1.0),
        W::ButtHeight => (&mut c.butt_height_mm, -25.0, 25.0),
        _ => return None,
    })
}

/// What the two ends of a slider are, where its name does not say which way is which.
fn ends(row: Row) -> &'static str {
    match row {
        Row::Studio(_, WardrobeRowKind::BreastSag) => "Firm|Saggy",
        Row::Studio(_, WardrobeRowKind::BreastWeight) => "Light|Heavy",
        Row::Studio(_, WardrobeRowKind::SoftTissue) => "Off|Soft",
        _ => "",
    }
}

fn number(row: Row, d: &mut BodyPreset) -> Option<Number> {
    match row {
        Row::Face(i) => {
            let c = &FACE_CONTROLS[i];
            Some(Number { value: face_shape::value(&d.face_shape, c), min: c.min, max: c.max, base: 0.0 })
        }
        Row::Studio(_, WardrobeRowKind::Morph(id, _)) => {
            let (min, max) = morph_bounds(id, d.uncapped);
            Some(Number { value: d.get_morph(id), min, max, base: 0.0 })
        }
        Row::Studio(_, k) => {
            if let Some((v, min, max, base)) = field(k, d) {
                return Some(Number { value: *v, min, max, base });
            }
            let base = motion(k, &mut BodyPhysicsConfig::default()).map(|(v, ..)| *v)?;
            motion(k, &mut jiggle::config()).map(|(v, min, max)| Number { value: *v, min, max, base })
        }
        Row::Act(_) => None,
    }
}

/// Puts a value into the draft, with what belongs to it (tan lines need an area, face paint a style).
fn put_number(row: Row, d: &mut BodyPreset, v: f32) {
    use WardrobeRowKind as W;
    match row {
        Row::Face(i) => face_shape::set_value(&mut d.face_shape, &FACE_CONTROLS[i], v),
        Row::Studio(_, W::Morph(id, _)) => d.set_morph(id, v),
        Row::Studio(_, k) => {
            if let Some((at, ..)) = field(k, d) {
                *at = v;
            }
            let x = &mut d.details;
            match k {
                W::Stretchmarks if v < 0.005 => x.stretchmarks_style = StretchmarksStyle::Off,
                W::Stretchmarks if x.stretchmarks_style == StretchmarksStyle::Off => {
                    x.stretchmarks_style = StretchmarksStyle::HipsThighs;
                }
                W::Tanlines if v < 0.005 => x.tanlines_style = TanlinesStyle::Off,
                W::Tanlines if x.tanlines_style == TanlinesStyle::Off => x.tanlines_style = TanlinesStyle::Bikini,
                W::FacepaintOpacity if v > 0.0 && x.facepaint_style == FacepaintStyle::Off => {
                    x.facepaint_style = FacepaintStyle::FullFaceLipSafe;
                }
                _ => {}
            }
        }
        Row::Act(_) => {}
    }
}

/// What a character swap row takes from the chosen one.
fn channel_of(kind: WardrobeRowKind) -> Option<MixChannel> {
    use WardrobeRowKind as W;
    match kind {
        W::CharFace => Some(MixChannel::Face),
        W::CharHair => Some(MixChannel::Hair),
        W::CharBody => Some(MixChannel::Body),
        _ => None,
    }
}

/// Whether the choices of a row get pictures. Not for what only shows without clothes, and not for what no picture shows.
fn has_pictures(kind: WardrobeRowKind) -> bool {
    use GroomCategory as G;
    use WardrobeRowKind as W;
    match kind {
        W::PresetCycle | W::FacePresetCycle | W::CharFace | W::CharHair | W::CharBody | W::HeadEthnicity
        | W::BodySkinShade | W::EyeColor | W::EyebrowColor | W::LipPreset | W::FacepaintStyle | W::FacepaintColor
        | W::FacepaintFinish => true,
        W::Groom(cat) => !matches!(
            cat,
            G::ChestHair | G::LegHair | G::FullBodyHair | G::Toenails | G::TattooChest | G::TattooBack
                | G::TattooLeftLeg | G::TattooRightLeg
        ),
        _ => false,
    }
}

/// A list to choose from: what is worn now, and the choices with the number that [`choose`] takes.
fn choices(kind: WardrobeRowKind, slot: CharacterSlot, d: &BodyPreset) -> Option<(usize, Vec<(usize, String)>)> {
    use WardrobeRowKind as W;
    macro_rules! all {
        ($t:ty, $now:expr) => {
            all!($t, $now, |v: &$t| v.label())
        };
        ($t:ty, $now:expr, $name:expr) => {{
            let at = <$t>::ALL.iter().position(|v| *v == $now).unwrap_or(0);
            (at, <$t>::ALL.iter().map(|v| $name(v).to_owned()).enumerate().collect())
        }};
    }
    let x = &d.details;
    let named = |list: Vec<(String, String)>, now: &str| {
        let at = list.iter().position(|(s, _)| s == now).unwrap_or(0);
        (at, list.into_iter().map(|(_, n)| n).enumerate().collect::<Vec<_>>())
    };
    let session = |get: fn(&SessionState) -> &Option<String>| {
        SESSION.lock().ok().and_then(|s| get(&s).clone()).unwrap_or_default()
    };
    Some(match kind {
        W::PresetCycle => {
            let mut list = state::preset_list_for_slot(slot);
            let places = Place::ALL.map(|p| (p, p.slug(slot)));
            for (slug, name) in &mut list {
                let in_use: Vec<_> = places.iter().filter(|(_, s)| !s.is_empty() && s == slug).map(|(p, _)| *p).collect();
                if !in_use.is_empty() {
                    let _ = write!(name, " ({})", listed(&in_use));
                }
            }
            named(list, &session(|s| &s.selected_slug))
        }
        W::FacePresetCycle => named(state::face_preset_list_for_slot(slot), &session(|s| &s.selected_face_slug)),
        W::Groom(cat) => {
            let (at, names) = hair_makeup::choices(cat);
            (at, names.into_iter().enumerate().collect())
        }
        W::CharFace => char_mix::choices(slot, MixChannel::Face),
        W::CharHair => char_mix::choices(slot, MixChannel::Hair),
        W::CharBody => char_mix::choices(slot, MixChannel::Body),
        W::WorkoutMuscular | W::WorkoutFat | W::WorkoutBoth => {
            named(state::preset_list_for_slot(workout_lead(slot)), &Place::of(kind)?.slug(slot))
        }
        W::HeadEthnicity => all!(HeadEthnicity, x.head_ethnicity),
        W::BodySkinShade => all!(BodySkinShade, x.body_skin_shade),
        W::EyeColor => all!(EyeColor, x.eye_color),
        W::EyebrowColor => all!(HairColorChoice, x.eyebrow_color),
        W::LipPreset => all!(LipShapePreset, d.lips.preset),
        W::NormalTier => all!(NormalTier, d.normal_tier),
        W::SkinMapMuscle(_) | W::SkinMapFat(_) => {
            let at = stage_map(&mut state::workout(workout_lead(slot)), kind)?.to_index();
            (at, NormalTier::ALL.map(stage_map_name).map(str::to_owned).into_iter().enumerate().collect())
        }
        W::StretchmarksStyle => all!(StretchmarksStyle, x.stretchmarks_style),
        W::TanlinesStyle => {
            all!(TanlinesStyle, x.tanlines_style, |v: &TanlinesStyle| v.label_for_gender(slot.is_male()))
        }
        W::FacepaintStyle => all!(FacepaintStyle, x.facepaint_style),
        W::FacepaintColor => all!(FacepaintColor, x.facepaint_color),
        W::FacepaintFinish => all!(FacepaintFinish, x.facepaint_finish),
        W::PubicHairStyle => all!(PubicHairStyle, x.pubic_hair_style),
        W::PubicHairColor => all!(HairColorChoice, x.pubic_hair_color),
        W::ArmpitHairStyle => all!(ArmpitHairStyle, x.armpit_hair_style),
        W::ArmpitHairColor => all!(HairColorChoice, x.armpit_hair_color),
        _ => return None,
    })
}

/// Puts a body preset on the character to look at and edit. The lead's own bodies stay what they are.
fn open_preset(slot: CharacterSlot, slug: &str) {
    let Some(mut draft) = draft_of(slot) else { return };
    if slug.is_empty() {
        draft.clear_body_to_stock();
        draft.name = "Vanilla Stock".to_owned();
    } else if let Some(p) = state::load_preset_by_slug(slug) {
        draft.apply_body_only_from(&p);
    } else {
        return;
    }
    if let Ok(mut s) = SESSION.lock() {
        // An old preset with the face in it and no face preset yet: the face on now is kept, as in the wardrobe.
        if s.selected_face_slug.as_deref().unwrap_or("").is_empty() && draft.has_any_face_data() {
            s.modified_face_sliders = true;
        }
        s.selected_slug = Some(slug.to_owned());
        s.modified_sliders = false;
        s.dirty_session = s.modified_face_sliders;
        s.pending_delete_slug = None;
    }
    sync_preset_cycle_idx(slot, slug);
    state::set_ingame_draft(Some((slot, draft)));
    body_details::update_desired_details();
}

/// A name for a changed preset that must not go into the file it came from.
fn copy_name(slot: CharacterSlot, open: &str, name: &str, place: Option<Place>) -> String {
    let what = match place {
        None | Some(Place::Default) => "Custom",
        Some(Place::Both) => "Muscular Fat",
        Some(p) => p.name(),
    };
    let base = if open.is_empty() { slot.display_name() } else { name };
    let base = ["Custom", "Muscular Fat", "Muscular", "Fat"].iter().find_map(|e| base.strip_suffix(e)?.strip_suffix(' ')).unwrap_or(base);
    // The longest name a preset can have is 32. Whole words, if there is more than one.
    let mut fits: String = base.chars().take(31 - what.len()).collect();
    if fits.len() < base.len()
        && let Some(at) = fits.rfind(' ')
    {
        fits.truncate(at);
    }
    state::free_preset_name(&format!("{} {what}", fits.trim()))
}

/// Where a changed body goes when it is saved, for `place` or for none.
struct Target {
    slug: String,
    changed: bool,
    /// The places the open preset stands in.
    places: Vec<Place>,
    /// `None`: into the open preset itself.
    copy: Option<String>,
}

fn target(slot: CharacterSlot, d: &BodyPreset, place: Option<Place>) -> Target {
    let (_, slug, changed) = Marks::take().preset;
    let slug = slug.unwrap_or_default();
    let places = Place::having(slot, &slug);
    let changed = changed && !(slug.is_empty() && d.is_body_vanilla_passthrough());
    // Used for one place, it must not change under another one.
    let own = !state::is_starter_slug(&slug)
        && state::load_preset_by_slug(&slug).is_some()
        && place.is_none_or(|p| places.iter().all(|q| *q == p));
    let copy = (!own).then(|| copy_name(slot, &slug, &d.name, place));
    Target { slug, changed, places, copy }
}

/// Saves the open body preset if it was changed, and puts it in `place` if there is one. The answer is a line for the player.
fn save_body(slot: CharacterSlot, place: Option<Place>) -> Result<String, String> {
    let mut draft = draft_of(slot).ok_or("There is no body to save.")?;
    let to = target(slot, &draft, place);
    let (before, mut slug) = (draft.name.clone(), to.slug.clone());
    let mut places = to.places.clone();
    if to.changed {
        match &to.copy {
            None => state::overwrite_custom_preset(&slug, &body_only(slot, &draft))?,
            Some(name) => {
                (slug, draft.name) = state::save_named_new_preset(slot, name, &body_only(slot, &draft), false)?;
                if place.is_none() {
                    // The preset it came from can not be changed, so the copy stands in for it.
                    places.iter().for_each(|p| p.put(slot, &slug));
                } else {
                    places.clear();
                }
            }
        }
        opened(slot, &slug);
        tracing::info!("vi_body [race menu]: body saved as {slug:?}, for {place:?}");
    }
    if let Some(p) = place {
        p.put(slot, &slug);
        places = vec![p];
    }
    let name = draft.name.clone();
    state::set_ingame_draft(Some((slot, draft)));
    let mut said = match (to.changed, &to.copy) {
        (false, _) => String::new(),
        (true, None) => format!("Saved: {name}."),
        (true, Some(_)) => format!("Saved as {name}. {before} stays as it was."),
    };
    if !places.is_empty() {
        let who = if said.is_empty() { name.as_str() } else { "It" };
        let which = if ALONE { String::new() } else { format!("{} ", listed(&places)) };
        said = format!("{said} {who} is {}'s {which}body now.", slot.display_name()).trim_start().to_owned();
        if places.iter().all(|p| *p != Place::Default) && !state::workout(workout_lead(slot)).enabled {
            said.push_str(" Switch Workout Body on in the Workout tab to see it in the game.");
        }
    }
    Ok(said)
}

/// Without the face: a body preset never changes that.
fn body_only(slot: CharacterSlot, draft: &BodyPreset) -> BodyPreset {
    let mut body = draft.clone();
    body.clear_face_to_stock();
    body.gender = if slot.is_male() { BodyGender::Male } else { BodyGender::Female };
    body
}

/// The session's marks after `slug` was written.
fn opened(slot: CharacterSlot, slug: &str) {
    if let Ok(mut s) = SESSION.lock() {
        s.selected_slug = Some(slug.to_owned());
        s.modified_sliders = false;
        s.dirty_session = s.modified_face_sliders;
        s.pending_delete_slug = None;
    }
    sync_preset_cycle_idx(slot, slug);
}

fn choose(row: Row, to: usize, slot: CharacterSlot, now: u64) {
    use WardrobeRowKind as W;
    let Row::Studio(i, kind) = row else { return };
    let mark_face = || {
        if let Ok(mut s) = SESSION.lock() {
            s.modified_face_sliders = true;
            s.dirty_session = true;
        }
    };
    let Some(draft) = draft_of(slot) else { return };
    let Some((at, list)) = choices(kind, slot, &draft) else { return };
    if !list.iter().any(|(n, _)| *n == to) {
        return;
    }
    match kind {
        W::PresetCycle => {
            if let Some((slug, _)) = state::preset_list_for_slot(slot).get(to) {
                open_preset(slot, slug);
            }
        }
        W::FacePresetCycle => {
            let before = (to + list.len() - 1) % list.len();
            if let Ok(mut s) = SESSION.lock() {
                s.face_preset_cycle_idx = before;
            }
            step_row(i, 1.0, false, now);
        }
        W::CharFace | W::CharHair | W::CharBody => {
            let ch = match kind {
                W::CharFace => MixChannel::Face,
                W::CharHair => MixChannel::Hair,
                _ => MixChannel::Body,
            };
            char_mix::choose(slot, ch, to, now);
            mark_face();
        }
        W::WorkoutMuscular | W::WorkoutFat | W::WorkoutBoth => {
            if let (Some(place), Some((new, _))) =
                (Place::of(kind), state::preset_list_for_slot(workout_lead(slot)).get(to))
            {
                place.put(slot, new);
            }
        }
        // The body hair rows also set a mark in the draft, so they go there in steps, like the short lists.
        W::Groom(cat) if !matches!(cat, GroomCategory::ChestHair | GroomCategory::LegHair | GroomCategory::FullBodyHair) =>
        {
            hair_makeup::choose(cat, to, now);
            if is_face_groom_category(cat) {
                mark_face();
            }
        }
        _ => {
            for _ in 0..(to + list.len() - at) % list.len() {
                step_row(i, 1.0, false, now);
            }
        }
    }
}

fn draft_of(slot: CharacterSlot) -> Option<BodyPreset> {
    state::get_ingame_draft().filter(|(s, _)| *s == slot).map(|(_, d)| d)
}

/// What the wardrobe's session remembers about the presets.
#[derive(Clone, PartialEq, Debug)]
struct Marks {
    preset: (usize, Option<String>, bool),
    face: (usize, Option<String>, Option<String>, bool),
}

impl Marks {
    fn take() -> Self {
        let s = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        Self {
            preset: (s.preset_cycle_idx, s.selected_slug.clone(), s.modified_sliders),
            face: (
                s.face_preset_cycle_idx,
                s.selected_face_slug.clone(),
                s.selected_face_name.clone(),
                s.modified_face_sliders,
            ),
        }
    }

    fn put(&self) {
        let mut s = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        (s.preset_cycle_idx, s.selected_slug, s.modified_sliders) = self.preset.clone();
        (s.face_preset_cycle_idx, s.selected_face_slug, s.selected_face_name, s.modified_face_sliders) =
            self.face.clone();
        s.dirty_session = s.modified_sliders || s.modified_face_sliders;
        s.pending_delete_slug = None;
        s.pending_delete_face_slug = None;
    }
}

/// Everything the menu can change, at one moment.
#[derive(Clone, PartialEq, Debug)]
struct Shot {
    draft: BodyPreset,
    marks: Marks,
    /// The body preset that is worn; the one in `marks` is the one that is open.
    worn: String,
    picks: HashMap<GroomCategory, (u32, u32)>,
    mix: (Option<String>, Option<String>, Option<String>),
    motion: BodyPhysicsConfig,
    workout: WorkoutConfig,
}

impl Shot {
    fn take(slot: CharacterSlot) -> Option<Self> {
        Some(Self {
            draft: draft_of(slot)?,
            marks: Marks::take(),
            worn: state::assigned_slug(slot),
            picks: hair_makeup::picks(),
            mix: char_mix::persisted_mix_hex_strings(slot),
            motion: jiggle::config(),
            workout: state::workout(workout_lead(slot)),
        })
    }

    /// Brings the character back to this moment. `start`: what was worn when the menu opened.
    fn restore(&self, slot: CharacterSlot, start: &HashMap<GroomCategory, (u32, u32)>, now: u64) {
        let Some(is) = Self::take(slot) else { return };
        self.marks.put();
        state::set_ingame_draft(Some((slot, self.draft.clone())));
        if self.worn != is.worn {
            state::assign_preset_slug(slot, self.worn.clone());
        }
        if self.marks.face.1 != is.marks.face.1 {
            state::assign_face_preset_slug(slot, self.marks.face.1.clone().unwrap_or_default());
        }
        hair_makeup::restore_picks(&is.picks, &self.picks, start, now);
        // After the hair: choosing a hairstyle takes the hair of a swapped character off.
        let (face, hair, body) = &self.mix;
        char_mix::queue_apply_preset_mix(slot, face.as_deref(), hair.as_deref(), body.as_deref(), now);
        if self.motion != is.motion {
            state::set_body_physics(self.motion);
        }
        if self.workout != is.workout {
            state::set_workout(workout_lead(slot), self.workout.clone());
        }
        body_details::update_desired_details();
        refresh_all_labels(now);
    }
}

/// The hairstyles another mod lets the mirror offer (hair growth: what her hair is long enough for). `None`: the game's.
static MIRROR_HAIR: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

/// Whether the game's own mirror is up.
fn at_mirror() -> bool {
    !ALONE && hair_makeup::is_mirror_catalog(active_shop_catalog())
}

/// Whether the mirror offers this piece. Nothing is left out while its list is not known.
fn mirror_offers(cat: GroomCategory, piece: &(u32, u32, Vec<(u32, u32, u32)>)) -> bool {
    let item = piece.0;
    if cat == GroomCategory::Hairstyle
        && let Some(only) = MIRROR_HAIR.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
    {
        // A mod names the hair pieces; a salon's set carries them among its own.
        return item == 0 || only.contains(&item) || piece.2.iter().any(|p| only.contains(&p.0));
    }
    item == 0 || hair_makeup::mirror_items().is_none_or(|s| s.contains(&item))
}

/// The rows of the mirror: hair and makeup that it has something for.
fn mirror_row(row: Row, heading: &str) -> bool {
    let Row::Studio(_, WardrobeRowKind::Groom(cat)) = row else { return false };
    matches!(TABS[tab_of(heading)].0, "Hair" | "Makeup")
        && hair_makeup::pieces(cat).iter().any(|p| p.0 != 0 && mirror_offers(cat, p))
}

struct Menu {
    /// Open over the game's mirror page, with its camera, for hair and makeup only.
    mirror: bool,
    slot: CharacterSlot,
    ped: usize,
    handle: u32,
    /// Since when the ped seems to be another character.
    other_since: Option<u64>,
    /// The menu took the clothes off, so it puts them on again when it closes.
    bared: bool,
    /// The woman in front of the character when the menu opened.
    her: Option<TargetedPed>,
    tab: usize,
    search: String,
    focus: Option<Row>,
    /// Since the menu opened, or since the last save: what "changed" and "discard" mean.
    saved: Shot,
    /// What was worn when the menu opened.
    start: HashMap<GroomCategory, (u32, u32)>,
    undo: Vec<(String, Shot)>,
    redo: Vec<(String, Shot)>,
    last_edit: Option<(String, u64)>,
    /// While pictures are made: how the character was before, and the choice that is tried on.
    trying: Option<(Shot, usize, Option<MixChannel>)>,
    silent: u32,
    /// The physics when a list of their presets was opened, and the names in it.
    physics: Option<(BodyPhysicsConfig, Vec<String>)>,
}

/// On the way from one menu to the other.
#[derive(Clone, Copy)]
enum Switch {
    ToWardrobe { since: u64, ped: usize, handle: u32 },
    /// `shop_at`: when a wardrobe or shop was last on screen, at first the wardrobe that closes with the outfit menu.
    ToRace { since: u64, shop_at: Option<u64> },
}

/// How long the clothes, or the wardrobe that closes, may take.
const SWITCH_MS: u64 = 5_000;
/// The wardrobe can look closed for a moment while it is not.
const SHOP_GONE_MS: u64 = 1_000;

enum Next {
    Wardrobe(Box<outfit_menu::Menu>),
    Race(Box<Menu>),
}

impl Switch {
    /// `None`: not yet.
    fn go(&mut self, in_wardrobe: bool, now: u64) -> Option<Result<Next, &'static str>> {
        match self {
            Self::ToWardrobe { since, ped, handle } => match obody_naked::toggle_label(*ped, *handle) {
                "OFF" => Some(outfit_menu::Menu::open(in_wardrobe, true, now).map(|m| Next::Wardrobe(Box::new(m)))),
                _ if now.saturating_sub(*since) < SWITCH_MS => None,
                _ => Some(Err("Closed and saved: the clothes did not go on again.")),
            },
            Self::ToRace { .. } => {
                let is_shop = in_shop_menu(in_wardrobe, active_shop_catalog());
                self.shop_is_gone(is_shop, now).then(|| Menu::open(in_wardrobe, now).map(|m| Next::Race(Box::new(m))))
            }
        }
    }

    /// Whether the race menu can open, or has waited long enough to say why not.
    fn shop_is_gone(&mut self, is_shop: bool, now: u64) -> bool {
        let Self::ToRace { since, shop_at } = self else { return false };
        if is_shop {
            *shop_at = Some(now);
        }
        shop_at.is_none_or(|at| now.saturating_sub(at) >= SHOP_GONE_MS) || now.saturating_sub(*since) >= SWITCH_MS
    }
}

#[derive(Default)]
struct Wire {
    commands: VecDeque<String>,
    /// The state, the open list and where the body is, each with the number of its last change.
    out: [(u32, String); 3],
    notice: (u32, String),
    menu: Option<Menu>,
    /// The outfit menu. It goes over the same lines, and only one of the two is open.
    outfit: Option<Box<outfit_menu::Menu>>,
    /// From this menu to the outfit menu, which waits for the clothes that this one took off.
    switching: Option<Switch>,
    /// Whether the outfit menu can open now, as last sent.
    wardrobe: bool,
    /// Whether the game's mirror was up at the last tick.
    mirror: bool,
    next_read: u64,
}

static WIRE: Mutex<Option<Wire>> = Mutex::new(None);
static OPEN: AtomicBool = AtomicBool::new(false);

fn wire() -> MutexGuard<'static, Option<Wire>> {
    WIRE.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn is_open() -> bool {
    OPEN.load(Ordering::Acquire)
}

/// RaceMenu shows its tattoo page.
pub(crate) fn on_tattoos() -> bool {
    wire().as_ref().and_then(|w| w.menu.as_ref()).is_some_and(|m| TABS[m.tab].0 == "Tattoos")
}

/// The slider of a row and the values it has in this preset and these settings.
pub(super) struct Slider {
    pub(super) value: f32,
    pub(super) min: f32,
    pub(super) max: f32,
    pub(super) steps: [f32; 3],
    pub(super) ends: &'static str,
}

pub(super) fn slider(kind: WardrobeRowKind, d: &mut BodyPreset) -> Option<Slider> {
    let row = Row::Studio(0, kind);
    number(row, d).map(|n| Slider { value: n.value, min: n.min, max: n.max, steps: n.steps(), ends: ends(row) })
}

/// Script thread, every tick. `true`: the menu is open and the wardrobe has nothing to do.
pub(super) fn tick(now: u64, in_wardrobe: bool) -> bool {
    let (commands, mut menu, mut outfit, mut switching, mut notice, next_read) = {
        let mut guard = wire();
        let Some(w) = guard.as_mut() else { return false };
        let wardrobe = outfit_menu::can_open(now, in_wardrobe);
        let mirror = at_mirror();
        let seen = std::mem::replace(&mut w.mirror, mirror);
        if w.menu.is_none() && w.outfit.is_none() && w.switching.is_none() && w.commands.is_empty() && w.wardrobe == wardrobe && seen == mirror
        {
            return false;
        }
        w.wardrobe = wardrobe;
        (std::mem::take(&mut w.commands), w.menu.take(), w.outfit.take(), w.switching.take(), w.notice.clone(), w.next_read)
    };
    let busy = !commands.is_empty();
    // The game's page stays open below the mirror's menu and must not react to the player.
    #[cfg(not(feature = "standalone"))]
    if menu.as_ref().is_some_and(|m| m.mirror) && at_mirror() {
        super::outfit_trunk::cover(true);
    }
    let mut list = None;
    let mut say = |text: String| {
        notice = (notice.0 + 1, text);
    };
    if let Some(m) = &mut menu {
        m.silent = if busy { 0 } else { m.silent + 1 };
        if let Some(why) = m.must_close(in_wardrobe) {
            tracing::info!("vi_body [race menu]: closed, {why}");
            menu.take().map(|m| m.close(false, now));
            say(format!("Closed and saved: {why}"));
        } else if m.is_other_self(now)
            && let Some(old) = menu.take()
        {
            // The same person with the body of another character, whom the game now takes for that one.
            match old.go_on_as_other(in_wardrobe, now) {
                Ok(m) => menu = Some(m),
                Err(why) => say(format!("Closed and saved: {why}")),
            }
        }
    }
    for line in commands {
        let mut part = line.split('\t');
        let verb = part.next().unwrap_or_default();
        let (a, b, c) = (part.next().unwrap_or(""), part.next().unwrap_or(""), part.next().unwrap_or(""));
        if let Some(o) = &mut outfit {
            match verb {
                "open" => {}
                "close" => o.close(a == "discard", now),
                _ => {
                    if let Some(text) = o.run(verb, a, b, c, &mut list, now) {
                        say(text);
                    }
                }
            }
            continue;
        }
        if switching.is_some() {
            if verb == "close" {
                switching = None;
            }
            continue;
        }
        match (verb, &mut menu) {
            ("allow" | "allow_more", _) => {
                let ids = a.split(',').filter_map(|h| u32::from_str_radix(h, 16).ok());
                let mut only = MIRROR_HAIR.lock().unwrap_or_else(|e| e.into_inner());
                if verb == "allow" {
                    *only = (!a.is_empty()).then(|| ids.collect());
                } else if let Some(set) = only.as_mut() {
                    set.extend(ids);
                }
                tracing::info!("vi_body [mirror]: hairstyles allowed by a mod: {:?}", only.as_ref().map(HashSet::len));
            }
            ("wardrobe", Some(_)) if ALONE => say("There is no outfit menu without the body mod.".to_owned()),
            ("wardrobe", Some(m)) => {
                // What was already off when this menu opened stays off, and the clothes could not be told then.
                if !m.bared && matches!(obody_naked::toggle_label(m.ped, m.handle), "ON" | "Preparing...") {
                    say("Put the clothes on first.".to_owned());
                } else if let Some(m) = menu.take() {
                    switching = Some(Switch::ToWardrobe { since: now, ped: m.ped, handle: m.handle });
                    tracing::info!("vi_body [race menu]: on to the outfit menu");
                    m.close(false, now);
                }
            }
            // At the wardrobe RaceMenu's own key asks for this menu too: RaceMenu cannot open there.
            ("open", None) if a == "outfit" || in_wardrobe => match outfit_menu::Menu::open(in_wardrobe, false, now) {
                Ok(m) => outfit = Some(Box::new(m)),
                Err(why) => say(why.to_owned()),
            },
            ("open", None) => match Menu::open(in_wardrobe, now) {
                Ok(m) => menu = Some(m),
                Err(why) => say(why.to_owned()),
            },
            ("close", Some(_)) => {
                if let Some(m) = menu.take() {
                    // Closing the mirror's menu leaves the mirror, as its own back button does. "game": stay, on the game's page.
                    let leave = m.mirror && a != "game" && at_mirror();
                    m.close(a == "discard", now);
                    #[cfg(not(feature = "standalone"))]
                    {
                        super::outfit_trunk::cover(false);
                        if leave {
                            super::outfit_trunk::leave_shop_page();
                        }
                    }
                }
            }
            (_, Some(m)) => {
                if let Some(text) = m.run(verb, a, b, c, &mut list, now) {
                    say(text);
                }
            }
            _ => {}
        }
    }
    let mut switched = false;
    if let Some(end) = switching.as_mut().and_then(|s| s.go(in_wardrobe, now)) {
        (switching, switched) = (None, true);
        match end {
            Ok(Next::Wardrobe(m)) => outfit = Some(m),
            Ok(Next::Race(m)) => menu = Some(*m),
            Err(why) => say(why.to_owned()),
        }
    }
    if let Some(o) = &mut outfit {
        if let Some(text) = o.tick(in_wardrobe, busy, now) {
            notice = (notice.0 + 1, text);
        }
        if o.is_finished() {
            if o.goes_to_race() {
                switching = Some(Switch::ToRace { since: now, shop_at: (!o.is_away()).then_some(now) });
            }
            outfit = None;
        }
    }
    // The race menu has the whole mod to itself. Below the outfit menu the wardrobe goes on.
    let open = menu.is_some();
    if let Some(said) = menu.as_ref().and_then(|m| m.live(now)) {
        notice = (notice.0 + 1, said);
    }
    OPEN.store(open || outfit.is_some() || switching.is_some(), Ordering::Release);
    let none = !open && outfit.is_none() && switching.is_none();
    let wardrobe = none && outfit_menu::can_open(now, in_wardrobe);
    // On the way from one menu to the other the script hears nothing, so what it shows stays.
    let text = (switching.is_none() && (busy || none || switched || now >= next_read)).then(|| write_state(menu.as_ref(), outfit.as_deref(), wardrobe, &notice));
    let look = match &outfit {
        Some(o) => write_look(o.shown_ped()).map(|t| t + &o.shown_line()),
        None => menu.as_ref().and_then(Menu::write_look),
    };

    let mut guard = wire();
    let w = guard.get_or_insert_default();
    w.menu = menu;
    w.outfit = outfit;
    w.switching = switching;
    w.notice = notice;
    // A list that was asked for is always sent, also when it is the same again.
    for (out, (new, always)) in w.out.iter_mut().zip([(&text, false), (&list, true), (&look, false)]) {
        if let Some(new) = new
            && (always || *new != out.1)
        {
            *out = (out.0.wrapping_add(1).max(1), new.clone());
        }
    }
    if text.is_some() {
        let trying = w.menu.as_ref().is_some_and(|m| m.trying.is_some());
        w.next_read = now + if trying { REREAD_TRYING_MS } else { REREAD_MS };
    }
    open
}

/// Whether a wardrobe or shop menu is on screen now. `open_shop` is `active_shop_catalog()`: the game also reads a
/// shop's list with no menu open, and `LAST_CATALOG` keeps that until another list is read.
const fn in_shop_menu(in_wardrobe: bool, open_shop: u32) -> bool {
    in_wardrobe || open_shop != 0
}

impl Menu {
    fn open(in_wardrobe: bool, now: u64) -> Result<Self, &'static str> {
        let list = LAST_CATALOG.load(Ordering::Acquire);
        let mirror = !in_wardrobe && at_mirror();
        if !mirror && in_shop_menu(in_wardrobe, active_shop_catalog()) {
            tracing::info!("vi_body [race menu]: not opened, wardrobe={in_wardrobe}, shop list {list:#010x} is on screen");
            return Err("Leave the wardrobe or shop first.");
        }
        if is_non_wardrobe_catalog_active(list) {
            tracing::info!("vi_body [race menu]: shop list {list:#010x} was read, but no shop menu is open");
        }
        if obody_ui::is_open() {
            return Err("Close the body window first.");
        }
        if !state::is_enabled() {
            return Err(if ALONE { "RaceMenu is switched off in assignments.json." } else { "VI Body is switched off in the mod settings." });
        }
        let ped = rva::local_player_ped().filter(|&p| !rva::is_ped_dead_or_dying(p));
        let Some((ped, slot)) = ped.and_then(|p| rva::identify_ped(p).map(|s| (p, s))) else {
            return Err("Only for Lucia and Jason, once the game has loaded.");
        };
        let handle = obody_target::target_local_player().map_or(0, |t| t.handle);
        // Now, while the camera is still the player's.
        let her = if ALONE { None } else { obody_target::find_stared_female_npc(state::obody_config().max_target_dist_m) };
        let draft = {
            let mut s = SESSION.lock().unwrap_or_else(|e| e.into_inner());
            start_session(&mut s, slot)
        };
        state::set_ingame_draft(Some((slot, draft)));
        hair_makeup::on_enter_body_tab(slot);
        char_mix::begin_session(slot, ped);
        refresh_all_labels(now);
        let saved = Shot::take(slot).ok_or("The body could not be read.")?;
        tracing::info!("vi_body [race menu]: opened for {}", slot.display_name());
        if mirror {
            let offered = hair_makeup::mirror_items().map_or(0, |s| s.len());
            tracing::info!("vi_body [mirror]: menu open over list {list:#010x}, the mirror sells {offered} pieces");
        }
        Ok(Self {
            mirror,
            slot,
            ped,
            handle,
            other_since: None,
            bared: false,
            her,
            tab: if mirror { tab_of("Hair") } else { 0 },
            search: String::new(),
            focus: None,
            start: saved.picks.clone(),
            saved,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            trying: None,
            silent: 0,
            physics: None,
        })
    }

    /// The tabs that are shown, as places in [`TABS`].
    fn tabs(&self) -> Vec<usize> {
        if self.mirror { vec![tab_of("Hair"), tab_of("Makeup")] } else { (0..TABS.len()).collect() }
    }

    fn must_close(&self, in_wardrobe: bool) -> Option<&'static str> {
        if self.mirror && !at_mirror() {
            Some("the mirror was left")
        } else if !self.mirror && in_shop_menu(in_wardrobe, active_shop_catalog()) {
            Some("a wardrobe or shop was opened")
        } else if rva::local_player_ped() != Some(self.ped) || !rva::is_ped_handle_live(self.ped, self.handle) {
            Some("the character changed")
        } else if rva::is_ped_dead_or_dying(self.ped) {
            Some("the character is down")
        } else if self.silent > SILENT_TICKS {
            Some("the menu's script stopped")
        } else {
            None
        }
    }

    /// Whether the same ped has become another character for good. While a swapped body streams in, it can look so.
    fn is_other_self(&mut self, now: u64) -> bool {
        if rva::identify_ped(self.ped) == Some(self.slot) {
            self.other_since = None;
            return false;
        }
        now.saturating_sub(*self.other_since.get_or_insert(now)) >= OTHER_SELF_MS
    }

    /// Saves, and opens again for who the ped is now, at the same place.
    fn go_on_as_other(mut self, in_wardrobe: bool, now: u64) -> Result<Self, &'static str> {
        let (tab, search, bared, her) =
            (self.tab, std::mem::take(&mut self.search), std::mem::take(&mut self.bared), self.her.take());
        tracing::info!("vi_body [race menu]: {} is another character now, going on", self.slot.display_name());
        self.close(false, now);
        Self::open(in_wardrobe, now).map(|m| Self { tab, search, bared, her, ..m })
    }

    fn close(mut self, discard: bool, now: u64) {
        self.end_trying(now);
        obody_ui::hold_still(0);
        if self.bared && matches!(obody_naked::toggle_label(self.ped, self.handle), "ON" | "Preparing...") {
            let _ = obody_naked::toggle_naked_for_ped(self.ped, self.handle, Some(self.slot), now);
        }
        if discard {
            self.saved.restore(self.slot, &self.start, now);
        }
        char_mix::end_session(self.slot);
        let marks = Marks::take();
        if marks.preset.2
            && let Err(e) = save_body(self.slot, None)
        {
            tracing::warn!("vi_body [race menu]: the body was not saved: {e}");
        }
        if marks.face.3 {
            commit_current_face_draft(now, false);
        }
        face_lips::clear_grills_preview_immediate();
        bones::clear_armpit_preview_immediate();
        state::set_ingame_draft(None);
        refresh_all_labels(now);
        tracing::info!("vi_body [race menu]: closed, discard={discard}");
    }

    /// Puts one choice on for its picture, or a hairstyle (`show`) to look at. Nothing of it can be undone or is kept, see
    /// [`Self::end_trying`].
    fn try_on(&mut self, row: Row, to: usize, show: bool, now: u64) -> Option<String> {
        let Row::Studio(_, kind) = row else { return None };
        let hair = matches!(kind, WardrobeRowKind::Groom(GroomCategory::Hairstyle));
        if !has_pictures(kind) || (show && !hair) {
            return None;
        }
        if !show && obody_naked::toggle_label(self.ped, self.handle) != "OFF" {
            return Some("Put the clothes on first.".to_owned());
        }
        let before = match self.trying.take() {
            Some((before, ..)) => before,
            None => Shot::take(self.slot)?,
        };
        self.trying = Some((before, to, channel_of(kind)));
        if hair {
            hair_makeup::show_hair(self.ped, to);
        }
        choose(row, to, self.slot, now);
        None
    }

    /// The character is again as before the pictures.
    fn end_trying(&mut self, now: u64) {
        if let Some((before, ..)) = self.trying.take() {
            before.restore(self.slot, &self.start, now);
            hair_makeup::hair_as_before(now);
        }
    }

    /// Every tick while it is open: a swapped character streams in, and mouth or arms open for what is looked at.
    /// Returns what to tell about it.
    fn live(&self, now: u64) -> Option<String> {
        let mut said = None;
        if char_mix::tick_pending_live_apply(self.ped, now) {
            refresh_all_labels(now);
            if self.trying.is_none() {
                said = char_mix::failed_name(self.slot).map(|name| format!("{name} does not fit."));
            }
        }
        use WardrobeRowKind as W;
        let row = match self.focus {
            Some(Row::Studio(_, k)) => Some(k),
            _ => None,
        };
        let channel = row.and_then(channel_of);
        if channel.is_some() {
            char_mix::tick_prefetch(self.slot, channel, now);
        }
        let teeth = matches!(self.focus, Some(Row::Face(i)) if FACE_CONTROLS[i].id.starts_with("teeth"));
        let teeth = teeth || row == Some(W::Groom(GroomCategory::TeethGrills));
        let arms = matches!(row, Some(W::ArmpitHairStyle | W::ArmpitHairColor));
        let bones_for = |on: bool| if on { rva::entity_skeleton(self.ped).into_iter().collect() } else { Vec::new() };
        face_lips::set_grills_preview(teeth, &bones_for(teeth), now);
        bones::set_armpit_preview(arms, &bones_for(arms), now);
        // Companions of the story have scripts that do not stand being held, see the body window.
        obody_ui::hold_still(self.seen_her().filter(|h| h.story_slot.is_none()).map_or(0, |h| h.ped));
        said
    }

    /// The woman in front, while she is there.
    fn her(&self) -> Option<&TargetedPed> {
        self.her.as_ref().filter(|h| rva::is_ped_handle_live(h.ped, h.handle) && !rva::is_ped_dead_or_dying(h.ped))
    }

    /// The same, while one of her rows is chosen: she stands still then, and the camera looks at her.
    fn seen_her(&self) -> Option<&TargetedPed> {
        matches!(self.focus, Some(Row::Act(a)) if a.is_hers()).then(|| self.her()).flatten()
    }

    fn write_look(&self) -> Option<String> {
        let Some(her) = self.seen_her() else { return write_look(self.ped) };
        let mut out = write_look(her.ped)?;
        out.push_str("other\t0\t0\t0\n");
        Some(out)
    }

    fn switched_on(&self, act: Act) -> bool {
        match act {
            Act::HideUnderwear => underwear::is_hidden(workout_lead(self.slot)),
            Act::LiveWall => jiggle::config().live_wall,
            Act::HerBare => self.her().is_some_and(|h| obody_naked::toggle_label(h.ped, h.handle) == "ON"),
            _ => obody_naked::toggle_label(self.ped, self.handle) == "ON",
        }
    }

    /// Her presets, stock first, and which one she has.
    fn her_presets(her: &TargetedPed) -> (usize, Vec<(String, String)>) {
        let mut list = state::preset_list_for_gender(false);
        list.insert(0, (String::new(), "Vanilla Stock".to_owned()));
        let now = state::active_slug_for_ped(her.ped, her.handle, her.model_key, her.is_male, her.is_player, her.story_slot);
        (list.iter().position(|(s, _)| *s == now).unwrap_or(0), list)
    }

    /// Gives her a preset, by its place in her list.
    fn dress_her(&self, to: usize) -> Option<String> {
        let Some(her) = self.her() else { return Some(NOBODY.to_owned()) };
        let (_, list) = Self::her_presets(her);
        let (slug, name) = list.get(to)?;
        Some(match obody_ui::commit_target_preset(her, Some(slug.clone()).filter(|s| !s.is_empty())) {
            Ok(()) => format!("Saved {name} for {}.", her.display_name),
            Err(e) => format!("Not saved: {e}"),
        })
    }

    /// Takes the clothes of a ped off or puts them on again. The answer is a line for the player.
    fn undress(ped: usize, handle: u32, who: Option<CharacterSlot>, name: &str, now: u64) -> Result<Option<String>, String> {
        use obody_naked::ToggleResult as T;
        match obody_naked::toggle_naked_for_ped(ped, handle, who, now) {
            Ok(T::Applied | T::Cancelled) => Ok(None),
            Ok(T::Preparing) => Ok(Some("One moment, it is still loading.".to_owned())),
            Ok(T::Restoring) => Ok(Some(format!("{name} gets dressed."))),
            Err(e) => {
                tracing::warn!("vi_body [race menu]: clothes of {name} stay on: {e}");
                Err(format!("{name}'s clothes can not come off now."))
            }
        }
    }

    /// A line for the player at the start of moving a slider that shows nothing now: her clothes have their own value for
    /// it, and she looks here as she does in play.
    fn held_by_clothes(&self, row: Row, fit: &breast_support::Fit, now: u64) -> Option<String> {
        let Row::Studio(_, kind) = row else { return None };
        let (_, name, _) = outfit_menu::SHAPE.iter().find(|(key, _, k)| *k == kind && fit.sets(key))?;
        if self.slot != CharacterSlot::Lucia || self.is_same_edit(&row.id(), now) {
            return None;
        }
        Some(format!("The top she wears has its own {name}. This one shows when the top is off."))
    }

    /// What the clothes on her set.
    fn fit(&self) -> breast_support::Fit {
        breast_support::fit(&wardrobe_naked::worn_pieces(self.ped))
    }

    fn is_same_edit(&self, id: &str, now: u64) -> bool {
        self.last_edit.as_ref().is_some_and(|(last, at)| last == id && now.saturating_sub(*at) < SAME_EDIT_MS)
    }

    /// Runs one command. The answer is a line for the player.
    fn run(&mut self, verb: &str, a: &str, b: &str, c: &str, list: &mut Option<String>, now: u64) -> Option<String> {
        let row = Row::from_id(a, self.slot);
        match verb {
            "try" | "show" => return self.try_on(row?, b.parse().ok()?, verb == "show", now),
            "tried" | "step" | "set" | "pick" | "reset" | "undo" | "redo" | "act" => self.end_trying(now),
            _ => {}
        }
        // The OBody settings are not of a body, so they are not part of undo.
        match row {
            Some(Row::Act(Act::ObodyUse)) if matches!(verb, "step" | "act") => {
                let open = Marks::take().preset.1.unwrap_or_default();
                if self.slot.is_male() || !pool().contains(&open) {
                    return Some("Open a woman's body preset first, under Body Preset.".to_owned());
                }
                pool_toggle(&open);
                return None;
            }
            Some(Row::Act(a)) if a.is_obody_switch() => {
                if matches!(verb, "step" | "act") {
                    obody_toggle(a);
                    return None;
                }
            }
            Some(Row::Act(a)) if let Some((at, choices)) = obody_list(a) => match verb {
                "list" => {
                    let mut out = format!("{}\t{at}\n", Row::Act(a).id());
                    for (n, name) in choices.iter().enumerate() {
                        let _ = writeln!(out, "{n}\t{name}");
                    }
                    *list = Some(out);
                    return None;
                }
                "pick" | "step" => {
                    let to = if verb == "pick" {
                        b.parse().ok()?
                    } else {
                        (at + choices.len()).saturating_add_signed(if b.starts_with('-') { -1 } else { 1 }) % choices.len()
                    };
                    obody_set(a, to);
                    return None;
                }
                _ => {}
            },
            _ => {}
        }
        if let Some(Row::Act(act)) = row {
            match (verb, act) {
                ("step" | "pick", Act::HerBody) => {
                    let Some(her) = self.her() else { return Some(NOBODY.to_owned()) };
                    let (at, list) = Self::her_presets(her);
                    let to = if verb == "pick" {
                        b.parse().ok()?
                    } else {
                        (at + list.len()).saturating_add_signed(if b.starts_with('-') { -1 } else { 1 }) % list.len()
                    };
                    return self.dress_her(to);
                }
                ("list", a) if let Some((part, _)) = a.physics() => {
                    self.physics = Some((jiggle::config(), physics_presets::names(part)));
                }
                ("pick" | "step" | "reset", a) if let Some((part, Preset::Choose)) = a.physics() => {
                    return self.choose_physics(row?, part, verb, b, now);
                }
                ("list", Act::HerBody) if self.her().is_none() => return Some(NOBODY.to_owned()),
                ("reset", Act::HerBody) => return self.dress_her(0),
                // This one is on unless switched off.
                ("reset", Act::LiveWall) => return if jiggle::config().live_wall { None } else { self.act(Act::LiveWall, "", now) },
                ("reset", a) if a.is_switch() && self.switched_on(a) => return self.act(a, "", now),
                ("step", a) if a.is_switch() => return self.act(a, "", now),
                _ => {}
            }
        }
        match verb {
            "tab" => {
                let shown = self.tabs();
                self.tab = shown[a.parse::<usize>().unwrap_or(0).min(shown.len() - 1)];
                self.search.clear();
            }
            "find" => self.search = a.trim().to_lowercase(),
            "focus" => self.focus = row,
            "step" => {
                let dir = if b.starts_with('-') { -1.0 } else { 1.0 };
                let held = self.held_by_clothes(row?, &self.fit(), now);
                self.step(row?, dir, c.parse().unwrap_or(1), now);
                return held;
            }
            "set" => {
                let v = b.parse().ok().filter(|v: &f32| v.is_finite())?;
                let held = self.held_by_clothes(row?, &self.fit(), now);
                self.set(row?, v, now);
                return held;
            }
            "pick" => {
                let (row, to) = (row?, b.parse().ok()?);
                self.edit(row, now, |slot| choose(row, to, slot, now));
            }
            "list" => *list = Some(self.write_list(row, b == "pieces")),
            "reset" => {
                let row = row?;
                match row {
                    Row::Studio(i, _) => self.edit(row, now, |_| reset_single_row(i, now)),
                    Row::Face(_) => self.set(row, 0.0, now),
                    Row::Act(_) => {}
                }
            }
            "undo" => {
                self.last_edit = None;
                let name = Self::go_back(&mut self.undo, &mut self.redo, self.slot, &self.start, now)?;
                return Some(format!("Undone: {name}"));
            }
            "redo" => {
                self.last_edit = None;
                let name = Self::go_back(&mut self.redo, &mut self.undo, self.slot, &self.start, now)?;
                return Some(format!("Done again: {name}"));
            }
            "act" => {
                let Row::Act(act) = row? else { return None };
                return self.act(act, b.trim(), now);
            }
            _ => {}
        }
        None
    }

    /// `pick`: a line of the open list, whose first is how it was. `step`: the next preset. `reset`: the usual values.
    fn choose_physics(&mut self, row: Row, part: Part, verb: &str, to: &str, now: u64) -> Option<String> {
        let is = jiggle::config();
        let (cfg, name) = if verb == "reset" {
            (part.put(&part.of(BodyPhysicsConfig::default()), is), None)
        } else {
            let name = if verb == "pick" {
                let (before, names) = self.physics.as_ref()?;
                match to.parse::<usize>().ok()?.checked_sub(1) {
                    None => Err(part.put(&part.of(*before), is)),
                    Some(n) => Ok(names.get(n)?.clone()),
                }
            } else {
                let names = physics_presets::names(part);
                if names.is_empty() {
                    return Some("There is no preset yet: save one first.".to_owned());
                }
                let at = physics_presets::preset_of(part, BODY, &part.of(is)).and_then(|(n, _)| names.iter().position(|m| *m == n));
                let by = if to.starts_with('-') { names.len() - 1 } else { 1 };
                Ok(names[at.map_or(0, |at| (at + by) % names.len())].clone())
            };
            match name {
                Err(before) => (before, None),
                Ok(name) => (part.put(&physics_presets::values(part, &name)?, is), Some(name)),
            }
        };
        self.edit(row, now, |_| state::set_body_physics(cfg));
        if let Some(name) = name {
            physics_presets::chosen(part, BODY, &name);
        }
        None
    }

    /// Saves or deletes a preset. Nothing moves otherwise by it, so undo goes on.
    fn keep_physics(part: Part, what: Preset, name: &str) -> String {
        let now = part.of(jiggle::config());
        let is = physics_presets::preset_of(part, BODY, &now);
        let done = match (what, is) {
            (Preset::Choose, _) => return String::new(),
            (Preset::New, _) => {
                let name = body_core::outfits::tidy_name(name);
                physics_presets::save(part, BODY, &name, &now, false).map(|()| format!("Saved: {name}."))
            }
            (_, None) => Err("There is no preset open. Save it as a new one."),
            (Preset::Save, Some((name, true))) => Ok(format!("{name} has no changes to save.")),
            (Preset::Save, Some((name, false))) => {
                physics_presets::save(part, BODY, &name, &now, true).map(|()| format!("Saved: {name}."))
            }
            (Preset::Delete, Some((name, _))) => {
                physics_presets::rename(part, &name, None).map(|()| format!("Deleted: {name}. The sliders stay as they are."))
            }
        };
        done.unwrap_or_else(str::to_owned)
    }

    fn go_back(
        from: &mut Vec<(String, Shot)>,
        to: &mut Vec<(String, Shot)>,
        slot: CharacterSlot,
        start: &HashMap<GroomCategory, (u32, u32)>,
        now: u64,
    ) -> Option<String> {
        let (name, shot) = from.pop()?;
        to.push((name.clone(), Shot::take(slot)?));
        shot.restore(slot, start, now);
        Some(name)
    }

    /// Runs a change so that it can be undone.
    fn edit(&mut self, row: Row, now: u64, change: impl FnOnce(CharacterSlot)) {
        let id = row.id();
        let same = self.is_same_edit(&id, now);
        let before = if same { None } else { Shot::take(self.slot) };
        change(self.slot);
        self.last_edit = Some((id, now));
        self.redo.clear();
        if let Some(before) = before {
            if Shot::take(self.slot).as_ref() == Some(&before) {
                self.last_edit = None;
                return;
            }
            if self.undo.len() >= MOST_UNDO {
                self.undo.remove(0);
            }
            self.undo.push((label(row, self.slot, &before.draft).0, before));
        }
    }

    fn step(&mut self, row: Row, dir: f32, size: usize, now: u64) {
        let Some(mut draft) = draft_of(self.slot) else { return };
        if let Some(n) = number(row, &mut draft) {
            let step = n.steps()[size.min(2)];
            return self.set(row, ((n.value + dir * step) / step).round() * step, now);
        }
        if let Row::Studio(i, kind) = row {
            // Big steps are for the long list of characters, small ones for the workout numbers.
            let swap = matches!(kind, WardrobeRowKind::CharFace | WardrobeRowKind::CharHair | WardrobeRowKind::CharBody);
            let other = if swap { size == 2 } else { size == 0 };
            if kind == WardrobeRowKind::PresetCycle {
                let Some((at, list)) = choices(kind, self.slot, &draft) else { return };
                let to = (at as isize + dir as isize).rem_euclid(list.len() as isize) as usize;
                return self.edit(row, now, |slot| choose(row, to, slot, now));
            }
            if self.mirror
                && let WardrobeRowKind::Groom(cat) = kind
            {
                let Some((at, list)) = choices(kind, self.slot, &draft) else { return };
                let (pieces, len) = (hair_makeup::pieces(cat), list.len() as isize);
                let to = (1..len)
                    .map(|k| (at as isize + k * dir.signum() as isize).rem_euclid(len) as usize)
                    .find(|&n| pieces.get(n).is_none_or(|p| mirror_offers(cat, p)));
                let Some(to) = to else { return };
                return self.edit(row, now, |slot| choose(row, to, slot, now));
            }
            self.edit(row, now, |_| step_row(i, dir, other, now));
        }
    }

    fn set(&mut self, row: Row, v: f32, now: u64) {
        let Some(mut draft) = draft_of(self.slot) else { return };
        let Some(n) = number(row, &mut draft) else { return };
        let v = v.clamp(n.min, n.max);
        // No minus zero, and no dust from adding steps.
        let v = if v.abs() < 1e-5 { 0.0 } else { (v * 1e5).round() / 1e5 };
        if (v - n.value).abs() < 1e-6 {
            return;
        }
        self.edit(row, now, |slot| {
            if let Row::Studio(_, kind) = row {
                let mut c = jiggle::config();
                if let Some((at, ..)) = motion(kind, &mut c) {
                    *at = v;
                    state::set_body_physics(c);
                    return;
                }
            }
            put_number(row, &mut draft, v);
            state::set_ingame_draft(Some((slot, draft)));
            if let Ok(mut s) = SESSION.lock() {
                let face = matches!(row, Row::Face(_)) || matches!(row, Row::Studio(_, k) if is_face_row(k));
                if face { s.modified_face_sliders = true } else { s.modified_sliders = true }
                s.dirty_session = true;
            }
        });
    }

    /// Saving, naming, deleting, and the buttons that clear many rows at once.
    fn act(&mut self, act: Act, name: &str, now: u64) -> Option<String> {
        let marks = Marks::take();
        let body = marks.preset.1.unwrap_or_default();
        let face = marks.face.1.unwrap_or_default();
        let own_body = !body.is_empty() && !state::is_starter_slug(&body);
        let slot = self.slot;
        let press = |kind: WardrobeRowKind| {
            if let Some(i) = rows_for_slot(slot).iter().position(|&r| r == kind) {
                if let Ok(mut s) = SESSION.lock() {
                    s.last_select_ms = 0;
                    s.cat_entered_ms = 0;
                }
                select_row(i, now);
            }
        };
        if let Some((part, what)) = act.physics() {
            return Some(Self::keep_physics(part, what, name));
        }
        let mut said = None;
        match act {
            Act::Bare => {
                let was = obody_naked::toggle_label(self.ped, self.handle);
                return match Self::undress(self.ped, self.handle, Some(slot), slot.display_name(), now) {
                    Ok(text) => {
                        self.bared = was == "OFF";
                        text
                    }
                    Err(text) => Some(text),
                };
            }
            Act::LiveWall => {
                let mut cfg = jiggle::config();
                cfg.live_wall = !cfg.live_wall;
                self.edit(Row::Act(act), now, |_| state::set_body_physics(cfg));
                return None;
            }
            Act::HideUnderwear => {
                underwear::toggle(workout_lead(slot));
                return None;
            }
            Act::BottomLayer => {
                let (lead, who) = (workout_lead(slot), slot.display_name());
                let had = underwear::layer_len(lead);
                if had == 0 && obody_naked::is_stripped(self.ped) {
                    return Some(format!("Put {who}'s clothes on first."));
                }
                return Some(match (had, underwear::toggle_layer(lead, &wardrobe_naked::worn_pieces(self.ped))) {
                    (0, 0) => format!("{who} wears no bra, undies or bikini to use."),
                    (0, _) => format!("{who} keeps this below every outfit."),
                    _ => format!("{who} goes back to the game's own with the next outfit."),
                });
            }
            Act::RandomBody => {
                let mut list = state::preset_list_for_slot(slot);
                list.retain(|(s, _)| !s.is_empty() && *s != body);
                if list.is_empty() {
                    return Some("There is no other body preset.".to_owned());
                }
                let any = (now.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 33) as usize % list.len();
                let (slug, name) = list.swap_remove(any);
                self.edit(Row::Act(act), now, |slot| open_preset(slot, &slug));
                return Some(format!("Open: {name}."));
            }
            Act::HerBody | Act::BreastPhysics | Act::SaveBreastPhysics | Act::NewBreastPhysics | Act::DeleteBreastPhysics
            | Act::ButtPhysics | Act::SaveButtPhysics | Act::NewButtPhysics | Act::DeleteButtPhysics => return None,
            Act::ObodyClear => {
                state::update_obody_config(|c| c.npc_model_assignments.clear());
                return Some("The saved NPC bodies are cleared.".to_owned());
            }
            Act::ObodyUseAll => {
                state::update_obody_config(|c| c.auto_distribute_blacklist.clear());
                return Some("Random bodies may use every preset.".to_owned());
            }
            Act::ObodyUseNone => {
                let all = pool();
                state::update_obody_config(|c| c.auto_distribute_blacklist = all.clone());
                return Some("Random bodies use none. Open the ones you want and switch them on.".to_owned());
            }
            Act::ObodyUse | Act::ObodyRandom | Act::ObodyWindow | Act::ObodyHold | Act::ObodyKey | Act::ObodyPad | Act::ObodyRange => return None,
            Act::HerBare => {
                let Some(her) = self.her() else { return Some(NOBODY.to_owned()) };
                return Self::undress(her.ped, her.handle, her.story_slot, &her.display_name, now).unwrap_or_else(Some);
            }
            Act::ClearMakeup => {
                self.edit(Row::Act(act), now, |_| press(WardrobeRowKind::ClearAllMakeup));
                return None;
            }
            Act::RemoveHair => {
                self.edit(Row::Act(act), now, |_| press(WardrobeRowKind::RemoveAllBodyHair));
                return None;
            }
            Act::ResetAll => {
                self.edit(Row::Act(act), now, |_| reset_to_stock(now));
                return Some("Everything is back to the game's own. Undo brings it back.".to_owned());
            }
            Act::OpenDefault | Act::OpenMuscular | Act::OpenFat | Act::OpenBoth => {
                let place = Place::ALL.into_iter().find(|p| p.open() == act)?;
                let slug = place.slug(slot);
                if slug.is_empty() && place != Place::Default {
                    return Some(format!("There is no {} preset yet. Open one above and use it as {}.", place.name(), place.name()));
                }
                self.edit(Row::Act(act), now, |slot| open_preset(slot, &slug));
                return Some(format!("Open: {}, the {} body.", place.shown(slot), place.name()));
            }
            Act::SaveBody | Act::UseDefault | Act::UseMuscular | Act::UseFat | Act::UseBoth => {
                let place = Place::ALL.into_iter().find(|p| p.take() == act);
                let draft = draft_of(slot)?;
                if place.is_none() && !target(slot, &draft, None).changed {
                    return Some(format!("{} has no changes to save.", draft.name));
                }
                match save_body(slot, place) {
                    Ok(text) => said = Some(text),
                    Err(e) => return Some(format!("Not saved: {e}")),
                }
            }
            Act::NewBody => {
                let mut draft = draft_of(slot)?;
                match state::save_named_new_preset(slot, name, &body_only(slot, &draft), false) {
                    Ok((slug, name)) => {
                        let how = if ALONE { "choose Wear This Body" } else { "use it as one of the four bodies below" };
                        said = Some(format!("Saved: {name}. To wear it, {how}."));
                        draft.name = name;
                        state::set_ingame_draft(Some((slot, draft)));
                        opened(slot, &slug);
                    }
                    Err(e) => return Some(format!("Not saved: {e}")),
                }
            }
            Act::RenameBody | Act::DeleteBody if !own_body => {
                return Some("The presets that came with the mod stay as they are. Save a new one first.".to_owned());
            }
            Act::RenameBody => {
                let worn = state::assigned_slug(slot);
                apply_rename_custom_preset(&body, name, now);
                if worn != body {
                    state::assign_preset_slug(slot, worn);
                }
            }
            Act::DeleteBody => {
                let places = listed(&Place::having(slot, &body));
                if let Ok(mut s) = SESSION.lock() {
                    s.pending_delete_slug = Some(body);
                }
                delete_selected_custom_preset(now);
                open_preset(slot, &state::assigned_slug(slot));
                if !places.is_empty() {
                    let which = if ALONE { "body" } else { places.as_str() };
                    said = Some(format!("Preset deleted. {} has no {which} preset now.", slot.display_name()));
                }
            }
            Act::SaveFace => commit_current_face_draft(now, false),
            Act::NewFace => save_named_new_face_preset(name, now),
            Act::RenameFace | Act::DeleteFace if face.is_empty() => {
                return Some("Save a face preset first.".to_owned());
            }
            Act::RenameFace => apply_rename_face_preset(&face, name, now),
            Act::DeleteFace => {
                if let Ok(mut s) = SESSION.lock() {
                    s.pending_delete_face_slug = Some(face);
                }
                delete_selected_face_preset(now);
            }
        }
        // Presets were written. Undo would point at files that may be gone, so it starts afresh.
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
        let is = Shot::take(self.slot)?;
        let (body, face) = names(&is);
        // From here on "discard" leaves the saved half alone. The other half still goes back to where it was.
        if !matches!(act, Act::SaveFace | Act::NewFace | Act::RenameFace | Act::DeleteFace) {
            self.saved.draft.apply_body_only_from(&is.draft);
            self.saved.draft.name = is.draft.name;
            self.saved.marks.preset = is.marks.preset;
            self.saved.worn = is.worn;
            let (at, now) = (&mut self.saved.workout, is.workout);
            (at.muscular_preset, at.fat_preset, at.muscular_fat_preset) =
                (now.muscular_preset, now.fat_preset, now.muscular_fat_preset);
        } else {
            let mut draft = is.draft;
            draft.apply_body_only_from(&self.saved.draft);
            draft.name = self.saved.draft.name.clone();
            self.saved.draft = draft;
            self.saved.marks.face = is.marks.face;
            (self.saved.picks, self.saved.mix) = (is.picks, is.mix);
        }
        said.or_else(|| Some(match act {
            Act::RenameBody => format!("Saved body preset: {body}"),
            Act::SaveFace | Act::NewFace | Act::RenameFace => format!("Saved face preset: {face}"),
            _ => "Preset deleted.".to_owned(),
        }))
    }

    /// `pieces`: each hairstyle comes with what it puts on, for mods that put hair on by themselves.
    fn write_list(&self, row: Option<Row>, pieces: bool) -> String {
        let draft = draft_of(self.slot);
        if let (Some(row @ Row::Act(Act::HerBody)), Some(her)) = (row, self.her()) {
            let (at, list) = Self::her_presets(her);
            let mut out = format!("{}\t{at}\n", row.id());
            for (n, (_, name)) in list.iter().enumerate() {
                let _ = writeln!(out, "{n}\t{}", clean(name));
            }
            return out;
        }
        if let (Some(row @ Row::Act(a)), Some((_, names))) = (row, &self.physics)
            && let Some((part, _)) = a.physics()
        {
            return physics_list(&row.id(), part, BODY, &part.of(jiggle::config()), names);
        }
        let (Some(row @ Row::Studio(_, kind)), Some(draft)) = (row, draft) else { return String::new() };
        let Some((at, list)) = choices(kind, self.slot, &draft) else { return String::new() };
        let mut out = format!("{}\t{at}", row.id());
        if has_pictures(kind) {
            // Where the pictures of this list are kept.
            let kind: String = format!("{kind:?}").chars().filter(char::is_ascii_alphanumeric).collect();
            let _ = write!(out, "\t{}.{kind}", self.slot.display_name());
        }
        // The characters come with what they are, so that the long list can be narrowed.
        let people = channel_of(kind).is_some();
        if people {
            let _ = write!(out, "\t{}", KINDS.join("|"));
        }
        let worn_as = match kind {
            WardrobeRowKind::Groom(cat @ GroomCategory::Hairstyle) if pieces => hair_makeup::pieces(cat),
            _ => Vec::new(),
        };
        if !worn_as.is_empty() {
            let _ = write!(out, "\t{}", hair_makeup::HAIR_KINDS.join("|"));
        }
        out.push('\n');
        let is_male = self.slot.is_male();
        let mut count = [0; hair_makeup::HAIR_KINDS.len()];
        let sold = match kind {
            WardrobeRowKind::Groom(cat) if self.mirror => Some((cat, hair_makeup::pieces(cat))),
            _ => None,
        };
        for (n, name) in list {
            if let Some((cat, pieces)) = &sold
                && pieces.get(n).is_some_and(|p| !mirror_offers(*cat, p))
            {
                continue;
            }
            let _ = write!(out, "{n}\t{}", clean(&name));
            if people && n > 0 {
                let _ = write!(out, "\t{}", char_mix::kind_of(self.slot, n) + 1);
            }
            if let Some((item, variant, leaves)) = worn_as.get(n) {
                let whose = if *item == 0 { 0 } else { hair_makeup::hair_kind(*item, leaves, is_male) };
                let leaves: Vec<_> = leaves.iter().map(|(i, v, s)| format!("{i:08X}:{v:08X}:{s:08X}")).collect();
                if let Some(c) = whose.checked_sub(1) {
                    count[c] += 1;
                }
                let _ = write!(out, "\t{whose}\t\t{item:08X}:{variant:08X}\t{}", leaves.join(","));
            }
            out.push('\n');
        }
        if !worn_as.is_empty() {
            tracing::info!("vi_body [race_menu]: hairstyles by {:?}: {count:?}", hair_makeup::HAIR_KINDS);
        }
        out
    }
}

/// The list of the presets of a part, for either menu.
pub(super) fn physics_list(id: &str, part: Part, of: u32, now: &physics_presets::Values, names: &[String]) -> String {
    let is = physics_presets::preset_of(part, of, now).filter(|(_, is_same)| *is_same);
    let at = is.and_then(|(name, _)| names.iter().position(|n| *n == name)).map_or(0, |i| i + 1);
    let mut out = format!("{id}\t{at}\n0\tAs It Is Now\n");
    for (n, name) in names.iter().enumerate() {
        let _ = writeln!(out, "{}\t{}", n + 1, clean(name));
    }
    out
}

/// What the rows of the woman in front say when there is none.
const NOBODY: &str = "Look at a woman near you, then open the menu.";

/// Name and value of her rows.
fn her_label(act: Act, her: Option<&TargetedPed>) -> (String, String) {
    let name = her.map_or("Her", |h| &h.display_name);
    let whose = if her.is_some() { format!("{name}: ") } else { "Her ".to_owned() };
    let value = her.map_or_else(|| "Nobody".to_owned(), |h| match act {
        Act::HerBody => {
            let (at, list) = Menu::her_presets(h);
            list.into_iter().nth(at).map_or_else(String::new, |(_, n)| n)
        }
        _ => obody_naked::toggle_label(h.ped, h.handle).to_owned(),
    });
    (format!("{whose}{}", if act == Act::HerBody { "Body Preset" } else { "Clothes Off" }), value)
}

/// Names of the body and the face preset that are on.
fn names(s: &Shot) -> (String, String) {
    (s.draft.name.clone(), s.marks.face.2.clone().unwrap_or_else(|| "None".to_owned()))
}

/// Keeps tabs and line ends out of the fields.
pub(super) fn clean(s: &str) -> String {
    s.replace(['\t', '\n', '\r'], " ").trim().to_owned()
}

/// Name and value of a row, as text.
fn label(row: Row, slot: CharacterSlot, d: &BodyPreset) -> (String, String) {
    let kind = match row {
        Row::Face(i) => {
            let c = &FACE_CONTROLS[i];
            let v = face_shape::value(&d.face_shape, c);
            let text = if v == 0.0 { "0".to_owned() } else if c.metres { format!("{:+.1} mm", v * 1000.0) } else { format!("{:+.0}%", v * 100.0) };
            return (c.label.to_owned(), text);
        }
        Row::Act(a) if let Some((part, what)) = a.physics() => {
            let is = physics_presets::preset_of(part, BODY, &part.of(jiggle::config()));
            let (name, which) = (part.name(), is.as_ref().map_or("", |(n, _)| n).to_owned());
            return match what {
                Preset::Choose => (format!("{name} Physics Preset"), physics_presets::shown(&is)),
                Preset::Save => {
                    let value = if matches!(is, Some((_, true))) { "No changes".to_owned() } else { which };
                    (format!("Save {name} Physics Preset"), value)
                }
                Preset::New => (format!("Save as New {name} Physics Preset"), String::new()),
                Preset::Delete => (format!("Delete {name} Physics Preset"), which),
            };
        }
        Row::Act(a) if a.is_obody_switch() => {
            let name = match a {
                Act::ObodyRandom => "Random Bodies",
                Act::ObodyWindow => "OBody Window (Look at Her)",
                _ => "Hold Her Still While Choosing",
            };
            return (name.to_owned(), if obody_on(a) { "ON" } else { "OFF" }.to_owned());
        }
        Row::Act(a) if let Some((at, list)) = obody_list(a) => {
            let name = match a {
                Act::ObodyKey => "OBody Window Key",
                Act::ObodyPad => "OBody Window Buttons",
                _ => "OBody Window Range",
            };
            return (name.to_owned(), list.get(at).copied().unwrap_or("").to_owned());
        }
        Row::Act(Act::ObodyClear) => {
            let n = state::obody_config().npc_model_assignments.len();
            return ("Clear Saved NPC Bodies".to_owned(), format!("{n} saved"));
        }
        Row::Act(Act::ObodyUse) => {
            let open = Marks::take().preset.1.unwrap_or_default();
            let on = !left_out().contains(&open.to_ascii_lowercase());
            return match state::load_preset_by_slug(&open).filter(|_| !slot.is_male() && !open.is_empty()) {
                Some(p) => (format!("Random May Use {}", p.name), if on { "ON" } else { "OFF" }.to_owned()),
                None => ("Random May Use (open a preset first)".to_owned(), "OFF".to_owned()),
            };
        }
        Row::Act(a @ (Act::ObodyUseAll | Act::ObodyUseNone)) => {
            let (all, out) = (pool(), left_out());
            let used = all.iter().filter(|s| !out.contains(&s.to_ascii_lowercase())).count();
            let name = if a == Act::ObodyUseAll { "Use Every Preset" } else { "Use No Preset" };
            return (name.to_owned(), format!("{used} of {} used", all.len()));
        }
        Row::Act(a) => {
            let marks = Marks::take();
            let body = || {
                let to = target(slot, d, None);
                if to.changed { to.copy.unwrap_or_else(|| d.name.clone()) } else { "No changes".to_owned() }
            };
            let face = || face_save_target_name(slot, marks.face.1.as_deref(), marks.face.2.as_deref());
            let (name, value) = match a {
                Act::SaveBody => ("Save Body Preset", body()),
                Act::NewBody => ("Save as New Body Preset", String::new()),
                Act::RenameBody => ("Rename Body Preset", String::new()),
                Act::DeleteBody => {
                    let slug = marks.preset.1.clone().unwrap_or_default();
                    let own = !state::is_starter_slug(&slug);
                    ("Delete Body Preset", if own { with_places(slot, &slug, &d.name) } else { String::new() })
                }
                Act::SaveFace => ("Save Face Preset", face()),
                Act::NewFace => ("Save as New Face Preset", String::new()),
                Act::RenameFace => ("Rename Face Preset", String::new()),
                Act::DeleteFace => ("Delete Face Preset", String::new()),
                Act::ResetAll => ("Reset Everything", String::new()),
                Act::ClearMakeup => ("Clear All Makeup", String::new()),
                Act::RemoveHair => ("Remove All Body Hair", String::new()),
                Act::Bare => ("Clothes Off", String::new()),
                Act::LiveWall => ("Live Wall in Tight Tops", if jiggle::config().live_wall { "ON" } else { "OFF" }.to_owned()),
                Act::HideUnderwear => {
                    ("Hide Underwear", if underwear::is_hidden(workout_lead(slot)) { "ON" } else { "OFF" }.to_owned())
                }
                Act::BottomLayer => (
                    "Bottom Layer",
                    match underwear::layer_len(workout_lead(slot)) {
                        0 => "Use what is worn now".to_owned(),
                        1 => "1 piece".to_owned(),
                        n => format!("{n} pieces"),
                    },
                ),
                Act::RandomBody => ("Open a Random Preset", String::new()),
                Act::HerBody | Act::HerBare => return her_label(a, None),
                // The name says that changes are saved with it, the value what is in the place now.
                _ => {
                    let open = Place::ALL.into_iter().find(|p| p.open() == a);
                    let Some(p) = open.or_else(|| Place::ALL.into_iter().find(|p| p.take() == a)) else {
                        return Default::default();
                    };
                    if ALONE {
                        let name = if target(slot, d, None).changed { "Save and Wear This Body" } else { "Wear This Body" };
                        return (name.to_owned(), p.shown(slot));
                    }
                    let what = if open.is_some() {
                        "Open "
                    } else if target(slot, d, None).changed {
                        "Save and Use as "
                    } else {
                        "Use as "
                    };
                    return (format!("{what}{}", p.name()), p.shown(slot));
                }
            };
            return (name.to_owned(), value);
        }
        Row::Studio(_, k) => k,
    };
    let view = {
        let s = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        LabelView {
            slot,
            selected_slug: s.selected_slug.clone(),
            modified_sliders: s.modified_sliders,
            selected_face_slug: s.selected_face_slug.clone(),
            selected_face_name: s.selected_face_name.clone(),
            modified_face_sliders: s.modified_face_sliders,
            saved_flash: false,
            saved_is_new: false,
            saved_is_face: false,
            saved_text: None,
            pending_delete_slug: None,
            pending_delete_face_slug: None,
            naming_kind: None,
            naming_display: None,
        }
    };
    let (name, value) = split_label(&format_row_label(kind, &view, d));
    if kind == WardrobeRowKind::PresetCycle {
        return (format!("Open {name}"), value);
    }
    (name, value)
}

/// `Bombshell (Default, Fat)`
fn with_places(slot: CharacterSlot, slug: &str, name: &str) -> String {
    match listed(&Place::having(slot, slug)) {
        places if places.is_empty() => name.to_owned(),
        places => format!("{name} ({places})"),
    }
}

/// `Lip Fullness: [====----] +10%` is a name and a value; the wardrobe's drawn bar and its hint are not needed here.
fn split_label(text: &str) -> (String, String) {
    let (name, value) = text.split_once(": ").unwrap_or((text, ""));
    let value = match value.strip_prefix('[').and_then(|v| v.split_once("] ")) {
        Some((bar, rest)) if bar.bytes().all(|b| matches!(b, b'=' | b'-')) => rest,
        _ => value,
    };
    (name.to_owned(), value.trim_end_matches("(L/R)").trim_end().to_owned())
}

/// What the menu's camera can look at: lines `name<tab>x<tab>y<tab>z`, world metres. `body` is always there.
fn write_look(ped: usize) -> Option<String> {
    let fine = |p: &rva::Vec3| p.x.is_finite() && p.y.is_finite() && p.z.is_finite();
    let body = rva::entity_world_pos(ped).filter(fine)?;
    let mut out = String::new();
    let mut put = |name: &str, p: rva::Vec3| {
        let _ = writeln!(out, "{name}\t{:.3}\t{:.3}\t{:.3}", p.x, p.y, p.z);
    };
    put("body", body);
    for (name, tag) in LOOK_BONES {
        // The same check as the wardrobe's camera: a bone far from its body is a wrong read.
        if let Some(p) = rva::entity_bone_world_pos(ped, tag).filter(fine)
            && p.dist(body) < 2.5
        {
            put(name, p);
        }
    }
    Some(out)
}

/// The state as text: lines `key<tab>value`, then a line per row that starts with `r`.
fn write_state(menu: Option<&Menu>, outfit: Option<&outfit_menu::Menu>, wardrobe: bool, notice: &(u32, String)) -> String {
    let mut out = String::new();
    let mut put = |key: &str, value: &str| {
        let _ = writeln!(out, "{key}\t{}", clean(value));
    };
    let outfit_open = outfit.is_some_and(|o| !o.is_leaving() || o.goes_to_race());
    put("open", if menu.is_some() || outfit_open { "1" } else { "0" });
    // What the menu can offer besides the rows.
    put("engine", if ALONE { "alone" } else { "body" });
    put("notice", &format!("{} {}", notice.0, notice.1));
    if wardrobe {
        put("wardrobe", "1");
    }
    if at_mirror() {
        put("mirror", "1");
    }
    if let Some(o) = outfit {
        o.write_state(&mut out);
        return out;
    }
    let Some(m) = menu else { return out };
    let Some(is) = Shot::take(m.slot) else { return out };
    if m.mirror {
        put("mode", "mirror");
    }
    let (body, face) = names(&is);
    put("lead", m.slot.display_name());
    put("body", &body);
    put("face", &face);
    put("body_changed", if is.marks.preset.2 { "1" } else { "0" });
    put("face_changed", if is.marks.face.3 { "1" } else { "0" });
    put("undo", m.undo.last().map_or("", |(n, _)| n));
    put("redo", m.redo.last().map_or("", |(n, _)| n));
    // The places of the open preset, and what is in each of the four now.
    put("places", &listed(&Place::having(m.slot, is.marks.preset.1.as_deref().unwrap_or(""))));
    put("bodies", &Place::ALL.map(|p| p.shown(m.slot).replace('|', " ")).join("|"));
    put("workout", if is.workout.enabled { "1" } else { "0" });
    put(
        "skin",
        match face_mesh::status() {
            face_mesh::Status::Waiting => "waiting",
            face_mesh::Status::Ready => "ready",
            face_mesh::Status::OtherHead => "other",
            face_mesh::Status::NoRefresh => "off",
        },
    );
    put("bare", if ALONE { "" } else { obody_naked::toggle_label(m.ped, m.handle) });
    put("body_off", if m.slot.is_male() && !state::jason_body_enabled() { "1" } else { "0" });
    let shown = m.tabs();
    put("tabs", &shown.iter().map(|&t| TABS[t].0).collect::<Vec<_>>().join("|"));
    put("tab", &shown.iter().position(|&t| t == m.tab).unwrap_or(0).to_string());
    put("find", &m.search);
    if let Some((_, to, channel)) = m.trying {
        // 0 it is on, 1 not yet, 2 it does not fit
        let how = if char_mix::is_putting_on() || hair_makeup::is_putting_on() {
            1
        } else if channel.is_some_and(|ch| char_mix::did_not_fit(m.slot, ch, to)) {
            2
        } else {
            0
        };
        put("trying", &format!("{to} {how}"));
    }

    let (mut draft, mut saved) = (is.draft.clone(), m.saved.draft.clone());
    let skin_off = matches!(face_mesh::status(), face_mesh::Status::OtherHead | face_mesh::Status::NoRefresh);
    for (row, heading) in rows(m.slot).into_iter().filter(|&(r, h)| !m.mirror || mirror_row(r, h)) {
        if m.search.is_empty() && tab_of(heading) != m.tab {
            continue;
        }
        let (name, value) = match row {
            Row::Act(a) if a.is_hers() => her_label(a, m.her()),
            Row::Act(Act::Bare) => (label(row, m.slot, &draft).0, obody_naked::toggle_label(m.ped, m.handle).to_owned()),
            _ => label(row, m.slot, &draft),
        };
        if !m.search.is_empty() {
            let place = format!("{} {heading} {name}", TABS[tab_of(heading)].0).to_lowercase();
            if !m.search.split_whitespace().all(|w| place.contains(w)) {
                continue;
            }
        }
        let n = number(row, &mut draft);
        let kind = match row {
            Row::Act(Act::HerBody | Act::BreastPhysics | Act::ButtPhysics | Act::ObodyKey | Act::ObodyPad | Act::ObodyRange) => 'o',
            Row::Act(Act::ObodyUse) => 't',
            Row::Act(a) if a.is_switch() => 't',
            Row::Act(_) => 'a',
            _ if n.is_some() => 'n',
            Row::Studio(_, WardrobeRowKind::Uncapped | WardrobeRowKind::ArmHair | WardrobeRowKind::WorkoutBody | WardrobeRowKind::SkinMaps) => 't',
            Row::Studio(_, WardrobeRowKind::WorkoutBreasts | WardrobeRowKind::WorkoutSpeed) => 's',
            _ => 'o',
        };
        let was = if row_is_motion(row) { motion_was(row, &m.saved.motion) } else { number(row, &mut saved).map(|n| n.value) };
        let changed = match (row, n) {
            (_, Some(n)) => was.is_some_and(|w| (w - n.value).abs() > 1e-5),
            (Row::Studio(_, WardrobeRowKind::Groom(cat)), _) => is.picks.get(&cat) != m.saved.picks.get(&cat),
            (Row::Studio(_, WardrobeRowKind::CharFace), _) => is.mix.0 != m.saved.mix.0,
            (Row::Studio(_, WardrobeRowKind::CharHair), _) => is.mix.1 != m.saved.mix.1,
            (Row::Studio(_, WardrobeRowKind::CharBody), _) => is.mix.2 != m.saved.mix.2,
            (Row::Studio(_, WardrobeRowKind::PresetCycle), _) => is.marks.preset.1 != m.saved.marks.preset.1,
            (Row::Studio(_, WardrobeRowKind::FacePresetCycle), _) => is.marks.face.1 != m.saved.marks.face.1,
            (Row::Studio(_, k), _) if is_workout_row(k) => {
                let none = WorkoutProgress::default();
                workout_label(&is.workout, none, k) != workout_label(&m.saved.workout, none, k)
            }
            (Row::Studio(..), _) => label(row, m.slot, &draft).1 != label(row, m.slot, &saved).1,
            _ => false,
        };
        let mut flags = String::new();
        if changed {
            flags.push('c');
        }
        if skin_off && matches!(row, Row::Face(i) if matches!(FACE_CONTROLS[i].how, How::Skin(_))) {
            flags.push('x');
        }
        if matches!(row, Row::Act(Act::NewBody | Act::RenameBody | Act::NewFace | Act::RenameFace | Act::NewBreastPhysics | Act::NewButtPhysics)) {
            flags.push('g');
        }
        if matches!(row, Row::Act(Act::DeleteBody | Act::DeleteFace | Act::ResetAll | Act::DeleteBreastPhysics | Act::DeleteButtPhysics | Act::ObodyClear | Act::ObodyUseAll | Act::ObodyUseNone)) {
            flags.push('q');
        }
        let shown = if ALONE && heading == "Use This Preset as" { "Worn" } else { heading };
        let _ = write!(
            out,
            "r\t{}\t{}\t{shown}\t{}\t{}\t{kind}\t{flags}",
            row.id(),
            m.tabs().iter().position(|&t| t == tab_of(heading)).unwrap_or(0),
            clean(&name),
            clean(&value)
        );
        if let Some(n) = n {
            let was = was.unwrap_or(n.value);
            let _ = write!(out, "\t{:.5}\t{:.5}\t{:.5}\t{:.5}\t{was:.5}\t{}", n.value, n.min, n.max, n.base, ends(row));
        }
        out.push('\n');
    }
    out
}

fn row_is_motion(row: Row) -> bool {
    matches!(row, Row::Studio(_, k) if motion(k, &mut BodyPhysicsConfig::default()).is_some())
}

fn motion_was(row: Row, saved: &BodyPhysicsConfig) -> Option<f32> {
    let Row::Studio(_, k) = row else { return None };
    motion(k, &mut saved.clone()).map(|(v, ..)| *v)
}

/// The number of this interface. `racemenu.asi` does nothing with another one.
#[unsafe(no_mangle)]
pub extern "system" fn racemenu_version() -> u32 {
    // 0: this one does nothing, look for another. The body mod brings these pages too, so with it RaceMenu's own stops.
    if ALONE && !crate::vise_host::is_active() { 0 } else { 1 }
}

/// Takes one command: UTF-8, fields parted by tabs. Any thread.
///
/// # Safety
/// `text` points to `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn racemenu_send(text: *const u8, len: usize) {
    if text.is_null() || len == 0 || len > 1024 {
        return;
    }
    let bytes = unsafe { std::slice::from_raw_parts(text, len) };
    let line = String::from_utf8_lossy(bytes).into_owned();
    let mut guard = wire();
    let w = guard.get_or_insert_default();
    if w.commands.len() < 256 {
        w.commands.push_back(line);
    }
}

/// Copies the state (`what` 0), the open list (1) or where the body is (2), if it is another one than `*seen`, and sets `*seen`.
/// The answer is its length, 0 if there is nothing new; if that is more than `room`, nothing was copied.
///
/// # Safety
/// `seen` points to a number, `out` to `room` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn racemenu_read(what: u32, seen: *mut u32, out: *mut u8, room: usize) -> usize {
    if seen.is_null() || out.is_null() {
        return 0;
    }
    // Whoever reads wants to hear of the wardrobe too, before any command was sent.
    let mut guard = wire();
    let Some((number, text)) = guard.get_or_insert_default().out.get(what as usize) else { return 0 };
    unsafe {
        if *number == *seen {
            return 0;
        }
        if text.len() <= room {
            std::ptr::copy_nonoverlapping(text.as_ptr(), out, text.len());
            *seen = *number;
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEADS: [CharacterSlot; 2] = [CharacterSlot::Lucia, CharacterSlot::Jason];

    #[test]
    fn the_mirror_offers_only_what_a_mod_allows() {
        let set = (0x10, 0, vec![(0x21, 0, 0), (0x22, 0, 0)]);
        let other = (0x30, 0, Vec::new());
        *MIRROR_HAIR.lock().unwrap() = Some([0x22].into_iter().collect());
        assert!(mirror_offers(GroomCategory::Hairstyle, &set));
        assert!(!mirror_offers(GroomCategory::Hairstyle, &other));
        assert!(mirror_offers(GroomCategory::Hairstyle, &(0, 0, Vec::new())));
        *MIRROR_HAIR.lock().unwrap() = None;
        assert!(mirror_offers(GroomCategory::Hairstyle, &other));
    }

    #[test]
    fn a_shop_list_that_was_only_read_does_not_keep_the_menu_shut() {
        let before = LAST_CATALOG.swap(0x9D28_EA9C, Ordering::AcqRel);
        assert!(is_non_wardrobe_catalog_active(LAST_CATALOG.load(Ordering::Acquire)));
        // No shop menu exists in a test, so nothing is on screen.
        assert!(!in_shop_menu(false, active_shop_catalog()));
        LAST_CATALOG.store(before, Ordering::Release);
        assert!(in_shop_menu(false, 0x9D28_EA9C));
        assert!(in_shop_menu(true, 0));
    }

    #[test]
    fn the_race_menu_waits_until_the_wardrobe_is_gone() {
        let mut away = Switch::ToRace { since: 1_000, shop_at: None };
        assert!(away.shop_is_gone(false, 1_000), "nothing to wait for");
        let mut s = Switch::ToRace { since: 1_000, shop_at: Some(1_000) };
        assert!(!s.shop_is_gone(true, 1_500) && !s.shop_is_gone(false, 2_400), "it was there at 1500");
        assert!(!s.shop_is_gone(true, 2_450) && !s.shop_is_gone(false, 3_400), "and came back");
        assert!(s.shop_is_gone(false, 3_450));
        assert!(s.shop_is_gone(true, 1_000 + SWITCH_MS), "not for ever");
    }

    /// Up and down, forward and back: each slider moves its own side and no other.
    #[cfg(not(feature = "standalone"))]
    #[test]
    fn each_side_of_the_swing_has_its_own_slider() {
        use WardrobeRowKind as W;
        let sides = [W::BreastUp, W::BreastDown, W::BreastForward, W::BreastBack, W::BreastLeftRight];
        for (n, kind) in sides.into_iter().enumerate() {
            assert!(FEMALE_ROWS.contains(&kind) && outfit_menu::SHAPE.iter().any(|s| s.2 == kind), "in both menus: {kind:?}");
            let mut c = BodyPhysicsConfig::default();
            *motion(kind, &mut c).unwrap().0 = 2.5;
            let is = [c.swing_up, c.swing_down, c.swing_forward, c.swing_back, c.swing_left_right];
            assert_eq!(is, std::array::from_fn(|i| if i == n { 2.5 } else { 1.0 }), "{kind:?}");
        }
    }

    #[test]
    fn every_row_has_one_place() {
        for slot in LEADS {
            let all = rows(slot);
            let ids: std::collections::HashSet<_> = all.iter().map(|(r, _)| r.id()).collect();
            assert_eq!(ids.len(), all.len());
            for (row, heading) in &all {
                let tabs = TABS.iter().filter(|(_, h)| h.contains(heading)).count();
                assert_eq!(tabs, 1, "{heading} of {row:?}");
                assert_eq!(Row::from_id(&row.id(), slot), Some(*row));
            }
            // Headings do not come back after another one.
            let mut order: Vec<_> = all.iter().map(|(_, h)| *h).collect();
            order.dedup();
            let once: std::collections::HashSet<_> = order.iter().collect();
            assert_eq!(once.len(), order.len());
            // Nothing of the wardrobe is missing but the buttons that the menu has itself.
            let shown = all.iter().filter(|(r, _)| matches!(r, Row::Studio(..))).count();
            if !ALONE {
                assert_eq!(shown + 11, rows_for_slot(slot).len());
            }
        }
    }

    #[test]
    fn the_live_wall_is_on_unless_switched_off() {
        let d = BodyPhysicsConfig::default();
        assert!(d.live_wall);
        let off = BodyPhysicsConfig { live_wall: false, ..d };
        assert!(!off.sanitized().live_wall);
        // It is on the Motion page as a switch, and a physics.json from before has it on.
        assert!(rows(LEADS[0]).iter().any(|r| r.0 == Row::Act(Act::LiveWall) && r.1 == "Motion"));
        assert!(Act::LiveWall.is_switch());
        let mut old = serde_json::to_value(d).unwrap();
        old.as_object_mut().unwrap().remove("live_wall");
        assert!(serde_json::from_value::<BodyPhysicsConfig>(old).unwrap().live_wall);
    }

    #[test]
    fn a_number_goes_in_and_out() {
        for slot in LEADS {
            let mut d = BodyPreset::stock("x", if slot.is_male() { BodyGender::Male } else { BodyGender::Female });
            for (row, _) in rows(slot) {
                if row_is_motion(row) {
                    continue;
                }
                let Some(n) = number(row, &mut d) else { continue };
                assert!((n.value - n.base).abs() < 1e-6, "{row:?} starts at {}", n.value);
                assert!(n.min <= n.base && n.base <= n.max);
                let [fine, step, big] = n.steps();
                assert!(0.0 < fine && fine < step && step < big && big < n.max - n.min, "{row:?}");
                for v in [n.min, n.max, n.base] {
                    put_number(row, &mut d, v);
                    let is = number(row, &mut d).unwrap().value;
                    assert!((is - v).abs() < 1e-4, "{row:?}: {v} became {is}");
                }
            }
        }
    }

    #[test]
    fn styles_follow_their_strength() {
        let mut d = BodyPreset::stock("x", BodyGender::Female);
        let tan = Row::Studio(0, WardrobeRowKind::Tanlines);
        put_number(tan, &mut d, 0.5);
        assert_eq!(d.details.tanlines_style, TanlinesStyle::Bikini);
        put_number(tan, &mut d, 0.0);
        assert_eq!(d.details.tanlines_style, TanlinesStyle::Off);
    }

    #[test]
    fn short_lists_know_what_is_on() {
        let mut d = BodyPreset::stock("x", BodyGender::Female);
        d.details.eye_color = EyeColor::ALL[3];
        let (at, list) = choices(WardrobeRowKind::EyeColor, CharacterSlot::Lucia, &d).unwrap();
        assert_eq!((at, list.len()), (3, EyeColor::ALL.len()));
        assert_eq!(list[3].1, EyeColor::ALL[3].label());
        assert!(choices(WardrobeRowKind::Tanlines, CharacterSlot::Lucia, &d).is_none());
    }

    /// Edits through the same commands the menu sends, without a game behind them.
    #[cfg(not(feature = "standalone"))]
    #[test]
    #[ignore = "starts the mod's state and writes its folder"]
    fn the_obody_settings_are_set_from_the_menu() {
        let _root = state::init();
        let slot = CharacterSlot::Lucia;
        state::set_ingame_draft(Some((slot, BodyPreset::stock("Test", BodyGender::Female))));
        SESSION.lock().unwrap().active_slot = slot;
        let saved = Shot::take(slot).unwrap();
        let mut m = Menu {
            mirror: false,
            slot, ped: 0, handle: 0, other_since: None, bared: false, her: None, tab: 0, search: String::new(),
            focus: None, start: saved.picks.clone(), saved, undo: Vec::new(), redo: Vec::new(), last_edit: None,
            trying: None, silent: 0, physics: None,
        };
        assert!(!state::obody_config().auto_distribute, "off until it is turned on");
        let (mut list, random) = (None, Row::Act(Act::ObodyRandom).id());
        m.run("step", &random, "1", "1", &mut list, 1);
        assert!(state::obody_config().auto_distribute);
        m.run("step", &random, "1", "1", &mut list, 2);
        assert!(!state::obody_config().auto_distribute);
        let range = Row::Act(Act::ObodyRange).id();
        m.run("list", &range, "", "", &mut list, 3);
        assert!(list.as_ref().unwrap().contains("7\t20 m"));
        m.run("pick", &range, "7", "", &mut list, 4);
        assert_eq!(state::obody_config().max_target_dist_m, 20.0);
        for n in 0..700 {
            state::save_named_new_preset(slot, &format!("3BA Imported Body Number {n:03}"), &BodyPreset::stock("x", BodyGender::Female), false).unwrap();
        }
        let n = pool().len();
        assert!(n >= 700);
        let all = Row::Act(Act::ObodyUseNone).id();
        m.run("act", &all, "", "", &mut list, 5);
        assert_eq!(state::obody_config().auto_distribute_blacklist.len(), n);
        let started = std::time::Instant::now();
        for tab in 0..TABS.len() {
            m.tab = tab;
            let text = write_state(Some(&m), None, false, &(0, String::new()));
            println!("tab {tab}: {} bytes", text.len());
        }
        println!("all tabs of {n} presets written in {:?}", started.elapsed());
        m.run("act", &Row::Act(Act::ObodyUseAll).id(), "", "", &mut list, 6);
        assert!(state::obody_config().auto_distribute_blacklist.is_empty());
        assert!(m.undo.is_empty());
    }

    /// With RACEMENU_SAMPLES set to a folder, what the menu would be sent is written there, for its own tests.
    /// It makes the mod's folder beside the test program, so run it from a copy, alone: `--ignored a_session`.
    #[cfg(not(feature = "standalone"))]
    #[test]
    #[ignore = "starts the mod's state and writes its folder"]
    fn a_session_edits_and_goes_back() {
        let root = state::init();
        for slot in LEADS {
            let gender = if slot.is_male() { BodyGender::Male } else { BodyGender::Female };
            state::set_ingame_draft(Some((slot, BodyPreset::stock("Test", gender))));
            SESSION.lock().unwrap().active_slot = slot;
            let saved = Shot::take(slot).unwrap();
            let mut m = Menu {
                mirror: false,
                slot,
                ped: 0,
                handle: 0,
                other_since: None,
                bared: false,
                her: None,
                tab: 0,
                search: String::new(),
                focus: None,
                start: saved.picks.clone(),
                saved,
                undo: Vec::new(),
                redo: Vec::new(),
                last_edit: None,
                trying: None,
                silent: 0,
            physics: None,
            };
            let mut list = None;
            let id = |name: &str| {
                let d = draft_of(slot).unwrap();
                let row = rows(slot).into_iter().map(|(r, _)| r).find(|&r| label(r, slot, &d).0 == name);
                row.unwrap_or_else(|| panic!("no {name}: {:?}", rows(slot).iter().map(|&(r, _)| label(r, slot, &d).0).collect::<Vec<_>>())).id()
            };
            let line = |m: &Menu, name: &str| {
                let text = write_state(Some(m), None, false, &(0, String::new()));
                let row = text.lines().find(|l| l.split('\t').nth(4) == Some(name)).map(str::to_owned);
                row.unwrap_or_else(|| panic!("no {name} in\n{text}"))
            };
            // She keeps what her top sets while her body is edited, so a slider that seems dead says why, once a drag.
            let own = breast_support::fit_of(r#"{"items": {"0x10": {"gcbreasts": 1.5, "sag": 0.2}}}"#, 0x10);
            let row = |key: &str| Row::Studio(0, outfit_menu::SHAPE.iter().find(|s| s.0 == key).unwrap().2);
            let said = |m: &Menu, key, now| m.held_by_clothes(row(key), &own, now);
            assert_eq!(said(&m, "gcbreasts", 100).is_some_and(|t| t.contains("its own Breasts.")), slot == CharacterSlot::Lucia);
            assert_eq!(said(&m, "sag", 100).is_some(), slot == CharacterSlot::Lucia);
            assert_eq!((said(&m, "weight", 100), m.held_by_clothes(row("sag"), &Default::default(), 100)), (None, None), "follows her body");
            m.last_edit = Some((row("sag").id(), 100));
            assert_eq!(said(&m, "sag", 200), None, "still the same drag");
            assert_eq!(said(&m, "sag", 100 + SAME_EDIT_MS).is_some(), slot == CharacterSlot::Lucia);
            m.last_edit = None;
            let (jaw, tan) = (id("Jaw Width"), id("Tanlines"));
            m.run("tab", "5", "", "", &mut list, 1_000);
            assert!(line(&m, "Jaw Width").contains("\tn\t\t0.00000\t"));
            m.run("step", &jaw, "1", "1", &mut list, 1_000);
            m.run("step", &jaw, "1", "1", &mut list, 1_100);
            assert_eq!(m.undo.len(), 1, "two quick steps are one edit");
            assert!(line(&m, "Jaw Width").contains("+2.0 mm\tn\tc"), "{}", line(&m, "Jaw Width"));
            m.run("tab", "3", "", "", &mut list, 5_000);
            m.run("set", &tan, "0.5", "", &mut list, 5_000);
            assert!(line(&m, "Tanlines").contains("\tn\tc\t0.50000"));
            assert_eq!(m.run("undo", "", "", "", &mut list, 6_000).as_deref(), Some("Undone: Tanlines"));
            assert!(line(&m, "Tanlines").contains("\tn\t\t0.00000"));
            assert_eq!(m.run("redo", "", "", "", &mut list, 7_000).as_deref(), Some("Done again: Tanlines"));
            assert!(line(&m, "Tanlines").contains("\tn\tc\t0.50000"));
            m.run("find", "jaw", "", "", &mut list, 8_000);
            let found = write_state(Some(&m), None, false, &(0, String::new()));
            assert_eq!(found.lines().filter(|l| l.starts_with("r\t")).count(), 4, "{found}");
            m.run("reset", &jaw, "", "", &mut list, 9_000);
            assert!(line(&m, "Jaw Width").contains("\tn\t\t0.00000\t"));
            m.run("undo", "", "", "", &mut list, 9_100);
            m.run("list", &id("Eye Color"), "", "", &mut list, 9_200);
            let eyes = list.take().unwrap();
            assert_eq!(eyes.lines().count(), EyeColor::ALL.len() + 1);

            assert!(eyes.starts_with(&format!("{}\t0\t{}.EyeColor\n", id("Eye Color"), slot.display_name())), "{eyes}");
            m.run("list", &id("Tanlines Style"), "", "", &mut list, 9_200);
            assert_eq!(list.take().unwrap().lines().next().unwrap().split('\t').count(), 2, "no pictures of these");

            // Trying choices on for their pictures leaves no trace.
            let (before, undo) = (Shot::take(slot), m.undo.len());
            let trying = |m: &Menu| {
                let text = write_state(Some(m), None, false, &(0, String::new()));
                text.lines().find_map(|l| l.strip_prefix("trying\t")).map(str::to_owned)
            };
            assert_eq!(trying(&m), None);
            for n in [3, 5] {
                assert_eq!(m.run("try", &id("Eye Color"), &n.to_string(), "", &mut list, 9_200), None);
                assert!(trying(&m).unwrap().starts_with(&format!("{n} ")));
            }
            m.run("ping", "", "", "", &mut list, 9_200);
            assert!(trying(&m).is_some() && Shot::take(slot) != before);
            m.run("try", &id("Tanlines"), "1", "", &mut list, 9_200);
            assert!(trying(&m).unwrap().starts_with("5 "), "only rows with pictures");
            m.run("tried", "", "", "", &mut list, 9_200);
            assert_eq!((Shot::take(slot), m.undo.len(), trying(&m)), (before.clone(), undo, None));
            m.run("try", &id("Eye Color"), "2", "", &mut list, 9_200);
            m.run("undo", "", "", "", &mut list, 9_200);
            m.run("redo", "", "", "", &mut list, 9_200);
            assert_eq!(Shot::take(slot), before, "another command ends it too");

            // Hairstyles are also only looked at, and a mod can ask what they are.
            m.run("show", &id("Eye Color"), "2", "", &mut list, 9_200);
            assert_eq!(trying(&m), None, "only hair");
            m.run("list", &id("Hairstyle"), "", "", &mut list, 9_200);
            let plain = list.take().unwrap();
            m.run("list", "hair", "pieces", "", &mut list, 9_200);
            let known = list.take().unwrap();
            assert_eq!(plain.lines().count(), known.lines().count());
            for (a, b) in plain.lines().zip(known.lines()).skip(1) {
                let f: Vec<_> = b.split('\t').collect();
                assert_eq!((a, f.len(), f[4].len()), (format!("{}\t{}", f[0], f[1]).as_str(), 6, 17), "{b}");
            }
            m.run("show", &id("Hairstyle"), "0", "", &mut list, 9_200);
            assert!(trying(&m).is_none_or(|t| t.starts_with("0 ")));
            m.run("tried", "", "", "", &mut list, 9_200);
            assert_eq!((Shot::take(slot), trying(&m)), (before.clone(), None));
            for t in 1..30 {
                hair_makeup::tick(9_200 + t * 1_000);
            }
            assert!(!hair_makeup::is_putting_on(), "the old hair is asked for once");

            // A ped that seems to be somebody else for a moment is no reason to stop.
            assert_eq!([1_000, 4_999, 5_000].map(|t| m.is_other_self(t)), [false, false, true]);

            // What the body window has too.
            let said = m.run("step", &id("Clothes Off"), "1", "1", &mut list, 9_201).unwrap();
            assert_eq!(said, format!("{}'s clothes can not come off now.", slot.display_name()));
            assert!(!m.bared);
            m.run("tab", "2", "", "", &mut list, 9_202);
            assert!(line(&m, "Hide Underwear").ends_with("\tOFF\tt\t"));
            m.run("step", &id("Hide Underwear"), "1", "1", &mut list, 9_203);
            assert!(line(&m, "Hide Underwear").ends_with("\tON\tt\t"));
            m.run("reset", &id("Hide Underwear"), "", "", &mut list, 9_204);
            assert!(line(&m, "Hide Underwear").ends_with("\tOFF\tt\t"));
            m.run("reset", &id("Hide Underwear"), "", "", &mut list, 9_204);
            assert!(!underwear::is_hidden(workout_lead(slot)));
            assert!(m.run("act", &id("Bottom Layer"), "", "", &mut list, 9_205).unwrap().ends_with("wears no bra, undies or bikini to use."));
            let open_now = || Marks::take().preset.1;
            let was_open = open_now();
            let said = m.run("act", &id("Open a Random Preset"), "", "", &mut list, 9_206).unwrap();
            assert!(said.starts_with("Open: ") && open_now() != was_open);
            assert_eq!(m.run("undo", "", "", "", &mut list, 9_207).as_deref(), Some("Undone: Open a Random Preset"));
            assert_eq!(open_now(), was_open);
            m.run("tab", "0", "", "", &mut list, 9_208);
            for (verb, name) in [("step", "Her Body Preset"), ("list", "Her Body Preset"), ("pick", "Her Body Preset"), ("step", "Her Clothes Off")] {
                assert!(line(&m, name).contains("\tNobody\t"));
                assert_eq!(m.run(verb, &id(name), "1", "1", &mut list, 9_209).as_deref(), Some(NOBODY));
            }
            assert!(list.is_none());

            // Saving: both halves under a new name, each with what belongs to it.
            assert!(m.undo.len() > 1);
            let said = m.run("act", &id("Save as New Face Preset"), &format!("{} Face", slot.display_name()), "", &mut list, 9_210).unwrap();
            assert_eq!(said, format!("Saved face preset: {} Face", slot.display_name()));
            assert!(m.undo.is_empty());
            let said = m.run("act", &id("Save as New Body Preset"), &format!("{} Body", slot.display_name()), "", &mut list, 9_220).unwrap();
            assert!(said.starts_with(&format!("Saved: {} Body.", slot.display_name())), "{said}");
            let mine = format!("{}_body", slot.display_name().to_lowercase());
            assert_eq!(Marks::take().preset.1.as_deref(), Some(&*mine));
            assert_eq!(state::assigned_slug(slot), "", "a new preset is not worn by itself");
            let mut files = Vec::new();
            let mut dirs = vec![root.clone()];
            while let Some(dir) = dirs.pop() {
                for e in std::fs::read_dir(dir).unwrap().flatten() {
                    if e.path().is_dir() { dirs.push(e.path()) } else { files.push(e.path()) }
                }
            }
            let read = |name: &str| {
                let p = files.iter().find(|p| p.file_name().is_some_and(|f| f == name));
                std::fs::read_to_string(p.unwrap_or_else(|| panic!("no {name} in {files:?}"))).unwrap()
            };
            assert!(read(&format!("{}_face.json", slot.display_name().to_lowercase())).contains("jaw_wm"));
            assert!(read(&format!("{}_body.json", slot.display_name().to_lowercase())).contains("tanlines"));

            // The physics presets: Lucia's alone, and undo goes on after they are saved.
            m.run("tab", "2", "", "", &mut list, 9_230);
            let of = |a: Act| Row::Act(a).id();
            if slot.is_male() {
                assert!(rows(slot).iter().all(|(r, _)| !matches!(r, Row::Act(a) if a.physics().is_some())));
            } else {
                let _p = physics_presets::tests::alone();
                let bounce = id("Butt Bounce");
                assert_eq!(m.run("step", &of(Act::ButtPhysics), "1", "1", &mut list, 9_231).unwrap(), "There is no preset yet: save one first.");
                m.run("set", &bounce, "1.5", "", &mut list, 9_240);
                assert!(line(&m, "Save as New Butt Physics Preset").ends_with("\ta\tg"));
                assert_eq!(m.run("act", &of(Act::NewButtPhysics), "Lively", "", &mut list, 9_250).unwrap(), "Saved: Lively.");
                assert_eq!(m.run("act", &of(Act::SaveButtPhysics), "", "", &mut list, 9_250).unwrap(), "Lively has no changes to save.");
                m.run("reset", &of(Act::ButtPhysics), "", "", &mut list, 11_000);
                assert_eq!(jiggle::config().butt, 1.0);
                assert!(line(&m, "Butt Physics Preset").contains("\tLively, changed\to\t"));
                m.run("list", &of(Act::ButtPhysics), "", "", &mut list, 12_000);
                assert_eq!(list.take().unwrap(), format!("{}\t0\n0\tAs It Is Now\n1\tLively\n", of(Act::ButtPhysics)));
                m.run("pick", &of(Act::ButtPhysics), "1", "", &mut list, 13_000);
                assert_eq!((jiggle::config().butt, m.undo.last().unwrap().0.as_str()), (1.5, "Butt Physics Preset"));
                m.run("pick", &of(Act::ButtPhysics), "0", "", &mut list, 13_100);
                assert_eq!(jiggle::config().butt, 1.0);
                m.run("step", &of(Act::ButtPhysics), "1", "1", &mut list, 15_000);
                assert_eq!(jiggle::config().butt, 1.5);
                assert_eq!(m.run("undo", "", "", "", &mut list, 16_000).as_deref(), Some("Undone: Butt Physics Preset"));
                assert_eq!(jiggle::config().butt, 1.0);
                assert!(std::fs::read_to_string(root.join("physics_presets.json")).unwrap().contains("Lively"));
                m.run("set", &bounce, "1.5", "", &mut list, 17_000);
                assert!(line(&m, "Delete Butt Physics Preset").ends_with("\tLively\ta\tq"));
                assert_eq!(m.run("act", &of(Act::DeleteButtPhysics), "", "", &mut list, 17_000).unwrap(), "Deleted: Lively. The sliders stay as they are.");
                assert_eq!(jiggle::config().butt, 1.5);
                assert!(m.run("act", &of(Act::SaveBreastPhysics), "", "", &mut list, 17_000).unwrap().starts_with("There is no preset open."));
                m.undo.clear();
            }

            // The bodies of the lead: each can be opened, changed, and saved without touching another one.
            let who = slot.display_name();
            let lead = workout_lead(slot);
            let starter = state::preset_list_for_slot(slot)
                .into_iter()
                .find(|(s, _)| !s.is_empty() && state::is_starter_slug(s))
                .unwrap();
            let clean_cfg = state::workout(lead);
            state::set_workout(lead, WorkoutConfig { enabled: false, muscular_preset: starter.0.clone(), ..clean_cfg });
            let act = |a: Act| Row::Act(a).id();
            let calves = |v: &str, m: &mut Menu, list: &mut Option<String>| {
                let slider = rows(slot).into_iter().map(|(r, _)| r).find(|r| matches!(r, Row::Studio(_, WardrobeRowKind::CalfBone))).unwrap();
                m.run("set", &slider.id(), v, "", list, 30_000);
            };
            let calf = |slug: &str| state::load_preset_by_slug(slug).unwrap().bones.calf_bone_scale;
            let (open, places) = (|| Marks::take().preset.1.unwrap(), || Place::ALL.map(|p| p.slug(slot)));

            // As the default: nothing was changed, so nothing is written but the place.
            m.run("tab", "0", "", "", &mut list, 10_000);
            let said = m.run("act", &act(Act::UseDefault), "", "", &mut list, 10_000).unwrap();
            assert_eq!(said, format!("{who} Body is {who}'s Default body now."));
            assert!(line(&m, "Open Body Preset").contains(&format!("\t{who} Body\t")), "{}", line(&m, "Open Body Preset"));
            assert!(line(&m, "Use as Default").contains(&format!("\t{who} Body\ta")));

            // The default body, made stronger, for the muscular place: a copy, and the default stays.
            calves("1.3", &mut m, &mut list);
            assert!(line(&m, "Save and Use as Muscular").contains(&starter.1));
            let was = calf(&mine);
            let said = m.run("act", &act(Act::UseMuscular), "", "", &mut list, 31_000).unwrap();
            assert!(said.starts_with(&format!("Saved as {who} Body Muscular. {who} Body stays as it was. It is {who}'s Muscular body now. Switch")), "{said}");
            assert_eq!(places()[..2], [mine.clone(), format!("{mine}_muscular")]);
            assert_eq!((calf(&mine), calf(&open())), (was, 1.3));

            // It is open now. Saving goes into the same preset, also for the place it is in already.
            calves("1.4", &mut m, &mut list);
            assert_eq!(m.run("act", &id("Save Body Preset"), "", "", &mut list, 32_000).unwrap().split(" Switch").next().unwrap(),
                format!("Saved: {who} Body Muscular. It is {who}'s Muscular body now."));
            calves("1.5", &mut m, &mut list);
            m.run("act", &act(Act::UseMuscular), "", "", &mut list, 33_000);
            assert_eq!((calf(&open()), open()), (1.5, format!("{mine}_muscular")));
            assert_eq!(places()[0], mine);

            // Another one of the presets that came with the mod, in two places: a save makes a copy that takes both.
            state::set_workout(lead, WorkoutConfig { enabled: true, fat_preset: starter.0.clone(), muscular_fat_preset: starter.0.clone(), ..state::workout(lead) });
            m.run("list", &id("Open Body Preset"), "", "", &mut list, 34_000);
            let presets = list.take().unwrap();
            let entry = presets.lines().skip(1).find(|l| l.contains(&starter.1)).unwrap();
            assert!(entry.ends_with(&format!("\t{} (Fat, Muscular + Fat)", starter.1)), "{entry}");
            m.run("pick", &id("Open Body Preset"), entry.split('\t').next().unwrap(), "", &mut list, 34_000);
            assert_eq!((open(), &places()[0]), (starter.0.clone(), &mine), "opening does not change what is worn");
            assert_eq!(m.run("act", &id("Save Body Preset"), "", "", &mut list, 34_000).unwrap(), format!("{} has no changes to save.", starter.1));
            m.run("undo", "", "", "", &mut list, 34_100);
            m.run("act", &act(Act::OpenFat), "", "", &mut list, 34_200);
            assert_eq!(open(), starter.0);
            assert_eq!(m.run("undo", "", "", "", &mut list, 34_300).as_deref(), Some("Undone: Open Fat"));
            assert_eq!(open(), format!("{mine}_muscular"));
            m.run("act", &act(Act::OpenFat), "", "", &mut list, 34_400);
            calves("1.2", &mut m, &mut list);
            let said = m.run("act", &id("Save Body Preset"), "", "", &mut list, 35_000).unwrap();
            assert!(said.ends_with(&format!("{} stays as it was. It is {who}'s Fat, Muscular + Fat body now.", starter.1)), "{said}");
            let copy = open();
            assert!(!state::is_starter_slug(&copy) && copy.ends_with("_custom"));
            assert_eq!(places(), [mine.clone(), format!("{mine}_muscular"), copy.clone(), copy.clone()]);
            // The two places part again: the change is for one of them.
            calves("1.1", &mut m, &mut list);
            m.run("act", &act(Act::UseBoth), "", "", &mut list, 36_000);
            assert_eq!((places()[2].clone(), calf(&copy), calf(&places()[3])), (copy.clone(), 1.2, 1.1));

            // Renamed and deleted, the places follow; what is worn stays.
            m.run("act", &act(Act::OpenFat), "", "", &mut list, 37_000);
            m.run("act", &id("Rename Body Preset"), &format!("{who} Soft"), "", &mut list, 37_100);
            assert_eq!(places()[..3], [mine.clone(), format!("{mine}_muscular"), format!("{}_soft", who.to_lowercase())]);
            let said = m.run("act", &id("Delete Body Preset"), "", "", &mut list, 37_200).unwrap();
            assert_eq!(said, format!("Preset deleted. {who} has no Fat preset now."));
            assert_eq!((open(), places()[2].as_str()), (mine.clone(), ""));
            assert!(m.run("act", &act(Act::OpenFat), "", "", &mut list, 37_300).unwrap().starts_with("There is no Fat preset yet."));

            // Going back leaves what was saved, and closing saves into the open preset only.
            calves("1.6", &mut m, &mut list);
            m.saved.restore(slot, &m.start, 38_000);
            assert_eq!((draft_of(slot).unwrap().bones.calf_bone_scale, places()[0].clone()), (was, mine.clone()));
            m.run("act", &act(Act::OpenMuscular), "", "", &mut list, 38_100);
            calves("1.7", &mut m, &mut list);
            save_body(slot, None).unwrap();
            assert_eq!((calf(&mine), calf(&format!("{mine}_muscular"))), (was, 1.7));
            assert_eq!(places()[0], mine);
            calves("1.6", &mut m, &mut list);
            m.run("step", &jaw, "1", "1", &mut list, 20_000);

            // The long list of characters says what each one is, and what does not fit gets no picture.
            char_mix::fill_for_tests();
            m.run("list", &id("Character Face"), "", "", &mut list, 40_000);
            let people = list.take().unwrap();
            let head: Vec<_> = people.lines().next().unwrap().split('\t').collect();
            assert_eq!((head.len(), head[3]), (4, KINDS.join("|").as_str()), "{head:?}");
            assert!(people.lines().count() > 1300);
            assert_eq!(people.lines().nth(1).unwrap().split('\t').count(), 2, "her own face is of no kind");
            let cop = people.lines().find(|l| l.contains("\tPolice Beach VB")).unwrap();
            assert!(cop.ends_with("\t4"), "{cop}");
            let (cop, _) = cop.split_once('\t').unwrap();
            m.run("try", &id("Character Face"), cop, "", &mut list, 40_100);
            assert_eq!(trying(&m), Some(format!("{cop} 1")));
            char_mix::fail_for_tests();
            assert_eq!(trying(&m), Some(format!("{cop} 2")));
            m.run("tried", "", "", "", &mut list, 40_200);

            if let Ok(dir) = std::env::var("RACEMENU_SAMPLES") {
                let write = |name: String, text: &str| std::fs::write(std::path::Path::new(&dir).join(name), text).unwrap();
                let who = slot.display_name().to_lowercase();
                write(format!("{who}-find.txt"), &found);
                write(format!("{who}-list.txt"), &eyes);
                write(format!("{who}-presets.txt"), &presets);
                write(format!("{who}-people.txt"), &people);
                for t in 0..TABS.len() {
                    m.run("tab", &t.to_string(), "", "", &mut list, 9_300);
                    write(format!("{who}-{t}.txt"), &write_state(Some(&m), None, false, &(0, String::new())));
                }
            }
        }
        state::set_ingame_draft(None);
    }

    /// What the menu without the body mod offers, and that it does nothing else when it is asked to.
    #[cfg(feature = "standalone")]
    #[test]
    #[ignore = "starts the mod's state and writes its folder"]
    fn a_standalone_session() {
        let root = state::init();
        for slot in LEADS {
            let gender = if slot.is_male() { BodyGender::Male } else { BodyGender::Female };
            state::set_ingame_draft(Some((slot, BodyPreset::stock("Test", gender))));
            SESSION.lock().unwrap().active_slot = slot;
            let saved = Shot::take(slot).unwrap();
            let mut m = Menu {
                mirror: false,
                slot, ped: 0, handle: 0, other_since: None, bared: false, her: None, tab: 0, search: String::new(),
                focus: None, start: saved.picks.clone(), saved, undo: Vec::new(), redo: Vec::new(), last_edit: None,
                trying: None, silent: 0, physics: None,
            };
            let mut list = None;
            for tab in 0..TABS.len() {
                m.run("tab", &tab.to_string(), "", "", &mut list, 100);
                let text = write_state(Some(&m), None, false, &(0, String::new()));
                assert!(text.contains("engine\talone\n") && text.contains("bare\t\n"), "{text}");
                assert!(text.lines().any(|l| l.starts_with("r\t")), "an empty tab: {}", TABS[tab].0);
                for l in text.lines().filter(|l| l.starts_with("r\t")) {
                    let low = l.to_lowercase();
                    let not = ["physics", "obody", "underwear", "clothes", "naked", "nude", "workout", "muscular", "fat body", "nipple", "swing"];
                    assert!(!not.iter().any(|w| low.contains(w)), "{l}");
                }
                if let Ok(to) = std::env::var("RACEMENU_SAMPLES") {
                    std::fs::write(format!("{to}/{}_{}_alone.txt", slot.display_name().to_lowercase(), TABS[tab].0.to_lowercase()), &text).unwrap();
                }
            }
            for a in [Act::Bare, Act::HideUnderwear, Act::BottomLayer, Act::ObodyRandom, Act::HerBody, Act::HerBare, Act::BreastPhysics, Act::UseFat] {
                let before = state::obody_config();
                for verb in ["act", "step", "list"] {
                    m.run(verb, &Row::Act(a).id(), "1", "1", &mut list, 200);
                    assert!(list.take().is_none_or(|l| l.lines().count() < 2), "{a:?} {verb}");
                }
                assert!(m.undo.is_empty() && before.auto_distribute == state::obody_config().auto_distribute, "{a:?}");
            }
            let id = |name: &str| {
                let d = draft_of(slot).unwrap();
                rows(slot).into_iter().map(|(r, _)| r).find(|&r| label(r, slot, &d).0 == name).unwrap_or_else(|| panic!("no {name}")).id()
            };
            // A slider, undo, a body of the lead's own, and that it is worn after "wear".
            let calf = id("Calf Bone");
            m.run("set", &calf, "1.4", "", &mut list, 1_000);
            assert_eq!(m.undo.len(), 1);
            m.run("undo", "", "", "", &mut list, 2_000);
            m.run("redo", "", "", "", &mut list, 2_100);
            m.run("act", &id("Save as New Body Preset"), &format!("My {}", slot.display_name()), "", &mut list, 3_000);
            let said = m.run("act", &Row::Act(Act::UseDefault).id(), "", "", &mut list, 3_100).unwrap();
            assert!(!said.contains("Default"), "{said}");
            let mine = Place::ALL[0].slug(slot);
            assert_eq!(mine, format!("my_{}", slot.display_name().to_lowercase()));
            m.run("set", &calf, "1.6", "", &mut list, 4_000);
            save_body(slot, None).unwrap();
            assert_eq!(state::load_preset_by_slug(&mine).unwrap().bones.calf_bone_scale, 1.6);
        }
        assert!(root.ends_with("racemenu"), "{root:?}");
        assert!(!root.join("obody.json").exists() && !root.join("physics.json").exists());
    }

    #[test]
    fn the_wardrobe_text_is_split() {
        let two = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(split_label("Lip Fullness: [====----] +10%"), two("Lip Fullness", "+10%"));
        assert_eq!(split_label("Eye Color: Green (L/R)"), two("Eye Color", "Green"));
        assert_eq!(split_label("Eyebrow Piercing (L): None (1/9)"), two("Eyebrow Piercing (L)", "None (1/9)"));
        assert_eq!(split_label("Body Preset: Bombshell [SAVED]"), two("Body Preset", "Bombshell [SAVED]"));
    }

    #[test]
    fn the_exports_carry_text_once() {
        // Reading alone is enough for the tick to look out for the wardrobe.
        *wire() = None;
        assert_eq!(unsafe { racemenu_read(0, &mut 0, [0u8; 4].as_mut_ptr(), 4) }, 0);
        assert!(wire().is_some());
        unsafe { racemenu_send(b"ping".as_ptr(), 4) };
        wire().as_mut().unwrap().out[1] = (7, "s3\t0\n0\tNone\n".to_owned());
        let (mut seen, mut small, mut room) = (0u32, [0u8; 4], [0u8; 64]);
        unsafe {
            assert_eq!(racemenu_read(1, &mut seen, small.as_mut_ptr(), small.len()), 12);
            assert_eq!(seen, 0);
            assert_eq!(racemenu_read(1, &mut seen, room.as_mut_ptr(), room.len()), 12);
            assert_eq!((seen, &room[..12]), (7, &b"s3\t0\n0\tNone\n"[..]));
            assert_eq!(racemenu_read(1, &mut seen, room.as_mut_ptr(), room.len()), 0);
            assert_eq!(racemenu_read(9, &mut seen, room.as_mut_ptr(), room.len()), 0);
        }
        assert_eq!(wire().as_mut().unwrap().commands.pop_front().as_deref(), Some("ping"));
    }
}
