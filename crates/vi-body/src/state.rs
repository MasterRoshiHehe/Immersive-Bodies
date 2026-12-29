//! Shared runtime state: preset store, hot-reload watcher, active per-character presets,
//! and dirty flags that trigger immediate live re-application on all tracked peds.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use body_core::{
    BodyGender, BodyPreset, BodyStore, CharacterAssignments, CharacterSlot, FacePreset,
    BodyPhysicsConfig, GarmentRefitConfig, LivePreviewPayload, MuscleGroup, NormalTier, ObodyConfig, SkinStage, WorkoutConfig,
    UnderwearConfig, WorkoutProgress, WorkoutSave,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NpcOverride {
    Preset(String),
    ForceVanilla,
}

#[derive(Clone, Debug)]
struct ObodyLivePreview {
    key: (usize, u32),
    /// `Some(preset)` = live-previewing preset; `None` = live-previewing Vanilla Stock.
    preset: Option<BodyPreset>,
    /// Display slug (empty for Vanilla Stock).
    slug: String,
}

struct RuntimeState {
    store: BodyStore,
    presets: BTreeMap<String, BodyPreset>,
    face_presets: BTreeMap<String, FacePreset>,
    assignments: CharacterAssignments,
    garment_refit: GarmentRefitConfig,
    obody_config: ObodyConfig,
    live_preview: Option<LivePreviewPayload>,
    /// Active in-game Wardrobe Body Studio draft (overrides the target character live while editing in-game!).
    ingame_draft: Option<(CharacterSlot, BodyPreset)>,
    /// Active OBody real-time preview while scrolling the native preset list window.
    obody_preview: Option<ObodyLivePreview>,
    /// Per-instance live OBody overrides keyed by `(ped_ptr, ent_handle)`.
    npc_overrides: HashMap<(usize, u32), NpcOverride>,
    /// Lucia's and Jason's, see `workout_index`.
    workouts: [Workout; 2],
    /// Of the settings files; the presets are watched on their own.
    last_fingerprint: u64,
}

#[derive(Clone, Default)]
struct Workout {
    cfg: WorkoutConfig,
    /// What the body shows now. The game's values are where it is heading (see `workout`).
    progress: WorkoutProgress,
    /// A preset just picked in the quick window, shown unmixed until it closes. Empty: the lead's own (default) preset.
    look: Option<String>,
    /// The stage of `progress`, for the skin map.
    stage: SkinStage,
}

pub const WORKOUT_LEADS: [CharacterSlot; 2] = [CharacterSlot::Lucia, CharacterSlot::Jason];

fn workout_index(slot: CharacterSlot) -> Option<usize> {
    WORKOUT_LEADS.iter().position(|&s| s == slot)
}

static STATE: OnceLock<Mutex<RuntimeState>> = OnceLock::new();
static GENERATION: AtomicU64 = AtomicU64::new(1);
static ENABLED: AtomicBool = AtomicBool::new(true);
static APPLY_TO_NPCS: AtomicBool = AtomicBool::new(true);
// Persisted by the host's native switch registry in mods.ini, independent of assignments.json.
static JASON_BODY_ENABLED: AtomicBool = AtomicBool::new(true);

fn default_body_root() -> PathBuf {
    if let Ok(p) = std::env::var(if crate::ALONE { "RACEMENU_DIR" } else { "VI_BODY_STUDIO_DIR" }) {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    let base = std::env::current_exe()
        .ok()
        .and_then(|exe| {
            let dir = exe.parent()?;
            if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin")) {
                dir.parent().map(PathBuf::from)
            } else {
                Some(dir.to_path_buf())
            }
        })
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("mods").join(if crate::ALONE { "racemenu" } else { "body_studio" })
}

pub fn store_root() -> PathBuf {
    if let Some(m) = STATE.get() {
        if let Ok(st) = m.lock() {
            return st.store.root().to_path_buf();
        }
    }
    default_body_root()
}

pub fn init() -> PathBuf {
    let root = default_body_root();
    let store = BodyStore::new(root.clone());
    if crate::ALONE {
        // No presets come with it: the list starts with the game's own body.
        let _ = std::fs::create_dir_all(root.join("presets"));
        let _ = std::fs::create_dir_all(root.join("face_presets"));
    } else if let Err(e) = store.ensure_initialized() {
        tracing::warn!("vi_body: store init warning: {e}");
    }
    tidy_presets(&store);
    let presets = store.load_all_presets();
    let face_presets = store.load_all_face_presets();
    let assignments = store.load_assignments();
    let garment_refit = store.load_garment_refit();
    crate::saved_look::set_keep_empty_slots(garment_refit.keep_empty_slots);
    let obody_config = store.load_obody_config();
    let live_preview = store.load_live_preview();
    if crate::ALONE {
        // These files are for the other mods.
    } else if let Err(e) = store
        .write_missing_settings()
        .and_then(|()| WORKOUT_LEADS.into_iter().try_for_each(|slot| store.save_preset_list(slot, &presets))) {
        tracing::warn!("vi_body: files for the phone menu not written: {e}");
    }
    let workouts = WORKOUT_LEADS.map(|slot| {
        let progress = store.load_workout_progress(slot).now;
        Workout {
            cfg: if crate::ALONE { WorkoutConfig { enabled: false, ..Default::default() } } else { store.load_workout(slot) },
            progress,
            look: None,
            stage: SkinStage::default().after(progress.muscle, progress.fat),
        }
    });
    let fp = store.settings_fingerprint();
    let watched = (store.clone(), store.presets_fingerprint());
    crate::jiggle::set_config(store.load_physics());
    crate::underwear::set_config(store.load_underwear().unwrap_or_default());

    ENABLED.store(assignments.enabled, Ordering::Release);
    APPLY_TO_NPCS.store(assignments.apply_to_npcs, Ordering::Release);

    let _ = STATE.set(Mutex::new(RuntimeState {
        store,
        presets,
        face_presets,
        assignments,
        garment_refit,
        obody_config,
        live_preview,
        ingame_draft: None,
        obody_preview: None,
        npc_overrides: HashMap::new(),
        workouts,
        last_fingerprint: fp,
    }));
    watch_presets(watched.0, watched.1);
    bump_generation();
    root
}

#[inline]
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

#[inline]
pub fn bump_generation() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
}

#[inline]
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Acquire)
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Release);
    if let Some(m) = STATE.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        st.assignments.enabled = on;
        let _ = st.store.save_assignments(&st.assignments);
        st.last_fingerprint = st.store.settings_fingerprint();
    }
    bump_generation();
}

#[inline]
pub fn apply_to_npcs() -> bool {
    APPLY_TO_NPCS.load(Ordering::Acquire)
}

pub fn set_apply_to_npcs(on: bool) {
    APPLY_TO_NPCS.store(on, Ordering::Release);
    if let Some(m) = STATE.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        st.assignments.apply_to_npcs = on;
        let _ = st.store.save_assignments(&st.assignments);
        st.last_fingerprint = st.store.settings_fingerprint();
    }
    bump_generation();
}

pub fn jason_body_enabled() -> bool {
    JASON_BODY_ENABLED.load(Ordering::Acquire)
}

pub fn set_jason_body_enabled(on: bool) {
    if JASON_BODY_ENABLED.swap(on, Ordering::AcqRel) != on {
        bump_generation();
    }
}

/// Presets read from disk, away from the game's own thread.
struct Read {
    /// `PRESETS_SAVED` before the files were looked at: what was saved here since then is not in them.
    saved: u64,
    presets: BTreeMap<String, BodyPreset>,
    face_presets: BTreeMap<String, FacePreset>,
}

/// How often the preset files are looked at.
const PRESETS_EVERY: std::time::Duration = std::time::Duration::from_secs(2);
/// Counts what this mod itself does to preset files.
static PRESETS_SAVED: AtomicU64 = AtomicU64::new(0);
static READ: Mutex<Option<Read>> = Mutex::new(None);

/// Looks for changed preset files all the time, on a thread of its own: with many presets that takes most of a frame.
fn watch_presets(store: BodyStore, mut seen: u64) {
    let watch = move || loop {
        std::thread::sleep(PRESETS_EVERY);
        if let Some(read) = changed_presets(&store, &mut seen) {
            *READ.lock().unwrap_or_else(|e| e.into_inner()) = Some(read);
        }
    };
    if let Err(e) = std::thread::Builder::new().name("vi_body presets".into()).spawn(watch) {
        tracing::warn!("vi_body: new presets are only seen after a restart: {e}");
    }
}

/// All presets, if a file of one is not as it was `seen`.
fn changed_presets(store: &BodyStore, seen: &mut u64) -> Option<Read> {
    let saved = PRESETS_SAVED.load(Ordering::Acquire);
    if store.presets_fingerprint() == *seen {
        return None;
    }
    tidy_presets(store);
    let now = store.presets_fingerprint();
    let read = Read { saved, presets: store.load_all_presets(), face_presets: store.load_all_face_presets() };
    // Saved here meanwhile: it is read again the next time.
    if PRESETS_SAVED.load(Ordering::Acquire) != saved {
        return None;
    }
    *seen = now;
    Some(read)
}

/// Takes presets that were read, unless they are what is known already or older than what was saved here since.
fn take_presets(st: &mut RuntimeState, read: Read) -> bool {
    if read.saved != PRESETS_SAVED.load(Ordering::Acquire) || (read.presets == st.presets && read.face_presets == st.face_presets) {
        return false;
    }
    (st.presets, st.face_presets) = (read.presets, read.face_presets);
    true
}

/// Picks up what other programs changed, such as `VI-BodySlide-Studio.exe`: the settings at once, presets within
/// a few seconds.
pub fn poll_hot_reload() -> bool {
    let Some(m) = STATE.get() else { return false };
    let Ok(mut st) = m.try_lock() else { return false };
    let read = READ.try_lock().ok().and_then(|mut r| r.take());
    let presets = read.is_some_and(|r| take_presets(&mut st, r));
    let fp = st.store.settings_fingerprint();
    let settings = fp != st.last_fingerprint;
    if !presets && !settings {
        return false;
    }
    if settings {
        st.last_fingerprint = fp;
        // A file caught half written changes nothing: it is read again when the writer is done.
        if let Some(a) = st.store.reload_assignments() {
            st.assignments = a;
        }
        st.garment_refit = st.store.load_garment_refit();
        crate::saved_look::set_keep_empty_slots(st.garment_refit.keep_empty_slots);
        st.obody_config = st.store.load_obody_config();
        st.live_preview = st.store.load_live_preview();
        if let Some(p) = st.store.reload_physics() {
            crate::jiggle::set_config(p);
        }
        if let Some(cfg) = st.store.load_underwear() {
            crate::underwear::set_config(cfg);
        }
        for (i, slot) in WORKOUT_LEADS.into_iter().enumerate() {
            if !crate::ALONE && let Some(w) = st.store.reload_workout(slot) {
                st.workouts[i].cfg = w;
            }
        }
        ENABLED.store(st.assignments.enabled, Ordering::Release);
        APPLY_TO_NPCS.store(st.assignments.apply_to_npcs, Ordering::Release);
    }
    if presets {
        save_preset_list(&st);
    }
    bump_generation();
    tracing::info!(
        "vi_body: hot-reloaded {}{}: {} body presets, {} face presets (live_preview={})",
        if settings { "settings " } else { "" },
        if presets { "presets" } else { "" },
        st.presets.len(),
        st.face_presets.len(),
        st.live_preview.is_some()
    );
    true
}

/// Sorts new files into the presets subfolders and turns BodySlide files into presets.
fn tidy_presets(store: &BodyStore) {
    let moved = store.sort_presets();
    if moved > 0 {
        tracing::info!("vi_body: moved {moved} files into presets\\female and presets\\male");
    }
    if crate::ALONE {
        return;
    }
    let (added, errors) = store.import_dropped_xml();
    for name in added {
        tracing::info!("vi_body: added preset {name:?} from a BodySlide file");
    }
    for e in errors {
        tracing::warn!("vi_body: BodySlide file not used: {e}");
    }
}

/// For the phone.
fn save_preset_list(st: &RuntimeState) {
    if crate::ALONE {
        return;
    }
    for slot in WORKOUT_LEADS {
        if let Err(e) = st.store.save_preset_list(slot, &st.presets) {
            tracing::warn!("vi_body: list of {}'s presets not written: {e}", slot.display_name());
        }
    }
}

/// Applies and saves the body physics settings (they are not part of any preset).
pub fn set_body_physics(cfg: BodyPhysicsConfig) {
    let cfg = cfg.sanitized();
    crate::jiggle::set_config(cfg);
    let Some(m) = STATE.get() else { return };
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(e) = st.store.save_physics(&cfg) {
        tracing::warn!("vi_body [physics]: settings not saved: {e}");
    }
    st.last_fingerprint = st.store.settings_fingerprint();
}

pub fn workout(slot: CharacterSlot) -> WorkoutConfig {
    read_workout(slot, |w| w.cfg.clone())
}

fn read_workout<T: Default>(slot: CharacterSlot, f: impl FnOnce(&Workout) -> T) -> T {
    let (Some(m), Some(i)) = (STATE.get(), workout_index(slot)) else { return T::default() };
    f(&m.lock().unwrap_or_else(|e| e.into_inner()).workouts[i])
}

/// Applies and saves the workout settings of a lead (they are not part of any preset).
pub fn set_workout(slot: CharacterSlot, cfg: WorkoutConfig) {
    let (Some(m), Some(i)) = (STATE.get(), workout_index(slot)) else { return };
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    st.workouts[i].cfg = cfg.sanitized();
    if let Err(e) = st.store.save_workout(slot, &st.workouts[i].cfg) {
        tracing::warn!("vi_body [workout]: settings not saved: {e}");
    }
    st.last_fingerprint = st.store.settings_fingerprint();
    drop(st);
    bump_generation();
}

pub fn workout_progress(slot: CharacterSlot) -> WorkoutProgress {
    read_workout(slot, |w| w.progress)
}

/// The body is written again only when `redraw` says the change is large enough to see.
pub fn set_workout_progress(slot: CharacterSlot, p: WorkoutProgress, redraw: bool) {
    let (Some(m), Some(i)) = (STATE.get(), workout_index(slot)) else { return };
    let new_map = {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        let w = &mut st.workouts[i];
        w.progress = p;
        let now = w.stage.after(p.muscle, p.fat);
        std::mem::replace(&mut w.stage, now) != now
    };
    if redraw || new_map {
        bump_generation();
    }
}

/// Shows a lead one preset by itself instead of the mix (`Some("")`: the default preset), or the mix again (`None`).
pub fn set_workout_look(slot: CharacterSlot, look: Option<&str>) {
    let (Some(m), Some(i)) = (STATE.get(), workout_index(slot)) else { return };
    let look = look.map(str::to_owned);
    let changed = {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        let changed = st.workouts[i].look != look;
        st.workouts[i].look = look;
        changed
    };
    if changed {
        bump_generation();
    }
}

/// What a lead's body is made of now, for the log.
pub fn workout_summary(slot: CharacterSlot) -> String {
    let (Some(m), Some(i)) = (STATE.get(), workout_index(slot)) else { return String::new() };
    let st = m.lock().unwrap_or_else(|e| e.into_inner());
    let w = &st.workouts[i];
    if !w.cfg.enabled {
        return "off".to_owned();
    }
    let ends = workout_ends(&st, slot, w.progress);
    let own = 1.0 - ends.iter().map(|e| e.share).sum::<f32>().min(1.0);
    let mut out = format!("{:.0}% default {:?}", own * 100.0, st.assignments.preset_for(slot));
    for e in ends {
        out += &format!(", {:.0}% {:?}", e.share * 100.0, e.slug);
    }
    if slot == CharacterSlot::Lucia {
        out += &format!(", keeps {:.0}% of the default breasts", w.cfg.default_breasts * 100.0);
    }
    out
}

fn store() -> Option<BodyStore> {
    STATE.get().map(|m| m.lock().unwrap_or_else(|e| e.into_inner()).store.clone())
}

pub fn save_underwear(cfg: &UnderwearConfig) {
    let Some(m) = STATE.get() else { return };
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(e) = st.store.save_underwear(cfg) {
        tracing::warn!("vi_body [underwear]: not saved: {e}");
    }
    st.last_fingerprint = st.store.settings_fingerprint();
}

pub fn body_root() -> Option<PathBuf> {
    store().map(|s| s.root().to_path_buf())
}

pub fn load_workout_save(slot: CharacterSlot) -> WorkoutSave {
    store().map(|s| s.load_workout_progress(slot)).unwrap_or_default()
}

pub fn store_workout_save(slot: CharacterSlot, p: &WorkoutSave) {
    if let Some(Err(e)) = store().map(|s| s.save_workout_progress(slot, p)) {
        tracing::warn!("vi_body [workout]: progress not saved: {e}");
    }
}

pub fn garment_refit() -> GarmentRefitConfig {
    let Some(m) = STATE.get() else {
        return GarmentRefitConfig::default();
    };
    m.lock()
        .map(|st| st.garment_refit.clone())
        .unwrap_or_default()
}

/// Merges a character slot's assigned Body Preset + independent Face Preset.
/// - If both are assigned, starts from the Body Preset and overlays the Face Preset's face fields.
/// - If only a Body Preset is assigned, returns it as-is (100% backward compatible with legacy presets).
/// - If only a Face Preset is assigned (body is Vanilla Stock), returns a stock BodyPreset with
///   the Face Preset's face fields applied so facepaint/lips/eyebrow color still render live.
fn merge_slot_preset(st: &RuntimeState, slot: CharacterSlot, is_male: bool) -> Option<BodyPreset> {
    let body_slug = st.assignments.preset_for(slot);
    let body = (!body_slug.is_empty())
        .then(|| {
            st.presets
                .get(body_slug)
                .filter(|p| p.is_compatible_with_gender(is_male))
                .cloned()
        })
        .flatten();
    let face_slug = st.assignments.face_preset_for(slot);
    let face = (!face_slug.is_empty())
        .then(|| {
            st.face_presets
                .get(face_slug)
                .filter(|f| f.is_compatible_with_gender(is_male))
        })
        .flatten();

    match (body, face) {
        (Some(mut b), Some(f)) => {
            b.apply_face_from(f);
            Some(b)
        }
        (Some(b), None) => Some(b),
        (None, Some(f)) => {
            let mut b = BodyPreset::stock(
                "Vanilla Stock",
                if is_male {
                    BodyGender::Male
                } else {
                    BodyGender::Female
                },
            );
            b.apply_face_from(f);
            Some(b)
        }
        (None, None) => None,
    }
}

/// Resolves the effective `BodyPreset` for a given character slot (`Mandy`, `Vicky`, `Lucia`, `Jason`).
/// Priority: (1) Active in-game Body Studio draft -> (2) Desktop Live Preview -> (3) Assigned Body + Face preset.
pub fn effective_preset(slot: CharacterSlot) -> Option<BodyPreset> {
    if !is_enabled() {
        return None;
    }
    let st = STATE.get()?.lock().unwrap_or_else(|e| e.into_inner());
    resolve_slot_preset(&st, slot)
}

/// Keep editors and saves on the original draft. Only the render copy loses body overrides.
pub fn render_preset(slot: CharacterSlot) -> Option<BodyPreset> {
    if !is_enabled() {
        return None;
    }
    let st = STATE.get()?.lock().unwrap_or_else(|e| e.into_inner());
    // Without per-piece fixes: the skin tier and details follow the lead's own body.
    render_slot_preset_with(&st, slot, jason_body_enabled(), false)
}

fn render_slot_preset(st: &RuntimeState, slot: CharacterSlot, jason_enabled: bool) -> Option<BodyPreset> {
    render_slot_preset_with(st, slot, jason_enabled, true)
}

fn render_slot_preset_with(st: &RuntimeState, slot: CharacterSlot, jason_enabled: bool, piece_fixes: bool) -> Option<BodyPreset> {
    let mut preset = match workout_body(st, slot) {
        Some(p) => p,
        None => resolve_slot_preset(st, slot)?,
    };
    if slot == CharacterSlot::Jason && !jason_enabled {
        preset.clear_body_to_stock();
    }
    // Per-piece fixes (garment_fixes.json) on the worn clothes, never while this body is being edited.
    if piece_fixes && !is_being_edited(st, slot) {
        crate::garment_fixes::limit_body(slot, &mut preset);
    }
    (!preset.is_vanilla_passthrough()).then_some(preset)
}

/// `true` while an editor shows this lead's body as it is being changed.
pub(crate) fn is_edited(slot: CharacterSlot) -> bool {
    STATE.get().is_some_and(|m| is_being_edited(&m.lock().unwrap_or_else(|e| e.into_inner()), slot))
}

fn is_being_edited(st: &RuntimeState, slot: CharacterSlot) -> bool {
    st.ingame_draft.as_ref().is_some_and(|(s, _)| *s == slot)
        || st.live_preview.as_ref().is_some_and(|lp| lp.active && lp.target == slot)
}

/// A lead's body between the lead's own preset and the workout presets. Only ever a render copy: the editor and every save keep
/// working on the preset itself, and while a body is being edited it is shown as it is.
fn workout_body(st: &RuntimeState, slot: CharacterSlot) -> Option<BodyPreset> {
    let editing = st.ingame_draft.as_ref().is_some_and(|(s, _)| *s == slot)
        || st.live_preview.as_ref().is_some_and(|lp| lp.active && lp.target == slot);
    let w = &st.workouts[workout_index(slot)?];
    if !w.cfg.enabled || editing {
        return None;
    }
    let own = || {
        merge_slot_preset(st, slot, slot.is_male())
            .unwrap_or_else(|| BodyPreset::stock("Vanilla Stock", if slot.is_male() { BodyGender::Male } else { BodyGender::Female }))
    };
    if let Some(look) = &w.look {
        let p = st.presets.get(look).filter(|p| p.is_compatible_with(slot))?;
        let mut body = own();
        body.blend_body_towards(&[(p, 1.0)]);
        return Some(body);
    }
    let mut body = workout_mix(st, slot, w.progress, own())?;
    // The maps are Lucia's. `Auto` leaves what the presets ask for.
    let maps = &w.cfg.skin_maps;
    if slot == CharacterSlot::Lucia && maps.on && w.stage.map(maps) != NormalTier::Auto {
        body.normal_tier = w.stage.map(maps);
    }
    // Gym training: each muscle group has come its own way.
    let Some(groups) = w.progress.groups.filter(|g| g.on) else { return Some(body) };
    let mut mixes: Vec<(f32, BodyPreset)> = Vec::new();
    for (group, muscle) in MuscleGroup::ALL.into_iter().zip(groups.shown) {
        // Muscles that are equally far, most of them until she is in shape, share one mix.
        let at = mixes.iter().position(|(m, _)| *m == muscle).unwrap_or_else(|| {
            let part = WorkoutProgress { muscle, ..w.progress };
            mixes.push((muscle, workout_mix(st, slot, part, own()).unwrap_or_else(own)));
            mixes.len() - 1
        });
        body.take_muscles_from(&mixes[at].1, group);
    }
    Some(body)
}

/// `own` moved towards the workout presets as far as `progress` says. `None`: no preset has a share.
fn workout_mix(st: &RuntimeState, slot: CharacterSlot, progress: WorkoutProgress, own: BodyPreset) -> Option<BodyPreset> {
    let w = &st.workouts[workout_index(slot)?];
    let ends = workout_ends(st, slot, progress);
    if ends.is_empty() {
        return None;
    }
    let blend = |default_breasts: f32| {
        let shares: Vec<_> = ends
            .iter()
            .map(|e| (e.preset, if e.muscular { e.share * (1.0 - default_breasts) } else { e.share }))
            .collect();
        let mut body = own.clone();
        body.blend_body_towards(&shares);
        body
    };
    let mut body = blend(0.0);
    if !slot.is_male() {
        // A muscular preset often has smaller breasts: they follow it less far than the rest of the body does.
        body.take_breasts_from(&blend(w.cfg.default_breasts));
    }
    if ends.iter().any(|e| e.muscular) {
    }
    Some(body)
}

struct WorkoutPart<'a> {
    slug: &'a str,
    preset: &'a BodyPreset,
    share: f32,
    muscular: bool,
}

/// The workout presets in the mix at `progress`.
fn workout_ends(st: &RuntimeState, slot: CharacterSlot, progress: WorkoutProgress) -> Vec<WorkoutPart<'_>> {
    let Some(w) = workout_index(slot).map(|i| &st.workouts[i]) else { return Vec::new() };
    let end = |slug: &str, share: f32, muscular: bool| {
        st.presets
            .get_key_value(slug)
            .filter(|(_, p)| share > 0.0 && p.is_compatible_with(slot))
            .map(|(slug, preset)| WorkoutPart { slug, preset, share, muscular })
    };
    let WorkoutProgress { muscle, fat, .. } = progress;
    // With a preset of its own for "strong and heavy", each of the four presets is a corner of the space between them.
    let both = end(&w.cfg.muscular_fat_preset, muscle * fat, true);
    let shared = if both.is_some() { muscle * fat } else { 0.0 };
    [
        end(&w.cfg.muscular_preset, muscle - shared, true),
        end(&w.cfg.fat_preset, fat - shared, false),
        both,
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn resolve_slot_preset(st: &RuntimeState, slot: CharacterSlot) -> Option<BodyPreset> {
    if let Some((draft_slot, ref p)) = st.ingame_draft {
        if draft_slot == slot && p.is_compatible_with(slot) {
            return Some(p.clone());
        }
    }
    if let Some(ref lp) = st.live_preview {
        if lp.active && lp.target == slot && lp.preset.is_compatible_with(slot) {
            return Some(lp.preset.clone());
        }
    }
    merge_slot_preset(st, slot, slot.is_male())
}

/// Returns `[("", "Vanilla Stock (Off)")]` plus ONLY presets compatible with `slot`'s gender:
/// - `Jason` (male): strictly Male presets (never Female presets).
/// - `Lucia` / `Mandy` / `Vicky` (female): strictly Female presets (never Male presets).
pub fn preset_list_for_slot(slot: CharacterSlot) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), "Vanilla Stock (Off)".to_owned())];
    if let Some(m) = STATE.get() {
        let st = m.lock().unwrap_or_else(|e| e.into_inner());
        for (slug, p) in &st.presets {
            if p.is_compatible_with(slot) {
                out.push((slug.clone(), p.name.clone()));
            }
        }
    }
    out
}

pub fn assigned_slug(slot: CharacterSlot) -> String {
    STATE
        .get()
        .map(|m| {
            let st = m.lock().unwrap_or_else(|e| e.into_inner());
            st.assignments.preset_for(slot).to_owned()
        })
        .unwrap_or_default()
}

pub fn load_preset_by_slug(slug: &str) -> Option<BodyPreset> {
    let m = STATE.get()?;
    let st = m.lock().unwrap_or_else(|e| e.into_inner());
    st.presets.get(slug).cloned()
}

pub fn assign_preset_slug(slot: CharacterSlot, slug: String) {
    if let Some(m) = STATE.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        if !slug.is_empty() {
            if let Some(p) = st.presets.get(&slug) {
                if !p.is_compatible_with(slot) {
                    tracing::warn!(
                        "vi_body [blocked]: refused incompatible preset {slug:?} ({:?}) for {}",
                        p.gender,
                        slot.display_name()
                    );
                    return;
                }
            }
        }
        st.assignments.set_preset(slot, slug.clone());
        if let Err(e) = st.store.save_assignments(&st.assignments) {
            tracing::warn!("vi_body: failed to save assignments.json: {e}");
        } else {
            tracing::info!("vi_body [saved]: slot={} preset_slug={slug:?}", slot.display_name());
        }
        st.last_fingerprint = st.store.settings_fingerprint();
    }
    bump_generation();
}

pub fn clear_ingame_draft_for(slot: CharacterSlot) {
    if let Some(m) = STATE.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        if st.ingame_draft.as_ref().is_some_and(|(s, _)| *s == slot) {
            st.ingame_draft = None;
        }
    }
    bump_generation();
}

pub fn set_ingame_draft(draft: Option<(CharacterSlot, BodyPreset)>) {
    if let Some(m) = STATE.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        st.ingame_draft = draft;
    }
    bump_generation();
}

pub fn get_ingame_draft() -> Option<(CharacterSlot, BodyPreset)> {
    STATE.get().and_then(|m| {
        let st = m.lock().unwrap_or_else(|e| e.into_inner());
        st.ingame_draft.clone()
    })
}

/// Returns `true` if `slug` is one of the built-in starter presets shipped with VICBBE.
pub fn is_starter_slug(slug: &str) -> bool {
    if slug.is_empty() || crate::ALONE {
        return slug.is_empty();
    }
    body_core::builtin_starter_presets()
        .iter()
        .any(|(s, _)| s == slug)
}

/// Computes the next unused numbered custom preset name for `slot`
/// (e.g. `"Lucia Preset 1"`, `"Lucia Preset 2"`, ...).
#[allow(dead_code)]
pub fn next_new_preset_name(slot: CharacterSlot) -> String {
    let prefix = format!("{} Preset", slot.display_name());
    if let Some(m) = STATE.get() {
        let st = m.lock().unwrap_or_else(|e| e.into_inner());
        for n in 1..=999u32 {
            let candidate = format!("{prefix} {n}");
            let slug = body_core::slugify(&candidate);
            if !st.presets.contains_key(&slug) {
                return candidate;
            }
        }
    }
    format!("{prefix} 1")
}

/// Saves `preset` under `<slug>.json`, assigns it to `slot` as its auto-load preset,
/// and clears any temporary draft override.
pub fn save_and_assign_preset(slot: CharacterSlot, preset: &BodyPreset) -> Result<String, String> {
    let m = STATE.get().ok_or_else(|| "state not initialized".to_owned())?;
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    let mut to_save = preset.clone();
    to_save.gender = if slot.is_male() {
        body_core::BodyGender::Male
    } else {
        body_core::BodyGender::Female
    };
    let slug = body_core::slugify(&to_save.name);
    commit_preset(&mut st, PresetFile::Body(Some(&to_save)), None, &slug, Some(slot), None)?;
    drop(st);
    bump_generation();
    Ok(slug)
}

/// Writes `preset` into the user's own preset `slug`. What each character wears stays as it is.
pub fn overwrite_custom_preset(slug: &str, preset: &BodyPreset) -> Result<(), String> {
    if is_starter_slug(slug) {
        return Err("built-in starter presets cannot be changed".to_owned());
    }
    let m = STATE.get().ok_or_else(|| "state not initialized".to_owned())?;
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    commit_preset(&mut st, PresetFile::Body(Some(preset)), Some(slug), slug, None, None)?;
    drop(st);
    bump_generation();
    Ok(())
}

/// The name a new preset called `base` would get: with a number if it is taken.
pub fn free_preset_name(base: &str) -> String {
    let Some(m) = STATE.get() else { return base.to_owned() };
    let st = m.lock().unwrap_or_else(|e| e.into_inner());
    available_name(base, None, |key| is_starter_slug(key) || st.presets.contains_key(key))
        .map_or_else(|_| base.to_owned(), |(name, _)| name)
}

/// Sanitizes a user-typed preset name (strips control chars and Scaleform markup tags `< > ~`,
/// collapses whitespace, and caps length at 32 characters).
pub fn sanitize_preset_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| !c.is_control() && !matches!(c, '<' | '>' | '~' | '\0'))
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.chars().take(32).collect()
}

fn available_name(
    base: &str,
    old: Option<&str>,
    taken: impl Fn(&str) -> bool,
) -> Result<(String, String), String> {
    for n in 1..=999 {
        let name = if n == 1 { base.to_owned() } else { format!("{base} {n}") };
        let key = body_core::slugify(&name);
        if !key.is_empty() && (Some(key.as_str()) == old || !taken(&key)) {
            return Ok((name, key));
        }
    }
    Err("All numbered names are taken. Choose a different preset name.".to_owned())
}

enum PresetFile<'a> {
    Body(Option<&'a BodyPreset>),
    Face(Option<&'a FacePreset>),
}

// Stage the destination first, then commit references, then remove the old
// file. Keep live state untouched until every required operation succeeds.
// Empty destination means deletion. A new preset has no original key.
fn commit_preset(
    st: &mut RuntimeState,
    file: PresetFile<'_>,
    old: Option<&str>,
    new: &str,
    slot: Option<CharacterSlot>,
    model: Option<u64>,
) -> Result<(), String> {
    let face = matches!(file, PresetFile::Face(_));
    let replace = old.filter(|s| *s != new);
    let mut assignments = st.assignments.clone();
    let mut config = st.obody_config.clone();
    let mut write_config = false;
    let mut write_assignments = false;
    if let Some(from) = old {
        let exists = if face { st.face_presets.contains_key(from) } else { st.presets.contains_key(from) };
        if !exists { return Err(format!("Preset {from:?} no longer exists")); }
    }
    if let Some(from) = replace {
        for target in CharacterSlot::ALL {
            if face && assignments.face_preset_for(target) == from {
                assignments.set_face_preset(target, new.to_owned());
                write_assignments = true;
            } else if !face && assignments.preset_for(target) == from {
                assignments.set_preset(target, new.to_owned());
                write_assignments = true;
            }
        }
        if !face {
            config.npc_model_assignments.retain(|_, slug| {
                if slug != from { return true; }
                write_config = true;
                if new.is_empty() { return false; }
                *slug = new.to_owned();
                true
            });
            config.auto_distribute_blacklist.retain_mut(|slug| {
                if !slug.eq_ignore_ascii_case(from) { return true; }
                write_config = true;
                if new.is_empty() { return false; }
                *slug = new.to_owned();
                true
            });
        }
    }
    if let Some(slot) = slot {
        if face { assignments.set_face_preset(slot, new.to_owned()); }
        else { assignments.set_preset(slot, new.to_owned()); }
        write_assignments = true;
    }
    if let Some(model) = model {
        if model == 0 { return Err("No persistent model key for this target".into()); }
        config.set_preset_for_model(model, Some(new.to_owned()));
        write_config = true;
    }
    let remove = |key: &str| -> Result<(), String> {
        if face { st.store.delete_face_preset(key)?; }
        else { st.store.delete_preset(key)?; }
        Ok(())
    };
    match file {
        PresetFile::Body(Some(p)) => { st.store.save_preset(new, p)?; }
        PresetFile::Face(Some(p)) => { st.store.save_face_preset(new, p)?; }
        _ => debug_assert!(new.is_empty()),
    }
    let mut config_saved = false;
    let mut assignments_saved = false;
    let commit = (|| -> Result<(), String> {
        if write_config {
            st.store.save_obody_config(&config)?;
            config_saved = true;
        }
        if write_assignments {
            st.store.save_assignments(&assignments)?;
            assignments_saved = true;
        }
        if let Some(from) = replace { remove(from)?; }
        Ok(())
    })();
    if let Err(error) = commit {
        let mut failures = Vec::new();
        if assignments_saved {
            if let Err(e) = st.store.save_assignments(&st.assignments) { failures.push(e); }
        }
        if config_saved {
            if let Err(e) = st.store.save_obody_config(&st.obody_config) { failures.push(e); }
        }
        // On rollback failure either set of links may still be on disk.
        // Keep both files in that case so neither set can dangle.
        if !new.is_empty() && failures.is_empty() {
            let cleanup = match file {
                PresetFile::Body(_) if st.presets.contains_key(new) =>
                    st.store.save_preset(new, &st.presets[new]).map(|_| ()),
                PresetFile::Face(_) if st.face_presets.contains_key(new) =>
                    st.store.save_face_preset(new, &st.face_presets[new]).map(|_| ()),
                _ => remove(new),
            };
            if let Err(e) = cleanup { failures.push(e); }
        }
        return if failures.is_empty() { Err(error) }
            else { Err(format!("{error}. Rollback incomplete: {}", failures.join(", "))) };
    }

    st.assignments = assignments;
    st.obody_config = config;
    if let Some(from) = replace.filter(|_| !face) {
        for (i, lead) in WORKOUT_LEADS.into_iter().enumerate() {
            let mut cfg = st.workouts[i].cfg.clone();
            for slug in [&mut cfg.muscular_preset, &mut cfg.fat_preset, &mut cfg.muscular_fat_preset] {
                if slug == from {
                    *slug = new.to_owned();
                }
            }
            if cfg != st.workouts[i].cfg {
                // The preset itself is already renamed or gone, so a failed write only leaves a name that matches nothing.
                if let Err(e) = st.store.save_workout(lead, &cfg) {
                    tracing::warn!("vi_body [workout]: settings not saved: {e}");
                }
                st.workouts[i].cfg = cfg;
            }
        }
    }
    if let Some(from) = replace {
        if face {
            st.face_presets.remove(from);
        } else {
            st.presets.remove(from);
            st.npc_overrides.retain(|_, ov| {
                if let NpcOverride::Preset(slug) = ov {
                    if slug == from {
                        if new.is_empty() { return false; }
                        *slug = new.to_owned();
                    }
                }
                true
            });
            if st.obody_preview.as_ref().is_some_and(|p| p.slug == from) {
                st.obody_preview = None;
            }
        }
    }
    match file {
        PresetFile::Body(Some(p)) => { st.presets.insert(new.to_owned(), p.clone()); }
        PresetFile::Face(Some(p)) => { st.face_presets.insert(new.to_owned(), p.clone()); }
        _ => {}
    }
    if !face {
        save_preset_list(st);
    }
    PRESETS_SAVED.fetch_add(1, Ordering::AcqRel);
    st.last_fingerprint = st.store.settings_fingerprint();
    Ok(())
}

/// Creates a brand-new custom preset with a user-chosen name (falling back to
/// `"<Character> Preset N"` if empty) from `preset`, writes it to
/// `mods/body_studio/presets/<slug>.json`, adds it to the live preset list,
/// and assigns it as `slot`'s auto-load preset. Never overwrites starter or
/// unrelated existing presets on slug collision (appends ` 2`, ` 3`, ...).
pub fn save_named_new_preset_and_assign(
    slot: CharacterSlot,
    requested_name: &str,
    preset: &BodyPreset,
) -> Result<(String, String), String> {
    save_named_new_preset(slot, requested_name, preset, true)
}

/// The same; `assign`: whether it also becomes the body `slot` wears.
pub fn save_named_new_preset(
    slot: CharacterSlot,
    requested_name: &str,
    preset: &BodyPreset,
    assign: bool,
) -> Result<(String, String), String> {
    let m = STATE.get().ok_or_else(|| "state not initialized".to_owned())?;
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());

    let clean = sanitize_preset_name(requested_name);
    let base_name = if clean.is_empty() || body_core::slugify(&clean).is_empty() {
        let prefix = format!("{} Preset", slot.display_name());
        let mut fallback = format!("{prefix} 1");
        for n in 1..=999u32 {
            let cand = format!("{prefix} {n}");
            let cand_slug = body_core::slugify(&cand);
            if !st.presets.contains_key(&cand_slug) && !is_starter_slug(&cand_slug) {
                fallback = cand;
                break;
            }
        }
        fallback
    } else {
        clean
    };

    let (new_name, slug) = available_name(&base_name, None, |key| is_starter_slug(key) || st.presets.contains_key(key))?;
    let mut to_save = preset.clone();
    to_save.name = new_name.clone();
    to_save.author = "Custom (In-Game)".to_owned();
    to_save.gender = if slot.is_male() {
        BodyGender::Male
    } else {
        BodyGender::Female
    };
    if to_save.description.trim().is_empty()
        || to_save.description.starts_with("Neutral baseline")
    {
        to_save.description = format!("Custom body preset created in-game for {}.", slot.display_name());
    }
    commit_preset(&mut st, PresetFile::Body(Some(&to_save)), None, &slug, assign.then_some(slot), None)?;
    drop(st);
    bump_generation();
    Ok((slug, new_name))
}

/// Creates a brand-new numbered custom preset (`"<Character> Preset N"`) from `preset`.
pub fn save_new_preset_and_assign(
    slot: CharacterSlot,
    preset: &BodyPreset,
) -> Result<(String, String), String> {
    save_named_new_preset_and_assign(slot, "", preset)
}

/// Creates a brand-new named custom body preset from `preset`, writes it to
/// `mods/body_studio/presets/<slug>.json`, adds it to the live preset list, and persists the
/// assignment for either a story character (`assignments.json`) or an NPC model (`obody.json`).
/// Never overwrites built-in starter presets or existing presets on slug collision (` 2`, ` 3`, ...).
pub fn save_named_new_preset_for_target(
    story_slot: Option<CharacterSlot>,
    model_key: u64,
    target_label: &str,
    requested_name: &str,
    preset: &BodyPreset,
) -> Result<(String, String), String> {
    let m = STATE.get().ok_or_else(|| "state not initialized".to_owned())?;
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());

    let clean = sanitize_preset_name(requested_name);
    let base_name = if clean.is_empty() || body_core::slugify(&clean).is_empty() {
        let raw_prefix = story_slot
            .map(|s| s.display_name().to_owned())
            .unwrap_or_else(|| target_label.replace(" (You)", ""));
        let prefix_clean = sanitize_preset_name(&raw_prefix);
        let prefix = if prefix_clean.is_empty() {
            "OBody Preset".to_owned()
        } else {
            format!("{prefix_clean} Preset")
        };
        let mut fallback = format!("{prefix} 1");
        for n in 1..=999u32 {
            let cand = format!("{prefix} {n}");
            let cand_slug = body_core::slugify(&cand);
            if !st.presets.contains_key(&cand_slug) && !is_starter_slug(&cand_slug) {
                fallback = cand;
                break;
            }
        }
        fallback
    } else {
        clean
    };

    let (new_name, slug) = available_name(&base_name, None, |key| is_starter_slug(key) || st.presets.contains_key(key))?;
    let is_male = story_slot.is_some_and(|s| s.is_male());
    let mut to_save = preset.clone();
    to_save.name = new_name.clone();
    to_save.author = "Custom (OBody)".to_owned();
    to_save.gender = if is_male {
        BodyGender::Male
    } else {
        BodyGender::Female
    };
    if to_save.description.trim().is_empty()
        || to_save.description.starts_with("Neutral baseline")
    {
        to_save.description = format!("Custom body preset saved in-game via VI OBody for {target_label}.");
    }

    commit_preset(&mut st, PresetFile::Body(Some(&to_save)), None, &slug, story_slot, story_slot.is_none().then_some(model_key))?;
    if let Some(slot) = story_slot {
        if st.ingame_draft.as_ref().is_some_and(|(s, _)| *s == slot) {
            st.ingame_draft = None;
        }
    }
    drop(st);
    bump_generation();
    Ok((slug, new_name))
}

/// Renames a user-created custom preset on disk & in memory (never touches built-in starters),
/// updating all character and OBody assignments cleanly. Returns `(new_slug, final_name)`.
pub fn rename_custom_preset(
    old_slug: &str,
    requested_name: &str,
    slot: CharacterSlot,
    updated_preset: Option<&BodyPreset>,
) -> Result<(String, String), String> {
    if old_slug.is_empty() || is_starter_slug(old_slug) {
        return Err("built-in starter presets cannot be renamed".to_owned());
    }
    let clean = sanitize_preset_name(requested_name);
    if clean.is_empty() || body_core::slugify(&clean).is_empty() {
        return Err("preset name cannot be empty".to_owned());
    }
    let m = STATE.get().ok_or_else(|| "state not initialized".to_owned())?;
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    let mut preset = updated_preset
        .cloned()
        .or_else(|| st.presets.get(old_slug).cloned())
        .ok_or_else(|| format!("preset {old_slug:?} not found"))?;

    let (new_name, new_slug) = available_name(&clean, Some(old_slug), |key| is_starter_slug(key) || st.presets.contains_key(key))?;
    preset.name = new_name.clone();
    preset.gender = if slot.is_male() {
        BodyGender::Male
    } else {
        BodyGender::Female
    };
    commit_preset(&mut st, PresetFile::Body(Some(&preset)), Some(old_slug), &new_slug, Some(slot), None)?;
    drop(st);
    bump_generation();
    Ok((new_slug, new_name))
}

/// Deletes a user-created custom preset from disk & memory (never deletes built-in starters).
/// Any character or OBody model assigned to `slug` is cleanly reset to Vanilla Stock (`""`).
pub fn delete_custom_preset(slug: &str) -> Result<bool, String> {
    if slug.is_empty() || is_starter_slug(slug) {
        return Ok(false);
    }
    let m = STATE.get().ok_or_else(|| "state not initialized".to_owned())?;
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    if !st.presets.contains_key(slug) {
        return Ok(false);
    }
    commit_preset(&mut st, PresetFile::Body(None), Some(slug), "", None, None)?;
    drop(st);
    bump_generation();
    Ok(true)
}

// =================================================================================================
// Independent Face Presets (`mods/body_studio/face_presets/<slug>.json`)
// =================================================================================================

/// Returns `[("", "None (Keep Current)")]` plus ONLY Face Presets compatible with `slot`'s gender.
pub fn face_preset_list_for_slot(slot: CharacterSlot) -> Vec<(String, String)> {
    let mut out = vec![(String::new(), "None (Keep Current)".to_owned())];
    if let Some(m) = STATE.get() {
        let st = m.lock().unwrap_or_else(|e| e.into_inner());
        for (slug, fp) in &st.face_presets {
            if fp.is_compatible_with(slot) {
                out.push((slug.clone(), fp.name.clone()));
            }
        }
    }
    out
}

pub fn assigned_face_slug(slot: CharacterSlot) -> String {
    STATE
        .get()
        .map(|m| {
            let st = m.lock().unwrap_or_else(|e| e.into_inner());
            st.assignments.face_preset_for(slot).to_owned()
        })
        .unwrap_or_default()
}

/// Returns the full saved `FacePreset.grooming` map (`slot_hex -> item_hex:variant_hex`) for
/// `slot`'s assigned gender-compatible `FacePreset` (or empty map if none assigned).
pub fn assigned_face_grooming(slot: CharacterSlot) -> BTreeMap<String, String> {
    let Some(m) = STATE.get() else {
        return BTreeMap::new();
    };
    let st = m.lock().unwrap_or_else(|e| e.into_inner());
    let slug = st.assignments.face_preset_for(slot);
    if slug.is_empty() {
        return BTreeMap::new();
    }
    let Some(fp) = st.face_presets.get(slug) else {
        return BTreeMap::new();
    };
    if !fp.is_compatible_with_gender(slot.is_male()) {
        return BTreeMap::new();
    }
    fp.grooming.clone()
}

/// Returns the saved `(char_face_key, char_hair_key, char_body_key)` from `slot`'s assigned
/// gender-compatible `FacePreset` (if any).
pub fn assigned_face_char_mix(slot: CharacterSlot) -> (Option<String>, Option<String>, Option<String>) {
    let Some(m) = STATE.get() else {
        return (None, None, None);
    };
    let st = m.lock().unwrap_or_else(|e| e.into_inner());
    let slug = st.assignments.face_preset_for(slot);
    if slug.is_empty() {
        return (None, None, None);
    }
    let Some(fp) = st.face_presets.get(slug) else {
        return (None, None, None);
    };
    if !fp.is_compatible_with_gender(slot.is_male()) {
        return (None, None, None);
    }
    (
        fp.char_face_key.clone(),
        fp.char_hair_key.clone(),
        fp.char_body_key.clone(),
    )
}

/// Returns the saved `SLOT_SKINTONE` (`0x2B7F_9BC8`) `(item, variant)` from `slot`'s assigned
/// `FacePreset` (if any), so `vi_body` can keep the user's chosen skin tone pinned across
/// clothing changes, outfit swaps, ped rebuilds, and game restarts.
pub fn assigned_face_skin_tone(slot: CharacterSlot) -> Option<(u32, u32)> {
    let parse_hex = |s: &str| -> Option<u32> {
        let t = s.trim();
        let hex = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
        u32::from_str_radix(hex, 16).ok()
    };
    let m = STATE.get()?;
    let st = m.lock().unwrap_or_else(|e| e.into_inner());
    let slug = st.assignments.face_preset_for(slot);
    if slug.is_empty() {
        return None;
    }
    let fp = st.face_presets.get(slug)?;
    if !fp.is_compatible_with_gender(slot.is_male()) {
        return None;
    }
    for (k, v) in &fp.grooming {
        if parse_hex(k) == Some(crate::body_details::SLOT_SKINTONE) {
            let mut parts = v.split(':');
            let item = parts.next().and_then(parse_hex)?;
            if item == 0 {
                return None;
            }
            let var = parts.next().and_then(parse_hex).filter(|&x| x != 0).unwrap_or(0x44E2_1C90);
            return Some((item, var));
        }
    }
    None
}

pub fn load_face_preset_by_slug(slug: &str) -> Option<FacePreset> {
    if slug.is_empty() {
        return None;
    }
    let m = STATE.get()?;
    let st = m.lock().unwrap_or_else(|e| e.into_inner());
    st.face_presets.get(slug).cloned()
}

pub fn assign_face_preset_slug(slot: CharacterSlot, slug: String) {
    if let Some(m) = STATE.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        if !slug.is_empty() {
            if let Some(fp) = st.face_presets.get(&slug) {
                if !fp.is_compatible_with(slot) {
                    tracing::warn!(
                        "vi_body [blocked]: refused incompatible face preset {slug:?} ({:?}) for {}",
                        fp.gender,
                        slot.display_name()
                    );
                    return;
                }
            }
        }
        st.assignments.set_face_preset(slot, slug.clone());
        if let Err(e) = st.store.save_assignments(&st.assignments) {
            tracing::warn!("vi_body: failed to save assignments.json: {e}");
        } else {
            tracing::info!(
                "vi_body [saved]: slot={} face_preset_slug={slug:?}",
                slot.display_name()
            );
        }
        st.last_fingerprint = st.store.settings_fingerprint();
    }
    bump_generation();
}

/// Saves `face` under `face_presets/<slug>.json` and assigns it to `slot` as its auto-load Face Preset.
pub fn save_and_assign_face_preset(slot: CharacterSlot, face: &FacePreset) -> Result<String, String> {
    let m = STATE.get().ok_or_else(|| "state not initialized".to_owned())?;
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    let mut to_save = face.clone();
    to_save.gender = if slot.is_male() {
        BodyGender::Male
    } else {
        BodyGender::Female
    };
    let slug = body_core::slugify(&to_save.name);
    commit_preset(&mut st, PresetFile::Face(Some(&to_save)), None, &slug, Some(slot), None)?;
    drop(st);
    bump_generation();
    Ok(slug)
}

/// Creates a brand-new named Face Preset (falling back to `"<Character> Face N"` if empty),
/// writes it to `mods/body_studio/face_presets/<slug>.json`, and assigns it to `slot`.
pub fn save_named_new_face_preset_and_assign(
    slot: CharacterSlot,
    requested_name: &str,
    face: &FacePreset,
) -> Result<(String, String), String> {
    let m = STATE.get().ok_or_else(|| "state not initialized".to_owned())?;
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());

    let clean = sanitize_preset_name(requested_name);
    let base_name = if clean.is_empty() || body_core::slugify(&clean).is_empty() {
        let prefix = format!("{} Face", slot.display_name());
        let mut fallback = format!("{prefix} 1");
        for n in 1..=999u32 {
            let cand = format!("{prefix} {n}");
            let cand_slug = body_core::slugify(&cand);
            if !st.face_presets.contains_key(&cand_slug) {
                fallback = cand;
                break;
            }
        }
        fallback
    } else {
        clean
    };

    let (new_name, slug) = available_name(&base_name, None, |key| st.face_presets.contains_key(key))?;
    let mut to_save = face.clone();
    to_save.name = new_name.clone();
    to_save.author = "Custom (In-Game)".to_owned();
    to_save.gender = if slot.is_male() {
        BodyGender::Male
    } else {
        BodyGender::Female
    };
    if to_save.description.trim().is_empty() {
        to_save.description = format!("Custom face preset created in-game for {}.", slot.display_name());
    }
    commit_preset(&mut st, PresetFile::Face(Some(&to_save)), None, &slug, Some(slot), None)?;
    drop(st);
    bump_generation();
    Ok((slug, new_name))
}

/// Renames an existing Face Preset on disk & in memory, updating all character face assignments.
pub fn rename_face_preset(
    old_slug: &str,
    requested_name: &str,
    slot: CharacterSlot,
    updated_face: Option<&FacePreset>,
) -> Result<(String, String), String> {
    if old_slug.is_empty() {
        return Err("no face preset selected".to_owned());
    }
    let clean = sanitize_preset_name(requested_name);
    if clean.is_empty() || body_core::slugify(&clean).is_empty() {
        return Err("face preset name cannot be empty".to_owned());
    }
    let m = STATE.get().ok_or_else(|| "state not initialized".to_owned())?;
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    let mut face = updated_face
        .cloned()
        .or_else(|| st.face_presets.get(old_slug).cloned())
        .ok_or_else(|| format!("face preset {old_slug:?} not found"))?;

    let (new_name, new_slug) = available_name(&clean, Some(old_slug), |key| st.face_presets.contains_key(key))?;
    face.name = new_name.clone();
    face.gender = if slot.is_male() {
        BodyGender::Male
    } else {
        BodyGender::Female
    };
    commit_preset(&mut st, PresetFile::Face(Some(&face)), Some(old_slug), &new_slug, Some(slot), None)?;
    drop(st);
    bump_generation();
    Ok((new_slug, new_name))
}

/// Deletes a custom Face Preset from disk & memory, clearing any character assignments to it.
pub fn delete_face_preset(slug: &str) -> Result<bool, String> {
    if slug.is_empty() {
        return Ok(false);
    }
    let m = STATE.get().ok_or_else(|| "state not initialized".to_owned())?;
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    if !st.face_presets.contains_key(slug) {
        return Ok(false);
    }
    commit_preset(&mut st, PresetFile::Face(None), Some(slug), "", None, None)?;
    drop(st);
    bump_generation();
    Ok(true)
}

// =================================================================================================
// OBody Real-Time NPC Switcher & World Auto-Distribution State
// =================================================================================================

pub fn obody_config() -> ObodyConfig {
    let Some(m) = STATE.get() else {
        return ObodyConfig::default();
    };
    m.lock()
        .map(|st| st.obody_config.clone())
        .unwrap_or_default()
}

pub fn update_obody_config(mut f: impl FnMut(&mut ObodyConfig)) {
    if let Some(m) = STATE.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut st.obody_config);
        if let Err(e) = st.store.save_obody_config(&st.obody_config) {
            tracing::warn!("vi_body: failed to save obody.json: {e}");
        }
        st.last_fingerprint = st.store.settings_fingerprint();
    }
    bump_generation();
}

/// Lists all installed female-compatible CBBE presets `(slug, display_name)` sorted alphabetically.
pub fn preset_list_for_gender(is_male: bool) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(m) = STATE.get() {
        let st = m.lock().unwrap_or_else(|e| e.into_inner());
        for (slug, p) in &st.presets {
            if p.is_compatible_with_gender(is_male) {
                out.push((slug.clone(), p.name.clone()));
            }
        }
    }
    out
}

/// Deterministic SplitMix64 selection for OBody World Auto-Distribution across installed female presets.
pub fn pick_auto_distribute_slug(
    handle: u32,
    model_key: u64,
    presets: &BTreeMap<String, BodyPreset>,
    blacklist: &[String],
) -> Option<String> {
    // Hundreds of presets may be left out: looked up, not searched one by one for each.
    let out: std::collections::HashSet<String> = blacklist.iter().map(|b| b.to_ascii_lowercase()).collect();
    let eligible: Vec<&String> = presets
        .iter()
        .filter(|(slug, p)| {
            p.is_compatible_with_gender(false)
                && !p.is_vanilla_passthrough()
                && (out.is_empty() || !out.contains(&slug.to_ascii_lowercase()))
        })
        .map(|(slug, _)| slug)
        .collect();
    if eligible.is_empty() {
        return None;
    }
    let mut z = model_key ^ ((handle as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    let idx = (z as usize) % eligible.len();
    Some(eligible[idx].clone())
}

/// Sets or clears the live OBody preview while browsing the native preset list window.
#[allow(dead_code)]
pub fn set_obody_preview(key: (usize, u32), slug: Option<&str>) {
    if let Some(m) = STATE.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        let (preset, slug_str) = match slug {
            Some(s) if !s.is_empty() => (st.presets.get(s).cloned(), s.to_owned()),
            _ => (None, String::new()),
        };
        st.obody_preview = Some(ObodyLivePreview {
            key,
            preset,
            slug: slug_str,
        });
    }
    bump_generation();
}

pub fn clear_obody_preview() {
    let changed = if let Some(m) = STATE.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        st.obody_preview.take().is_some()
    } else {
        false
    };
    if changed {
        bump_generation();
    }
}

/// Commits a per-instance live OBody override (`Some(slug)` = preset, `None` = explicit Vanilla Stock).
pub fn set_npc_instance_override(key: (usize, u32), slug: Option<String>) {
    if let Some(m) = STATE.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        match slug {
            Some(s) if !s.is_empty() => {
                st.npc_overrides.insert(key, NpcOverride::Preset(s));
            }
            _ => {
                st.npc_overrides.insert(key, NpcOverride::ForceVanilla);
            }
        }
    }
    bump_generation();
}

#[allow(dead_code)]
pub fn get_npc_instance_override(key: (usize, u32)) -> Option<NpcOverride> {
    STATE.get().and_then(|m| {
        let st = m.lock().unwrap_or_else(|e| e.into_inner());
        st.npc_overrides.get(&key).cloned()
    })
}

pub fn restore_npc_instance_override(key: (usize, u32), prev: Option<NpcOverride>) {
    if let Some(m) = STATE.get() {
        let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
        match prev {
            Some(v) => {
                st.npc_overrides.insert(key, v);
            }
            None => {
                st.npc_overrides.remove(&key);
            }
        }
    }
    bump_generation();
}

/// Removes stale per-instance overrides for despawned NPCs.
pub fn retain_live_npc_overrides(live_keys: &[(usize, u32)]) {
    if let Some(m) = STATE.get() {
        if let Ok(mut st) = m.try_lock() {
            if !st.npc_overrides.is_empty() {
                st.npc_overrides.retain(|k, _| live_keys.contains(k));
            }
        }
    }
}

/// Persists a preset slug for a model (`CharacterSlot` for Lucia/Mandy/Vicky/Jason, or `obody.json`
/// `npc_model_assignments` keyed by `model_key64` for strippers and ambient archetypes).
pub fn save_preset_for_target(
    story_slot: Option<CharacterSlot>,
    model_key: u64,
    slug: Option<String>,
) -> Result<(), String> {
    let m = STATE.get().ok_or_else(|| "state not initialized".to_owned())?;
    let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(key) = slug.as_deref().filter(|key| !key.is_empty()) {
        let preset = st.presets.get(key).ok_or_else(|| "Preset no longer available".to_owned())?;
        if !preset.is_compatible_with_gender(story_slot.is_some_and(|s| s.is_male())) {
            return Err("Preset incompatible with this character".into());
        }
    }
    if let Some(slot) = story_slot {
        let mut assignments = st.assignments.clone();
        assignments.set_preset(slot, slug.unwrap_or_default());
        st.store.save_assignments(&assignments)?;
        st.assignments = assignments;
        if st.ingame_draft.as_ref().is_some_and(|(s, _)| *s == slot) {
            st.ingame_draft = None;
        }
    } else {
        if model_key == 0 { return Err("No persistent model key for this target".into()); }
        let mut config = st.obody_config.clone();
        config.set_preset_for_model(model_key, slug);
        st.store.save_obody_config(&config)?;
        st.obody_config = config;
    }
    st.last_fingerprint = st.store.settings_fingerprint();
    drop(st);
    bump_generation();
    Ok(())
}

/// Returns the currently active preset slug (or `""` for Vanilla Stock) for display in the OBody UI.
pub fn active_slug_for_ped(
    ped: usize,
    handle: u32,
    model_key: u64,
    is_male: bool,
    is_player: bool,
    story_slot: Option<CharacterSlot>,
) -> String {
    let Some(m) = STATE.get() else {
        return String::new();
    };
    let st = m.lock().unwrap_or_else(|e| e.into_inner());
    let key = (ped, handle);
    if let Some(ref pv) = st.obody_preview {
        if pv.key == key {
            return pv.slug.clone();
        }
    }
    if let Some(ov) = st.npc_overrides.get(&key).filter(|_| !is_player || story_slot.is_none()) {
        return match ov {
            NpcOverride::Preset(s) => s.clone(),
            NpcOverride::ForceVanilla => String::new(),
        };
    }
    if let Some(slot) = story_slot {
        let s = st.assignments.preset_for(slot);
        if !s.is_empty()
            && st
                .presets
                .get(s)
                .is_some_and(|p| p.is_compatible_with_gender(is_male))
        {
            return s.to_owned();
        }
        return String::new();
    }
    if let Some(s) = st.obody_config.preset_for_model(model_key) {
        if st
            .presets
            .get(s)
            .is_some_and(|p| p.is_compatible_with_gender(is_male))
        {
            return s.to_owned();
        }
    }
    if !is_male && !is_player && story_slot.is_none() && st.obody_config.auto_distribute {
        if let Some(s) = pick_auto_distribute_slug(
            handle,
            model_key,
            &st.presets,
            &st.obody_config.auto_distribute_blacklist,
        ) {
            return s;
        }
    }
    String::new()
}

/// Returns the saved/persistent preset slug for a model/character (ignoring transient per-instance overrides).
pub fn saved_slug_for_target(story_slot: Option<CharacterSlot>, model_key: u64) -> String {
    let Some(m) = STATE.get() else {
        return String::new();
    };
    let st = m.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = story_slot {
        return st.assignments.preset_for(slot).to_owned();
    }
    st.obody_config
        .preset_for_model(model_key)
        .unwrap_or("")
        .to_owned()
}

/// Resolves the effective `BodyPreset` for ANY live humanoid ped (protagonist, story NPC, stripper, or ambient NPC).
/// Enforces strict male/female preset isolation across every precedence tier:
/// 1. Active OBody live preview (while scrolling the native OBody window)
/// 2. Active Wardrobe Body Studio draft / Desktop Live Preview (for story slots)
/// 3. Per-instance OBody override (`(ped, handle)`)
/// 4. Story character assignment (`assignments.json`)
/// 5. Persistent NPC model assignment (`obody.json` -> `npc_model_assignments`)
/// 6. Optional OBody World Auto-Distribution (ambient female NPCs when enabled)
pub fn effective_preset_for_ped(
    ped: usize,
    handle: u32,
    model_key: u64,
    is_male: bool,
    is_player_or_preview: bool,
    story_slot: Option<CharacterSlot>,
) -> Option<BodyPreset> {
    if !is_enabled() {
        return None;
    }
    let m = STATE.get()?;
    let st = m.lock().unwrap_or_else(|e| e.into_inner());
    let preset = effective_preset_for_ped_in(&st, ped, handle, model_key, is_male, is_player_or_preview, story_slot);
    drop(st);
    // ADULTS ONLY: whatever way it came, somebody who is not a story character keeps the game's body unless known adult.
    preset.filter(|_| is_player_or_preview || story_slot.is_some() || crate::char_mix::adult_ped(ped, handle, model_key))
}

fn effective_preset_for_ped_in(
    st: &RuntimeState,
    ped: usize,
    handle: u32,
    model_key: u64,
    is_male: bool,
    is_player_or_preview: bool,
    story_slot: Option<CharacterSlot>,
) -> Option<BodyPreset> {
    let key = (ped, handle);
    // Jason's opt-out takes priority over every body source, including live edits.
    if story_slot == Some(CharacterSlot::Jason) && !jason_body_enabled() {
        if !is_player_or_preview && !apply_to_npcs() {
            return None;
        }
        return render_slot_preset(&st, CharacterSlot::Jason, false);
    }

    // 1. OBody live preview wins immediately on the targeted ped.
    if let Some(ref pv) = st.obody_preview {
        if pv.key == key {
            return pv
                .preset
                .clone()
                .filter(|p| p.is_compatible_with_gender(is_male) && !p.is_vanilla_passthrough());
        }
    }

    // 2. Wardrobe Body Studio draft & Desktop Live Preview for story slots.
    if let Some(slot) = story_slot {
        // A player and their shop preview use the same slot. A stale NPC assignment
        // must never shadow a player's selection, including Vanilla Stock.
        if is_player_or_preview {
            return render_slot_preset(&st, slot, true);
        }
        if let Some((draft_slot, ref p)) = st.ingame_draft {
            if draft_slot == slot && p.is_compatible_with_gender(is_male) {
                return (!p.is_vanilla_passthrough()).then(|| p.clone());
            }
        }
        if let Some(ref lp) = st.live_preview {
            if lp.active && lp.target == slot && lp.preset.is_compatible_with_gender(is_male) {
                return (!lp.preset.is_vanilla_passthrough()).then(|| lp.preset.clone());
            }
        }
    }

    // 3. Explicit per-instance OBody override (always respected even if global `apply_to_npcs` is off).
    if let Some(ov) = st.npc_overrides.get(&key) {
        return match ov {
            NpcOverride::Preset(slug) => st
                .presets
                .get(slug)
                .filter(|p| p.is_compatible_with_gender(is_male) && !p.is_vanilla_passthrough())
                .cloned(),
            NpcOverride::ForceVanilla => None,
        };
    }

    if !is_player_or_preview && !apply_to_npcs() {
        return None;
    }

    // 4. An empty story assignment means Off, even if an old NPC mapping exists.
    if let Some(slot) = story_slot {
        return workout_body(&st, slot)
            .or_else(|| merge_slot_preset(&st, slot, is_male))
            .filter(|p| !p.is_vanilla_passthrough());
    }

    // People in the street are not this build's business.
    if crate::ALONE {
        return None;
    }

    // 5. Persistent NPC model assignment (`obody.json` -> `npc_model_assignments`).
    if model_key != 0 {
        if let Some(slug) = st.obody_config.preset_for_model(model_key) {
            return st
                .presets
                .get(slug)
                .filter(|p| p.is_compatible_with_gender(is_male) && !p.is_vanilla_passthrough())
                .cloned();
        }
    }

    // 6. Optional OBody World Auto-Distribution onto spawned ambient female NPCs.
    if !is_male && !is_player_or_preview && st.obody_config.auto_distribute {
        if let Some(slug) = pick_auto_distribute_slug(
            handle,
            model_key,
            &st.presets,
            &st.obody_config.auto_distribute_blacklist,
        ) {
            return st
                .presets
                .get(&slug)
                .filter(|p| p.is_compatible_with_gender(false) && !p.is_vanilla_passthrough())
                .cloned();
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use body_core::MuscleGroups;

    #[test]
    fn jason_can_keep_game_muscle_with_a_face_preset_and_custom_lucia() {
        use CharacterSlot::{Jason, Lucia};
        let mut st = RuntimeState {
            store: BodyStore::new(PathBuf::new()),
            presets: BTreeMap::new(),
            face_presets: BTreeMap::new(),
            assignments: CharacterAssignments::default(),
            garment_refit: GarmentRefitConfig::default(),
            obody_config: ObodyConfig::default(),
            live_preview: None,
            ingame_draft: None,
            obody_preview: None,
            npc_overrides: HashMap::new(),
            workouts: Default::default(),
            last_fingerprint: 0,
        };
        let mut lucia = BodyPreset::stock("Lucia", BodyGender::Female);
        lucia.set_morph("gcweightbelly", -0.4);
        st.presets.insert("lucia".into(), lucia.clone());
        st.assignments.set_preset(Lucia, "lucia");
        let mut face = FacePreset::stock("Jason face", BodyGender::Male);
        face.lips.fullness = 0.45;
        st.face_presets.insert("face".into(), face);
        st.assignments.set_face_preset(Jason, "face");
        let stock = render_slot_preset(&st, Jason, true).unwrap();
        assert!(!crate::morphs::has_shape_morphs(&stock, true));
        assert_eq!(stock.lips.fullness, 0.45);

        let mut jason = BodyPreset::stock("Jason", BodyGender::Male);
        jason.set_morph("gcmuscleback", 0.95);
        jason.bones.calf_bone_scale = 1.25;
        jason.normal_tier = body_core::NormalTier::Ripped;
        jason.details.chest_hair_removed = true;
        st.presets.insert("jason".into(), jason);
        st.assignments.set_preset(Jason, "jason");
        let saved = render_slot_preset(&st, Jason, true).unwrap();
        assert!(crate::morphs::has_shape_morphs(&saved, true));
        assert_eq!(render_slot_preset(&st, Jason, false), Some(stock.clone()));
        assert_eq!(render_slot_preset(&st, Lucia, false), Some(lucia));
        st.ingame_draft = Some((Jason, saved.clone()));
        assert_eq!(render_slot_preset(&st, Jason, false), Some(stock));
        assert_eq!(resolve_slot_preset(&st, Jason), Some(saved.clone()));
        st.ingame_draft = None;
        assert_eq!(render_slot_preset(&st, Jason, true), Some(saved));
        assert_eq!(st.assignments.preset_for(Jason), "jason");
    }

    fn copy_of(st: &RuntimeState) -> RuntimeState {
        RuntimeState {
            store: st.store.clone(),
            presets: st.presets.clone(),
            face_presets: BTreeMap::new(),
            assignments: st.assignments.clone(),
            garment_refit: GarmentRefitConfig::default(),
            obody_config: ObodyConfig::default(),
            live_preview: None,
            ingame_draft: None,
            obody_preview: None,
            npc_overrides: HashMap::new(),
            workouts: st.workouts.clone(),
            last_fingerprint: 0,
        }
    }

    #[test]
    fn workout_body_is_only_a_render_copy_of_lucias_preset() {
        use CharacterSlot::{Jason, Lucia, Mandy};
        let preset = |name: &str, id: &str, v: f32| {
            let mut p = BodyPreset::stock(name, BodyGender::Female);
            p.set_morph(id, v);
            p
        };
        let base = preset("Base", "gcweightbelly", -0.4);
        let mut st = RuntimeState {
            store: BodyStore::new(PathBuf::new()),
            presets: BTreeMap::from([
                ("base".to_owned(), base.clone()),
                ("strong".to_owned(), preset("Strong", "gcmusclebelly", 0.8)),
                ("soft".to_owned(), preset("Soft", "gcweightbelly", 1.0)),
            ]),
            face_presets: BTreeMap::new(),
            assignments: CharacterAssignments::default(),
            garment_refit: GarmentRefitConfig::default(),
            obody_config: ObodyConfig::default(),
            live_preview: None,
            ingame_draft: None,
            obody_preview: None,
            npc_overrides: HashMap::new(),
            workouts: [
                Workout {
                    cfg: WorkoutConfig {
                        muscular_preset: "strong".into(),
                        fat_preset: "soft".into(),
                        ..Default::default()
                    },
                    progress: WorkoutProgress { muscle: 0.5, ..Default::default() },
                    look: None,
                    stage: SkinStage::default(),
                },
                Workout::default(),
            ],
            last_fingerprint: 0,
        };
        for slot in [Lucia, Mandy] {
            st.assignments.set_preset(slot, "base");
        }
        assert_eq!(render_slot_preset(&st, Lucia, true), Some(base.clone()), "off by default");

        st.workouts[0].cfg.enabled = true;
        let shown = render_slot_preset(&st, Lucia, true).unwrap();
        assert_eq!((shown.get_morph("gcmusclebelly"), shown.get_morph("gcweightbelly")), (0.4, -0.2));
        assert_eq!(resolve_slot_preset(&st, Lucia), Some(base.clone()), "the editor sees the preset itself");
        assert_eq!(render_slot_preset(&st, Mandy, true), Some(base.clone()));
        assert_eq!(render_slot_preset(&st, Jason, true), None);

        st.ingame_draft = Some((Lucia, base.clone()));
        assert_eq!(render_slot_preset(&st, Lucia, true), Some(base.clone()), "an edited body is shown as it is");
        st.ingame_draft = None;

        // The skin map follows the stage, unless that stage is left to the presets; Jason's never does.
        st.workouts[0].stage = SkinStage::default().after(0.5, 0.0);
        let map = |st: &RuntimeState| render_slot_preset(st, Lucia, true).unwrap().normal_tier;
        assert_eq!(map(&st), NormalTier::SixPackAbs);
        st.workouts[0].cfg.skin_maps.muscle[2] = NormalTier::Raina;
        assert_eq!(map(&st), NormalTier::Raina);
        st.workouts[0].cfg.skin_maps.muscle[2] = NormalTier::Auto;
        assert_eq!(map(&st), NormalTier::Auto);
        st.workouts[0].cfg.skin_maps = Default::default();
        st.workouts[0].cfg.skin_maps.on = false;
        assert_eq!(map(&st), NormalTier::Auto);
        st.workouts[0].cfg.skin_maps.on = true;
        st.ingame_draft = Some((Lucia, base.clone()));
        assert_eq!(map(&st), NormalTier::Auto, "a map picked by hand shows while the body is edited");
        st.ingame_draft = None;
        st.workouts[0].stage = SkinStage::default();

        st.assignments.set_preset(Lucia, "");
        let from_stock = render_slot_preset(&st, Lucia, true).unwrap();
        assert_eq!(from_stock.get_morph("gcmusclebelly"), 0.4);

        st.assignments.set_preset(Lucia, "base");
        st.presets.insert("both".into(), preset("Both", "gcmusclebutt", 1.0));
        let shape = |st: &RuntimeState, muscle: f32, fat: f32| {
            let mut st = copy_of(st);
            st.workouts[0].progress = WorkoutProgress { muscle, fat, ..Default::default() };
            let p = render_slot_preset(&st, Lucia, true).unwrap();
            ["gcweightbelly", "gcmusclebelly", "gcmusclebutt"].map(|id| (p.get_morph(id) * 100.0).round() / 100.0)
        };
        let mixed = shape(&st, 1.0, 1.0);
        assert_eq!(mixed, [0.5, 0.4, 0.0], "without a preset for both, the two are mixed");
        st.workouts[0].cfg.muscular_fat_preset = "both".into();
        assert_eq!(shape(&st, 1.0, 1.0), [0.0, 0.0, 1.0]);
        assert_eq!(shape(&st, 1.0, 0.0), [0.0, 0.8, 0.0]);
        assert_eq!(shape(&st, 0.0, 1.0), [1.0, 0.0, 0.0]);
        assert_eq!(shape(&st, 0.0, 0.0), [-0.4, 0.0, 0.0]);
        assert_eq!(shape(&st, 0.5, 0.5), [0.15, 0.2, 0.25], "a quarter of each");
        st.workouts[0].cfg.muscular_fat_preset = "gone".into();
        assert_eq!(shape(&st, 1.0, 1.0), mixed);
        st.workouts[0].cfg.muscular_fat_preset.clear();
        st.workouts[0].progress = WorkoutProgress { muscle: 0.5, ..Default::default() };

        // Gym training: only the trained group moves on, sliders of no group follow the average.
        for id in ["gcmusclethigh", "gcmuscleback", "gcheadscale", "gcbreasts"] {
            st.presets.get_mut("strong").unwrap().set_morph(id, 0.8);
        }
        let groups = MuscleGroups { on: true, shown: MuscleGroups::from_five([1.0, 0.5, 0.0, 0.25, 0.75]), ..Default::default() };
        st.workouts[0].progress = WorkoutProgress { muscle: 0.5, groups: Some(groups), ..Default::default() };
        st.workouts[0].cfg.default_breasts = 0.5;
        let p = render_slot_preset(&st, Lucia, true).unwrap();
        let at = |id: &str| (p.get_morph(id) * 100.0).round() / 100.0;
        assert_eq!(["gcmusclethigh", "gcmuscleback", "gcmusclebelly", "gcheadscale"].map(at), [0.8, 0.2, 0.6, at("gcheadscale")]);
        assert_eq!(at("gcweightbelly"), -0.2, "fat follows the average");
        assert_eq!(at("gcbreasts"), 0.2, "half of the default breasts stays");
        // The upper arm's size is 60 % biceps and 40 % triceps.
        st.presets.get_mut("strong").unwrap().set_morph("gcweightupperarm", 1.0);
        let arm = |st: &mut RuntimeState, biceps: f32, triceps: f32| {
            let g = st.workouts[0].progress.groups.as_mut().unwrap();
            (g.shown[5], g.shown[6]) = (biceps, triceps);
            (render_slot_preset(st, Lucia, true).unwrap().get_morph("gcweightupperarm") * 100.0).round() / 100.0
        };
        assert_eq!([(1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.0, 0.0)].map(|(b, t)| arm(&mut st, b, t)), [0.6, 0.4, 1.0, 0.0]);
        st.presets.get_mut("strong").unwrap().morphs.remove("gcweightupperarm");
        // A group at nothing is the lead's own shape, also with every other one trained.
        assert_eq!(at("gcmuscleupperarm"), 0.0);
        // Switched off the body follows the level as a whole.
        st.workouts[0].progress.groups.as_mut().unwrap().on = false;
        assert_eq!(render_slot_preset(&st, Lucia, true).unwrap().get_morph("gcmusclethigh"), 0.4);
        for id in ["gcmusclethigh", "gcmuscleback", "gcheadscale", "gcbreasts"] {
            st.presets.get_mut("strong").unwrap().morphs.remove(id);
        }
        st.workouts[0].cfg.default_breasts = WorkoutConfig::default().default_breasts;
        st.workouts[0].progress = WorkoutProgress { muscle: 0.5, ..Default::default() };

        st.workouts[0].look = Some(String::new());
        assert_eq!(render_slot_preset(&st, Lucia, true), Some(base.clone()), "a picked default is shown unmixed");
        st.workouts[0].look = Some("strong".into());
        let look = render_slot_preset(&st, Lucia, true).unwrap();
        assert_eq!((look.get_morph("gcmusclebelly"), look.get_morph("gcweightbelly")), (0.8, 0.0));
        st.workouts[0].look = None;
        assert_eq!(render_slot_preset(&st, Lucia, true), Some(shown), "the mix is back");
        st.assignments.set_preset(Lucia, "");

        let mut own = base.clone();
        own.set_morph("gcbreasts", 1.0);
        st.presets.insert("busty".into(), own);
        st.assignments.set_preset(Lucia, "busty");
        for (kept, muscle, want) in [(0.25, 1.0, 0.25), (0.0, 1.0, 0.0), (1.0, 1.0, 1.0), (0.25, 0.5, 0.625)] {
            st.workouts[0].cfg.default_breasts = kept;
            st.workouts[0].progress = WorkoutProgress { muscle, ..Default::default() };
            let p = render_slot_preset(&st, Lucia, true).unwrap();
            assert_eq!((p.get_morph("gcbreasts"), p.get_morph("gcmusclebelly")), (want, 0.8 * muscle));
        }
        st.workouts[0].progress = WorkoutProgress { muscle: 0.5, ..Default::default() };
        st.assignments.set_preset(Lucia, "");

        // Jason has settings, presets and progress of his own.
        let man = |name: &str, id: &str, v: f32| {
            let mut p = BodyPreset::stock(name, BodyGender::Male);
            p.set_morph(id, v);
            p
        };
        st.presets.insert("man".into(), man("Man", "gcweightbelly", 0.4));
        st.presets.insert("big_man".into(), man("Big Man", "gcmusclebelly", 0.6));
        st.assignments.set_preset(Jason, "man");
        st.workouts[1].cfg = WorkoutConfig { muscular_preset: "strong".into(), ..Default::default() };
        st.workouts[1].progress = WorkoutProgress { muscle: 0.5, ..Default::default() };
        st.workouts[1].cfg.enabled = true;
        assert_eq!(render_slot_preset(&st, Jason, true), Some(st.presets["man"].clone()), "never a female preset");
        st.workouts[1].cfg.muscular_preset = "big_man".into();
        let p = render_slot_preset(&st, Jason, true).unwrap();
        assert_eq!((p.gender, p.get_morph("gcmusclebelly"), p.get_morph("gcweightbelly")), (BodyGender::Male, 0.3, 0.2));
        st.workouts[0].cfg.muscular_preset = "deleted".into();
        assert_eq!(render_slot_preset(&st, Lucia, true), None, "a missing preset changes nothing");
    }

    #[test]
    fn rename_and_delete_update_the_real_store_and_live_links() {
        // A private directory beside the test executable. Never use a game store.
        let root = std::env::current_exe().unwrap().parent().unwrap().join(format!(
            "preset-test-{}-{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let store = BodyStore::new(root.clone());
        store.ensure_initialized().unwrap();
        let mut st = RuntimeState {
            assignments: store.load_assignments(),
            garment_refit: store.load_garment_refit(),
            obody_config: store.load_obody_config(),
            presets: store.load_all_presets(),
            face_presets: store.load_all_face_presets(),
            last_fingerprint: store.settings_fingerprint(),
            store, live_preview: None, ingame_draft: None, obody_preview: None,
            npc_overrides: HashMap::new(),
            workouts: [
                Workout {
                    cfg: WorkoutConfig { muscular_preset: "old".into(), ..Default::default() },
                    ..Default::default()
                },
                Workout::default(),
            ],
        };
        let slot = CharacterSlot::Lucia;
        let old = BodyPreset::stock("Old", BodyGender::Female);
        let new = BodyPreset::stock("New", BodyGender::Female);
        commit_preset(&mut st, PresetFile::Body(Some(&old)), None, "old", Some(slot), None).unwrap();
        st.obody_config.set_preset_for_model(44, Some("old".into()));
        st.obody_config.auto_distribute_blacklist.push("old".into());
        st.store.save_obody_config(&st.obody_config).unwrap();
        st.npc_overrides.insert((10, 20), NpcOverride::Preset("old".into()));
        st.npc_overrides.insert((30, 40), NpcOverride::ForceVanilla);

        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            // Simulate a file being held open by another editor.
            let held = std::fs::OpenOptions::new().read(true).share_mode(1)
                .open(root.join("presets/female/old.json")).unwrap();
            let result = commit_preset(&mut st, PresetFile::Body(Some(&new)), Some("old"), "new", Some(slot), None);
            drop(held);
            assert!(result.is_err(), "rename must report a blocked delete");
            assert!(st.store.load_all_presets().contains_key("old"));
            assert!(!st.store.load_all_presets().contains_key("new"));
            assert_eq!(st.store.load_assignments().preset_for(slot), "old");
            assert_eq!(st.store.load_obody_config().preset_for_model(44), Some("old"));
            assert_eq!(st.npc_overrides[&(10, 20)], NpcOverride::Preset("old".into()));
        }

        commit_preset(&mut st, PresetFile::Body(Some(&new)), Some("old"), "new", Some(slot), None).unwrap();
        assert_eq!(st.store.load_assignments().preset_for(slot), "new");
        assert_eq!(st.store.load_workout(slot).muscular_preset, "new");
        assert_eq!(st.store.load_obody_config().preset_for_model(44), Some("new"));
        assert!(st.store.load_all_presets().contains_key("new"));
        assert!(!st.store.load_all_presets().contains_key("old"));
        assert_eq!(st.npc_overrides[&(10, 20)], NpcOverride::Preset("new".into()));
        assert!(st.obody_config.auto_distribute_blacklist.contains(&"new".into()));
        commit_preset(&mut st, PresetFile::Body(None), Some("new"), "", None, None).unwrap();
        assert_eq!(st.store.load_assignments().preset_for(slot), "");
        assert_eq!(st.store.load_workout(slot).muscular_preset, "");
        assert_eq!(st.store.load_obody_config().preset_for_model(44), None);
        assert!(!st.npc_overrides.contains_key(&(10, 20)));
        assert_eq!(st.npc_overrides[&(30, 40)], NpcOverride::ForceVanilla);

        let f = FacePreset::from_draft("My Face".to_owned(), slot, &new, BTreeMap::new());
        commit_preset(&mut st, PresetFile::Face(Some(&f)), None, "first", Some(slot), None).unwrap();
        commit_preset(&mut st, PresetFile::Face(Some(&f)), Some("first"), "second", Some(slot), None).unwrap();
        assert_eq!(st.store.load_assignments().face_preset_for(slot), "second");
        assert!(!st.store.load_all_face_presets().contains_key("first"));
        assert!(st.store.load_all_face_presets().contains_key("second"));
    }

    /// With many presets: the game's own thread asks for the settings alone, and new, changed and deleted presets are still seen.
    #[cfg(not(feature = "standalone"))]
    #[test]
    fn presets_changed_by_others_are_read_away_from_the_game() {
        let root = std::env::temp_dir().join(format!("preset-watch-{}", std::process::id()));
        std::fs::create_dir_all(root.join("presets/female")).unwrap();
        let store = BodyStore::new(root.clone());
        store.ensure_initialized().unwrap();
        let text = serde_json::to_string(&BodyPreset::stock("One", BodyGender::Female)).unwrap();
        (0..200).for_each(|i| std::fs::write(root.join(format!("presets/female/p{i}.json")), &text).unwrap());
        let time = |f: &dyn Fn() -> u64| (0..3).map(|_| { let t = std::time::Instant::now(); std::hint::black_box(f()); t.elapsed().as_micros() }).min().unwrap();
        let (all, settings) = (time(&|| store.fingerprint()), time(&|| store.settings_fingerprint()));
        println!("WATCH all files {all} us, settings alone {settings} us");
        assert!(settings * 10 < all);

        let mut st = tests_state(&store);
        let mut seen = store.presets_fingerprint();
        assert!(changed_presets(&store, &mut seen).is_none(), "nothing changed");
        std::fs::write(root.join("presets/female/dropped.json"), &text).unwrap();
        std::fs::remove_file(root.join("presets/female/p5.json")).unwrap();
        let read = changed_presets(&store, &mut seen).expect("a dropped file is noticed");
        assert!(take_presets(&mut st, read) && st.presets.contains_key("dropped") && !st.presets.contains_key("p5"));
        assert!(changed_presets(&store, &mut seen).is_none(), "once");

        // Read before one is saved here: that one is not lost.
        std::fs::write(root.join("presets/female/other.json"), &text).unwrap();
        let read = changed_presets(&store, &mut seen).unwrap();
        commit_preset(&mut st, PresetFile::Body(Some(&BodyPreset::stock("Mine", BodyGender::Female))), None, "mine", None, None).unwrap();
        assert!(!take_presets(&mut st, read) && st.presets.contains_key("mine"));
        let read = changed_presets(&store, &mut seen).expect("read again");
        assert!(take_presets(&mut st, read) && st.presets.contains_key("mine") && st.presets.contains_key("other"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(not(feature = "standalone"))]
    fn tests_state(store: &BodyStore) -> RuntimeState {
        RuntimeState {
            store: store.clone(),
            presets: store.load_all_presets(),
            face_presets: store.load_all_face_presets(),
            assignments: store.load_assignments(),
            garment_refit: store.load_garment_refit(),
            obody_config: store.load_obody_config(),
            live_preview: None,
            ingame_draft: None,
            obody_preview: None,
            npc_overrides: HashMap::new(),
            workouts: Default::default(),
            last_fingerprint: store.settings_fingerprint(),
        }
    }

    #[test]
    fn pick_auto_distribute_is_deterministic_and_respects_blacklist() {
        let mut presets = BTreeMap::new();
        let mut curvy = BodyPreset::stock("Curvy", BodyGender::Female);
        curvy.set_morph("gcbreasts", 0.7);
        let mut athletic = BodyPreset::stock("Athletic", BodyGender::Female);
        athletic.set_morph("gcmusclebelly", 0.8);
        let male = BodyPreset::stock("MaleOnly", BodyGender::Male);
        let vanilla = BodyPreset::stock("Vanilla", BodyGender::Female);

        presets.insert("curvy".to_owned(), curvy);
        presets.insert("athletic".to_owned(), athletic);
        presets.insert("male_only".to_owned(), male);
        presets.insert("vanilla".to_owned(), vanilla);

        let p1 = pick_auto_distribute_slug(42, 0x1234_5678, &presets, &[]);
        let p2 = pick_auto_distribute_slug(42, 0x1234_5678, &presets, &[]);
        assert_eq!(p1, p2);
        assert!(matches!(p1.as_deref(), Some("curvy" | "athletic")));

        let only_athletic =
            pick_auto_distribute_slug(42, 0x1234_5678, &presets, &["curvy".to_owned()]);
        assert_eq!(only_athletic.as_deref(), Some("athletic"));

        let none_left = pick_auto_distribute_slug(
            42,
            0x1234_5678,
            &presets,
            &["curvy".to_owned(), "athletic".to_owned()],
        );
        assert_eq!(none_left, None);
    }

    #[cfg(not(feature = "standalone"))]
    #[test]
    fn piece_fixes_change_the_shown_body_only_for_the_lead_and_not_while_editing() {
        use CharacterSlot::{Jason, Lucia, Mandy};
        let mut st = RuntimeState {
            store: BodyStore::new(PathBuf::new()),
            presets: BTreeMap::new(),
            face_presets: BTreeMap::new(),
            assignments: CharacterAssignments::default(),
            garment_refit: GarmentRefitConfig::default(),
            obody_config: ObodyConfig::default(),
            live_preview: None,
            ingame_draft: None,
            obody_preview: None,
            npc_overrides: HashMap::new(),
            workouts: Default::default(),
            last_fingerprint: 0,
        };
        let mut strong = BodyPreset::stock("Strong", BodyGender::Female);
        strong.uncapped = true;
        strong.set_morph("gcmuscleupperarm", 1.4);
        st.presets.insert("strong".into(), strong.clone());
        for slot in [Lucia, Mandy] {
            st.assignments.set_preset(slot, "strong");
        }
        let fixes = crate::garment_fixes::parse(r#"{"items":{"0x1":{"morph_max":{"gcmuscleupperarm":0.5}}}}"#).unwrap();
        let worn = fixes.matching(&[(1, 0)]);
        crate::garment_fixes::test_set_limits(Some((Lucia, worn)));

        let shown = render_slot_preset(&st, Lucia, true).unwrap();
        assert_eq!(shown.get_morph("gcmuscleupperarm"), 0.5, "sleeve limit on while worn");
        assert_eq!(st.presets["strong"], strong, "the saved preset is untouched");
        assert_eq!(render_slot_preset_with(&st, Lucia, true, false).unwrap().get_morph("gcmuscleupperarm"), 1.4,
            "skin tier and details see the body without fixes");
        assert_eq!(render_slot_preset(&st, Mandy, true).unwrap().get_morph("gcmuscleupperarm"), 1.4, "other characters untouched");
        assert_eq!(render_slot_preset(&st, Jason, true), None);
        // An NPC Lucia (not the player) goes through the assignment, not the render copy.
        let npc = effective_preset_for_ped_in(&st, 0x10, 1, 0, false, false, Some(Lucia));
        assert!(npc.is_none_or(|p| p.get_morph("gcmuscleupperarm") == 1.4), "NPCs untouched (none when bodies for NPCs are off)");

        st.ingame_draft = Some((Lucia, strong.clone()));
        assert_eq!(render_slot_preset(&st, Lucia, true).unwrap().get_morph("gcmuscleupperarm"), 1.4, "no limits while editing");
        st.ingame_draft = None;

        crate::garment_fixes::test_set_limits(None);
        assert_eq!(render_slot_preset(&st, Lucia, true), Some(strong), "taken off: the body is back");
    }
}
