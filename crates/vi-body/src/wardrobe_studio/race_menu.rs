//! The race menu: Body Studio's rows and the face shape sliders, edited anywhere in the world.
//!
//! This is the half without a picture. `racemenu.luau` draws the menu and reads the controller; `racemenu.asi` carries
//! its commands here and the state back, through the three exports at the end. Everything that touches the game or a
//! preset runs in [`tick`], on the script thread.
//!
//! A row does here exactly what it does in the wardrobe (`step_row`, `reset_single_row`, `commit_current_draft`, ...).
//! New here are the face shape rows, setting a value directly, choosing from a list, and undo.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use body_core::face_shape::{self, FACE_CONTROLS, How};

use super::*;
use crate::{face_mesh, obody_ui};

/// The menu's tabs, and under each one its headings in order. A heading belongs to one tab.
const TABS: &[(&str, &[&str])] = &[
    ("Presets", &["Body Preset", "Face Preset", "Everything"]),
    ("Character", &["Character Swap", "Skin Colour"]),
    ("Body", &["Chest", "Waist", "Hips and Butt", "Legs", "Shoulders and Back", "Arms", "Anatomy", "Motion", "Limits"]),
    ("Skin", &["Skin Details", "Body Hair"]),
    ("Head", &["Head", "Ears", "Neck"]),
    ("Face", &["Jaw", "Chin", "Cheeks", "Nose"]),
    ("Eyes", &["Eyes", "Brows", "Lashes"]),
    ("Mouth", &["Lips", "Mouth"]),
    ("Hair", &["Hair", "Facial Hair"]),
    ("Makeup", &["Makeup", "Lip Makeup", "Face Paint", "Nails"]),
    ("Piercings", &["Piercings"]),
    ("Tattoos", &["Tattoos"]),
    ("Workout", &["Workout"]),
];

/// Presses on one row closer together than this are one step of undo.
const SAME_EDIT_MS: u64 = 1_200;
const MOST_UNDO: usize = 60;
/// The menu asks for news all the time. After this many ticks without a word its script is gone.
const SILENT_TICKS: u32 = 900;
/// Things also change by themselves (a character that streams in), so the state is read again this often.
const REREAD_MS: u64 = 200;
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
        rows(slot).into_iter().map(|(r, _)| r).find(|r| r.id() == id)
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
        W::BreastBounce | W::ButtBounce | W::BounceSoftness | W::BounceSettling | W::ButtHeight => "Motion",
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
    })
}

/// Every row of the menu for this character with its heading, in the order of [`TABS`].
fn rows(slot: CharacterSlot) -> Vec<(Row, &'static str)> {
    let studio = rows_for_slot(slot).iter().enumerate();
    let studio = studio.filter_map(|(i, &r)| heading(r).map(|h| (Row::Studio(i, r), h)));
    let face = FACE_CONTROLS.iter().enumerate().map(|(i, c)| (Row::Face(i), c.section));
    let acts = [
        (Act::SaveBody, "Body Preset"),
        (Act::NewBody, "Body Preset"),
        (Act::RenameBody, "Body Preset"),
        (Act::DeleteBody, "Body Preset"),
        (Act::SaveFace, "Face Preset"),
        (Act::NewFace, "Face Preset"),
        (Act::RenameFace, "Face Preset"),
        (Act::DeleteFace, "Face Preset"),
        (Act::ResetAll, "Everything"),
        (Act::ClearMakeup, "Makeup"),
        (Act::RemoveHair, "Body Hair"),
    ];
    let mut all: Vec<_> = studio.chain(face).chain(acts.map(|(a, h)| (Row::Act(a), h))).collect();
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
        W::BounceSoftness => (&mut c.softness, 0.0, 1.0),
        W::BounceSettling => (&mut c.settling, 0.0, 1.0),
        W::ButtHeight => (&mut c.butt_height_mm, -25.0, 25.0),
        _ => return None,
    })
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
        W::PresetCycle => named(state::preset_list_for_slot(slot), &session(|s| &s.selected_slug)),
        W::FacePresetCycle => named(state::face_preset_list_for_slot(slot), &session(|s| &s.selected_face_slug)),
        W::Groom(cat) => {
            let (at, names) = hair_makeup::choices(cat);
            (at, names.into_iter().enumerate().collect())
        }
        W::CharFace => char_mix::choices(slot, MixChannel::Face),
        W::CharHair => char_mix::choices(slot, MixChannel::Hair),
        W::CharBody => char_mix::choices(slot, MixChannel::Body),
        W::WorkoutMuscular | W::WorkoutFat | W::WorkoutBoth => {
            let lead = workout_lead(slot);
            let mut c = state::workout(lead);
            let now = workout_slug(kind, &mut c)?.clone();
            named(state::preset_list_for_slot(lead), &now)
        }
        W::HeadEthnicity => all!(HeadEthnicity, x.head_ethnicity),
        W::BodySkinShade => all!(BodySkinShade, x.body_skin_shade),
        W::EyeColor => all!(EyeColor, x.eye_color),
        W::EyebrowColor => all!(HairColorChoice, x.eyebrow_color),
        W::LipPreset => all!(LipShapePreset, d.lips.preset),
        W::NormalTier => all!(NormalTier, d.normal_tier),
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

fn workout_slug(kind: WardrobeRowKind, c: &mut WorkoutConfig) -> Option<&mut String> {
    match kind {
        WardrobeRowKind::WorkoutMuscular => Some(&mut c.muscular_preset),
        WardrobeRowKind::WorkoutFat => Some(&mut c.fat_preset),
        WardrobeRowKind::WorkoutBoth => Some(&mut c.muscular_fat_preset),
        _ => None,
    }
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
        W::PresetCycle | W::FacePresetCycle => {
            let before = (to + list.len() - 1) % list.len();
            if let Ok(mut s) = SESSION.lock() {
                if kind == W::PresetCycle { s.preset_cycle_idx = before } else { s.face_preset_cycle_idx = before }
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
            let lead = workout_lead(slot);
            let mut c = state::workout(lead);
            if let (Some(slug), Some((new, _))) =
                (workout_slug(kind, &mut c), state::preset_list_for_slot(lead).into_iter().nth(to))
            {
                *slug = new;
                state::set_workout(lead, c);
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
        if self.marks.preset.1 != is.marks.preset.1 {
            state::assign_preset_slug(slot, self.marks.preset.1.clone().unwrap_or_default());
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

struct Menu {
    slot: CharacterSlot,
    ped: usize,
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
    silent: u32,
}

#[derive(Default)]
struct Wire {
    commands: VecDeque<String>,
    /// The state, the open list and where the body is, each with the number of its last change.
    out: [(u32, String); 3],
    notice: (u32, String),
    menu: Option<Menu>,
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

/// Script thread, every tick. `true`: the menu is open and the wardrobe has nothing to do.
pub(super) fn tick(now: u64, in_wardrobe: bool) -> bool {
    let (commands, mut menu, mut notice, next_read) = {
        let mut guard = wire();
        let Some(w) = guard.as_mut() else { return false };
        if w.menu.is_none() && w.commands.is_empty() {
            return false;
        }
        (std::mem::take(&mut w.commands), w.menu.take(), w.notice.clone(), w.next_read)
    };
    let busy = !commands.is_empty();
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
        }
    }
    for line in commands {
        let mut part = line.split('\t');
        let verb = part.next().unwrap_or_default();
        let (a, b, c) = (part.next().unwrap_or(""), part.next().unwrap_or(""), part.next().unwrap_or(""));
        match (verb, &mut menu) {
            ("open", None) => match Menu::open(in_wardrobe, now) {
                Ok(m) => menu = Some(m),
                Err(why) => say(why.to_owned()),
            },
            ("close", Some(_)) => {
                if let Some(m) = menu.take() {
                    m.close(a == "discard", now);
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
    let open = menu.is_some();
    if let Some(m) = &menu {
        m.live(now);
    }
    OPEN.store(open, Ordering::Release);
    let text = (busy || !open || now >= next_read).then(|| write_state(menu.as_ref(), &notice));
    let look = menu.as_ref().and_then(|m| write_look(m.ped));

    let mut guard = wire();
    let w = guard.get_or_insert_default();
    w.menu = menu;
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
        w.next_read = now + REREAD_MS;
    }
    open
}

impl Menu {
    fn open(in_wardrobe: bool, now: u64) -> Result<Self, &'static str> {
        if in_wardrobe || is_non_wardrobe_catalog_active(LAST_CATALOG.load(Ordering::Acquire)) {
            return Err("Leave the wardrobe or shop first.");
        }
        if obody_ui::is_open() {
            return Err("Close the body window first.");
        }
        if !state::is_enabled() {
            return Err("VI Body is switched off in the mod settings.");
        }
        let ped = rva::local_player_ped().filter(|&p| !rva::is_ped_dead_or_dying(p));
        let Some((ped, slot)) = ped.and_then(|p| rva::identify_ped(p).map(|s| (p, s))) else {
            return Err("Only for Lucia and Jason, once the game has loaded.");
        };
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
        Ok(Self {
            slot,
            ped,
            tab: 0,
            search: String::new(),
            focus: None,
            start: saved.picks.clone(),
            saved,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            silent: 0,
        })
    }

    fn must_close(&self, in_wardrobe: bool) -> Option<&'static str> {
        if in_wardrobe || is_non_wardrobe_catalog_active(LAST_CATALOG.load(Ordering::Acquire)) {
            Some("a wardrobe or shop was opened")
        } else if rva::local_player_ped() != Some(self.ped) || rva::identify_ped(self.ped) != Some(self.slot) {
            Some("the character changed")
        } else if rva::is_ped_dead_or_dying(self.ped) {
            Some("the character is down")
        } else if self.silent > SILENT_TICKS {
            Some("the menu's script stopped")
        } else {
            None
        }
    }

    fn close(self, discard: bool, now: u64) {
        if discard {
            self.saved.restore(self.slot, &self.start, now);
        }
        char_mix::end_session(self.slot);
        let marks = Marks::take();
        if marks.preset.2 {
            commit_current_draft(now, false);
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

    /// Every tick while it is open: a swapped character streams in, and mouth or arms open for what is looked at.
    fn live(&self, now: u64) {
        if char_mix::tick_pending_live_apply(self.ped, now) {
            refresh_all_labels(now);
        }
        use WardrobeRowKind as W;
        let row = match self.focus {
            Some(Row::Studio(_, k)) => Some(k),
            _ => None,
        };
        let channel = match row {
            Some(W::CharFace) => Some(MixChannel::Face),
            Some(W::CharHair) => Some(MixChannel::Hair),
            Some(W::CharBody) => Some(MixChannel::Body),
            _ => None,
        };
        if channel.is_some() {
            char_mix::tick_prefetch(self.slot, channel, now);
        }
        let teeth = matches!(self.focus, Some(Row::Face(i)) if FACE_CONTROLS[i].id.starts_with("teeth"));
        let teeth = teeth || row == Some(W::Groom(GroomCategory::TeethGrills));
        let arms = matches!(row, Some(W::ArmpitHairStyle | W::ArmpitHairColor));
        let bones_for = |on: bool| if on { rva::entity_skeleton(self.ped).into_iter().collect() } else { Vec::new() };
        face_lips::set_grills_preview(teeth, &bones_for(teeth), now);
        bones::set_armpit_preview(arms, &bones_for(arms), now);
    }

    /// Runs one command. The answer is a line for the player.
    fn run(&mut self, verb: &str, a: &str, b: &str, c: &str, list: &mut Option<String>, now: u64) -> Option<String> {
        let row = Row::from_id(a, self.slot);
        match verb {
            "tab" => {
                self.tab = a.parse::<usize>().unwrap_or(0).min(TABS.len() - 1);
                self.search.clear();
            }
            "find" => self.search = a.trim().to_lowercase(),
            "focus" => self.focus = row,
            "step" => {
                let dir = if b.starts_with('-') { -1.0 } else { 1.0 };
                self.step(row?, dir, c.parse().unwrap_or(1), now);
            }
            "set" => {
                let v = b.parse().ok().filter(|v: &f32| v.is_finite())?;
                self.set(row?, v, now);
            }
            "pick" => {
                let (row, to) = (row?, b.parse().ok()?);
                self.edit(row, now, |slot| choose(row, to, slot, now));
            }
            "list" => *list = Some(self.write_list(row)),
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
        let same = self.last_edit.as_ref().is_some_and(|(last, at)| *last == id && now.saturating_sub(*at) < SAME_EDIT_MS);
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
        match act {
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
            Act::SaveBody => commit_current_draft(now, false),
            Act::NewBody => save_named_new_preset(name, now),
            Act::RenameBody | Act::DeleteBody if !own_body => {
                return Some("The presets that came with the mod stay as they are. Save a new one first.".to_owned());
            }
            Act::RenameBody => apply_rename_custom_preset(&body, name, now),
            Act::DeleteBody => {
                if let Ok(mut s) = SESSION.lock() {
                    s.pending_delete_slug = Some(body);
                }
                delete_selected_custom_preset(now);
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
        if matches!(act, Act::SaveBody | Act::NewBody | Act::RenameBody | Act::DeleteBody) {
            self.saved.draft.apply_body_only_from(&is.draft);
            self.saved.draft.name = is.draft.name;
            self.saved.marks.preset = is.marks.preset;
        } else {
            let mut draft = is.draft;
            draft.apply_body_only_from(&self.saved.draft);
            draft.name = self.saved.draft.name.clone();
            self.saved.draft = draft;
            self.saved.marks.face = is.marks.face;
            (self.saved.picks, self.saved.mix) = (is.picks, is.mix);
        }
        Some(match act {
            Act::SaveBody | Act::NewBody | Act::RenameBody => format!("Saved body preset: {body}"),
            Act::SaveFace | Act::NewFace | Act::RenameFace => format!("Saved face preset: {face}"),
            _ => "Preset deleted.".to_owned(),
        })
    }

    fn write_list(&self, row: Option<Row>) -> String {
        let draft = draft_of(self.slot);
        let (Some(row @ Row::Studio(_, kind)), Some(draft)) = (row, draft) else { return String::new() };
        let Some((at, list)) = choices(kind, self.slot, &draft) else { return String::new() };
        let mut out = format!("{}\t{at}\n", row.id());
        for (n, name) in list {
            let _ = writeln!(out, "{n}\t{}", clean(&name));
        }
        out
    }
}

/// Names of the body and the face preset that are on.
fn names(s: &Shot) -> (String, String) {
    (s.draft.name.clone(), s.marks.face.2.clone().unwrap_or_else(|| "None".to_owned()))
}

/// Keeps tabs and line ends out of the fields.
fn clean(s: &str) -> String {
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
        Row::Act(a) => {
            let marks = Marks::take();
            let body = || save_target_name(slot, marks.preset.1.as_deref(), &d.name);
            let face = || face_save_target_name(slot, marks.face.1.as_deref(), marks.face.2.as_deref());
            let (name, value) = match a {
                Act::SaveBody => ("Save Body Preset", body()),
                Act::NewBody => ("Save as New Body Preset", String::new()),
                Act::RenameBody => ("Rename Body Preset", String::new()),
                Act::DeleteBody => ("Delete Body Preset", String::new()),
                Act::SaveFace => ("Save Face Preset", face()),
                Act::NewFace => ("Save as New Face Preset", String::new()),
                Act::RenameFace => ("Rename Face Preset", String::new()),
                Act::DeleteFace => ("Delete Face Preset", String::new()),
                Act::ResetAll => ("Reset Everything", String::new()),
                Act::ClearMakeup => ("Clear All Makeup", String::new()),
                Act::RemoveHair => ("Remove All Body Hair", String::new()),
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
    split_label(&format_row_label(kind, &view, d))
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
fn write_state(menu: Option<&Menu>, notice: &(u32, String)) -> String {
    let mut out = String::new();
    let mut put = |key: &str, value: &str| {
        let _ = writeln!(out, "{key}\t{}", clean(value));
    };
    put("open", if menu.is_some() { "1" } else { "0" });
    put("notice", &format!("{} {}", notice.0, notice.1));
    let Some(m) = menu else { return out };
    let Some(is) = Shot::take(m.slot) else { return out };
    let (body, face) = names(&is);
    put("lead", m.slot.display_name());
    put("body", &body);
    put("face", &face);
    put("body_changed", if is.marks.preset.2 { "1" } else { "0" });
    put("face_changed", if is.marks.face.3 { "1" } else { "0" });
    put("undo", m.undo.last().map_or("", |(n, _)| n));
    put("redo", m.redo.last().map_or("", |(n, _)| n));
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
    put("body_off", if m.slot.is_male() && !state::jason_body_enabled() { "1" } else { "0" });
    put("tabs", &TABS.iter().map(|t| t.0).collect::<Vec<_>>().join("|"));
    put("tab", &m.tab.to_string());
    put("find", &m.search);

    let (mut draft, mut saved) = (is.draft.clone(), m.saved.draft.clone());
    let skin_off = matches!(face_mesh::status(), face_mesh::Status::OtherHead | face_mesh::Status::NoRefresh);
    for (row, heading) in rows(m.slot) {
        if m.search.is_empty() && tab_of(heading) != m.tab {
            continue;
        }
        let (name, value) = label(row, m.slot, &draft);
        if !m.search.is_empty() {
            let place = format!("{} {heading} {name}", TABS[tab_of(heading)].0).to_lowercase();
            if !m.search.split_whitespace().all(|w| place.contains(w)) {
                continue;
            }
        }
        let n = number(row, &mut draft);
        let kind = match row {
            Row::Act(_) => 'a',
            _ if n.is_some() => 'n',
            Row::Studio(_, WardrobeRowKind::Uncapped | WardrobeRowKind::ArmHair | WardrobeRowKind::WorkoutBody) => 't',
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
        if matches!(row, Row::Act(Act::NewBody | Act::RenameBody | Act::NewFace | Act::RenameFace)) {
            flags.push('g');
        }
        if matches!(row, Row::Act(Act::DeleteBody | Act::DeleteFace | Act::ResetAll)) {
            flags.push('q');
        }
        let _ = write!(
            out,
            "r\t{}\t{}\t{heading}\t{}\t{}\t{kind}\t{flags}",
            row.id(),
            tab_of(heading),
            clean(&name),
            clean(&value)
        );
        if let Some(n) = n {
            let was = was.unwrap_or(n.value);
            let _ = write!(out, "\t{:.5}\t{:.5}\t{:.5}\t{:.5}\t{was:.5}", n.value, n.min, n.max, n.base);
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
    1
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
    let guard = wire();
    let Some((number, text)) = guard.as_ref().and_then(|w| w.out.get(what as usize)) else { return 0 };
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
            assert_eq!(shown + 11, rows_for_slot(slot).len());
        }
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
    /// With RACEMENU_SAMPLES set to a folder, what the menu would be sent is written there, for its own tests.
    /// It makes the mod's folder beside the test program, so run it from a copy, alone: `--ignored a_session`.
    #[test]
    #[ignore = "starts the mod's state and writes its folder"]
    fn a_session_edits_and_goes_back() {
        let root = state::init();
        for slot in LEADS {
            let gender = if slot.is_male() { BodyGender::Male } else { BodyGender::Female };
            state::set_ingame_draft(Some((slot, BodyPreset::stock("Test", gender))));
            let saved = Shot::take(slot).unwrap();
            let mut m = Menu {
                slot,
                ped: 0,
                tab: 0,
                search: String::new(),
                focus: None,
                start: saved.picks.clone(),
                saved,
                undo: Vec::new(),
                redo: Vec::new(),
                last_edit: None,
                silent: 0,
            };
            let mut list = None;
            let id = |name: &str| {
                let d = draft_of(slot).unwrap();
                let row = rows(slot).into_iter().map(|(r, _)| r).find(|&r| label(r, slot, &d).0 == name);
                row.unwrap_or_else(|| panic!("no {name}: {:?}", rows(slot).iter().map(|&(r, _)| label(r, slot, &d).0).collect::<Vec<_>>())).id()
            };
            let line = |m: &Menu, name: &str| {
                let text = write_state(Some(m), &(0, String::new()));
                let row = text.lines().find(|l| l.split('\t').nth(4) == Some(name)).map(str::to_owned);
                row.unwrap_or_else(|| panic!("no {name} in\n{text}"))
            };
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
            let found = write_state(Some(&m), &(0, String::new()));
            assert_eq!(found.lines().filter(|l| l.starts_with("r\t")).count(), 4, "{found}");
            m.run("reset", &jaw, "", "", &mut list, 9_000);
            assert!(line(&m, "Jaw Width").contains("\tn\t\t0.00000\t"));
            m.run("undo", "", "", "", &mut list, 9_100);
            m.run("list", &id("Eye Color"), "", "", &mut list, 9_200);
            let eyes = list.take().unwrap();
            assert_eq!(eyes.lines().count(), EyeColor::ALL.len() + 1);

            // Saving: both halves under a new name, each with what belongs to it.
            assert!(m.undo.len() > 1);
            let said = m.run("act", &id("Save as New Face Preset"), &format!("{} Face", slot.display_name()), "", &mut list, 9_210).unwrap();
            assert_eq!(said, format!("Saved face preset: {} Face", slot.display_name()));
            assert!(m.undo.is_empty());
            let said = m.run("act", &id("Save as New Body Preset"), &format!("{} Body", slot.display_name()), "", &mut list, 9_220).unwrap();
            assert_eq!(said, format!("Saved body preset: {} Body", slot.display_name()));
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
            m.run("step", &jaw, "1", "1", &mut list, 20_000);

            if let Ok(dir) = std::env::var("RACEMENU_SAMPLES") {
                let write = |name: String, text: &str| std::fs::write(std::path::Path::new(&dir).join(name), text).unwrap();
                let who = slot.display_name().to_lowercase();
                write(format!("{who}-find.txt"), &found);
                write(format!("{who}-list.txt"), &eyes);
                for t in 0..TABS.len() {
                    m.run("tab", &t.to_string(), "", "", &mut list, 9_300);
                    write(format!("{who}-{t}.txt"), &write_state(Some(&m), &(0, String::new())));
                }
            }
        }
        state::set_ingame_draft(None);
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
