//! Per-piece clothing fixes and clip reports, for the clip-report.asi hotkey.
//!
//! `mods/body_studio/garment_fixes.json` (read here, every 500 ms, never written):
//! ```json
//! { "schema_version": 1, "enabled": true,
//!   "items": { "0x1234ABCD": { "note": "tank top, chest clips",
//!                              "push_mm": { "chest": 6, "shoulder": 3 },
//!                              "morph_max": { "gcmuscleupperarm": 0.6 },
//!                              "morph_add": { "gcbreasts": -0.2 },
//!                              "bone_max": { "breast": 1.1 } },
//!              "0x1234ABCD:0x00000002": { ... one colour only ... } } }
//! ```
//! While the played lead (or the wardrobe stand-in) wears a listed piece:
//! - `push_mm` is added to that ped's garment zone offsets (chest, butt, waist, thigh, calf, shoulder),
//!   each zone keeps its own clamp in `bones::garment_zone_offsets_m_with`;
//! - `morph_max` / `morph_add` / `bone_max` change the shown body of that lead (a render copy,
//!   never a preset file), after the workout blend. A limit also shrinks the bare skin under it.
//! Taken off, the fix is gone. NPCs are never touched. A file that does not parse is ignored
//! (the last good one stays), so a half-written save can do no harm.
//!
//! `clip_report_request.json` `{schema_version, nonce, report}` written by clip-report.asi is
//! answered with `clip_report_state.json` (same nonce): what the player wears and how the body is set.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use body_core::{BodyPreset, CharacterSlot, GarmentRefitConfig};

pub const ZONES: [&str; 6] = ["chest", "butt", "waist", "thigh", "calf", "shoulder"];
pub const BONES: [&str; 5] = ["breast", "butt", "waist", "thigh", "calf"];
/// One piece may push a zone out by at most this much (the zone clamp still applies on top).
const MAX_PUSH_MM: f32 = 15.0;
const POLL_MS: u64 = 500;

pub const FIXES_FILE: &str = "garment_fixes.json";
pub const REQUEST_FILE: &str = "clip_report_request.json";
pub const STATE_FILE: &str = "clip_report_state.json";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PieceFix {
    /// The key as written in the file (`0xITEM` or `0xITEM:0xVARIANT`).
    pub key: String,
    pub note: String,
    pub push_m: [f32; 6],
    pub morph_max: BTreeMap<String, f32>,
    pub morph_add: BTreeMap<String, f32>,
    pub bone_max: [Option<f32>; 5],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fixes {
    pub enabled: bool,
    /// (item, Some(variant)) for one colour, (item, None) for every colour.
    pub items: BTreeMap<(u32, Option<u32>), PieceFix>,
}

/// Everything the pieces worn now ask for, put together.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Active {
    pub keys: Vec<String>,
    pub push_m: [f32; 6],
    pub morph_max: BTreeMap<String, f32>,
    pub morph_add: BTreeMap<String, f32>,
    pub bone_max: [Option<f32>; 5],
}

impl Active {
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
    pub fn has_body_change(&self) -> bool {
        !self.morph_max.is_empty() || !self.morph_add.is_empty() || self.bone_max.iter().any(Option::is_some)
    }
}

fn parse_hex(s: &str) -> Option<u32> {
    let s = s.trim();
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    u32::from_str_radix(s, 16).ok()
}

pub(crate) fn parse_key(k: &str) -> Option<(u32, Option<u32>)> {
    match k.split_once(':') {
        Some((i, v)) => Some((parse_hex(i)?, Some(parse_hex(v)?))),
        None => Some((parse_hex(k)?, None)),
    }
}

fn num(v: &serde_json::Value) -> Option<f32> {
    v.as_f64().map(|f| f as f32).filter(|f| f.is_finite())
}

/// `None` when the text is not a whole, valid fixes file (keep the last good one then).
pub fn parse(text: &str) -> Option<Fixes> {
    let root: serde_json::Value = serde_json::from_str(text).ok()?;
    let obj = root.as_object()?;
    let enabled = obj.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
    let mut items = BTreeMap::new();
    if let Some(list) = obj.get("items").and_then(|v| v.as_object()) {
        for (k, v) in list {
            let (Some(key), Some(o)) = (parse_key(k), v.as_object()) else {
                tracing::warn!("vi_body [garment fixes]: entry {k:?} skipped (key must be 0xITEM or 0xITEM:0xVARIANT)");
                continue;
            };
            let mut fix = PieceFix { key: k.clone(), ..Default::default() };
            fix.note = o.get("note").and_then(|n| n.as_str()).unwrap_or("").chars().take(200).collect();
            if let Some(p) = o.get("push_mm").and_then(|p| p.as_object()) {
                for (i, z) in ZONES.iter().enumerate() {
                    if let Some(mm) = p.get(*z).and_then(num) {
                        fix.push_m[i] = mm.clamp(-MAX_PUSH_MM, MAX_PUSH_MM) / 1000.0;
                    }
                }
            }
            for (field, out) in [("morph_max", &mut fix.morph_max), ("morph_add", &mut fix.morph_add)] {
                if let Some(m) = o.get(field).and_then(|m| m.as_object()) {
                    for (id, val) in m {
                        match (body_core::find_morph_channel(id), num(val)) {
                            (Some(ch), Some(x)) => {
                                out.insert(id.clone(), x.clamp(ch.ext_min - ch.ext_max, ch.ext_max - ch.ext_min));
                            }
                            _ => tracing::warn!("vi_body [garment fixes]: {k} {field}.{id} skipped (unknown slider or not a number)"),
                        }
                    }
                }
            }
            if let Some(b) = o.get("bone_max").and_then(|b| b.as_object()) {
                for (i, name) in BONES.iter().enumerate() {
                    fix.bone_max[i] = b.get(*name).and_then(num).map(|x| x.clamp(0.5, 2.0));
                }
            }
            items.insert(key, fix);
        }
    }
    Some(Fixes { enabled, items })
}

impl Fixes {
    /// The fixes for the pieces worn now: a colour's own entry wins over the item-wide one.
    pub fn matching(&self, worn: &[(u32, u32)]) -> Active {
        let mut hits: Vec<&PieceFix> = Vec::new();
        if self.enabled {
            for &(item, variant) in worn {
                if item == 0 {
                    continue;
                }
                if let Some(f) = self.items.get(&(item, Some(variant))).or_else(|| self.items.get(&(item, None))) {
                    if !hits.iter().any(|h| h.key == f.key) {
                        hits.push(f);
                    }
                }
            }
        }
        combine(&hits)
    }
}

/// Several pieces on one zone: the biggest push counts, the tightest limit counts, changes add up.
pub fn combine(fixes: &[&PieceFix]) -> Active {
    let mut a = Active::default();
    for f in fixes {
        a.keys.push(f.key.clone());
        for i in 0..6 {
            let p = f.push_m[i];
            if p.abs() > a.push_m[i].abs() {
                a.push_m[i] = p;
            }
        }
        for (id, &m) in &f.morph_max {
            let e = a.morph_max.entry(id.clone()).or_insert(m);
            *e = e.min(m);
        }
        for (id, &d) in &f.morph_add {
            *a.morph_add.entry(id.clone()).or_insert(0.0) += d;
        }
        for i in 0..5 {
            if let Some(m) = f.bone_max[i] {
                a.bone_max[i] = Some(a.bone_max[i].map_or(m, |o: f32| o.min(m)));
            }
        }
    }
    a.keys.sort();
    a
}

/// Changes a render copy of the body. Never call it on a preset that gets saved.
pub fn apply_to_body(preset: &mut BodyPreset, a: &Active) {
    for (id, &d) in &a.morph_add {
        let v = preset.get_morph(id) + d;
        preset.set_morph(id, v);
    }
    for (id, &m) in &a.morph_max {
        let v = preset.get_morph(id);
        if v > m {
            preset.set_morph(id, m);
        }
    }
    let b = &mut preset.bones;
    let scales = [
        &mut b.breast_bone_scale,
        &mut b.butt_bone_scale,
        &mut b.waist_bone_scale,
        &mut b.thigh_bone_scale,
        &mut b.calf_bone_scale,
    ];
    for (s, m) in scales.into_iter().zip(a.bone_max) {
        if let Some(m) = m {
            if *s > m {
                *s = m;
            }
        }
    }
}

// ---------- live state ----------

#[derive(Default)]
struct Runtime {
    fixes: Fixes,
    sig: Option<(SystemTime, u64)>,
    last_poll_ms: u64,
    /// Push per ped (player and wardrobe stand-in only).
    per_ped: Vec<(usize, [f32; 6])>,
    last_request: Option<(SystemTime, u64)>,
    last_nonce: String,
    /// What the player was shown last, for reports.
    last_player: Option<(CharacterSlot, BodyPreset, [f32; 6])>,
    /// What the character shown in the wardrobe or shop wears, which is not what the player has on.
    stand_in: Option<(CharacterSlot, Vec<ReportPiece>)>,
}

static RT: Mutex<Option<Runtime>> = Mutex::new(None);

fn with_rt<R>(f: impl FnOnce(&mut Runtime) -> R) -> R {
    let mut g = RT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Runtime::default))
}

// The body limits of the lead are read from inside the state lock (render_slot_preset): they live in
// their own lock, which never calls out. Tests keep them per thread so they cannot meet.
#[cfg(not(test))]
static SLOT_LIMITS: Mutex<Option<(CharacterSlot, Active)>> = Mutex::new(None);
#[cfg(test)]
thread_local! {
    static SLOT_LIMITS_T: std::cell::RefCell<Option<(CharacterSlot, Active)>> = const { std::cell::RefCell::new(None) };
}

fn set_slot_limits(v: Option<(CharacterSlot, Active)>) -> bool {
    #[cfg(not(test))]
    {
        let mut g = SLOT_LIMITS.lock().unwrap_or_else(|e| e.into_inner());
        let changed = *g != v;
        *g = v;
        changed
    }
    #[cfg(test)]
    SLOT_LIMITS_T.with(|c| {
        let changed = *c.borrow() != v;
        *c.borrow_mut() = v;
        changed
    })
}

fn slot_limits(slot: CharacterSlot) -> Option<Active> {
    #[cfg(not(test))]
    let cur = SLOT_LIMITS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    #[cfg(test)]
    let cur = SLOT_LIMITS_T.with(|c| c.borrow().clone());
    cur.filter(|(s, a)| *s == slot && a.has_body_change()).map(|(_, a)| a)
}

/// Called by `state::render_slot_preset` (state lock held: touches only its own lock).
pub fn limit_body(slot: CharacterSlot, preset: &mut BodyPreset) {
    if let Some(a) = slot_limits(slot) {
        apply_to_body(preset, &a);
    }
}

#[cfg(test)]
pub fn test_set_limits(v: Option<(CharacterSlot, Active)>) {
    set_slot_limits(v);
}

fn file_sig(p: &Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Re-reads garment_fixes.json when it changed (every 500 ms at most). True when the fixes changed.
pub fn poll_fixes(now: u64, root: &Path) -> bool {
    let path = root.join(FIXES_FILE);
    let due = with_rt(|rt| {
        if now.saturating_sub(rt.last_poll_ms) < POLL_MS {
            return None;
        }
        rt.last_poll_ms = now;
        let sig = file_sig(&path);
        (sig != rt.sig).then_some(sig)
    });
    let Some(sig) = due else { return false };
    let parsed = match sig {
        None => Some(Fixes::default()),
        Some(_) => std::fs::read_to_string(&path).ok().and_then(|t| parse(&t)),
    };
    with_rt(|rt| match parsed {
        Some(f) => {
            rt.sig = sig;
            let changed = rt.fixes != f;
            if changed {
                tracing::info!("vi_body [garment fixes]: {} piece fix(es) read, {}", f.items.len(), if f.enabled { "on" } else { "off" });
            }
            rt.fixes = f;
            changed
        }
        None => {
            // Half-written or broken: keep the last good fixes and look again next time.
            tracing::warn!("vi_body [garment fixes]: {FIXES_FILE} does not parse; keeping the last good one");
            false
        }
    })
}

/// One ped the fixes may apply to: the player or the wardrobe stand-in.
pub struct FixPed<'a> {
    pub ped: usize,
    pub slot: CharacterSlot,
    pub is_player: bool,
    pub worn: &'a [(u32, u32)],
}

/// Matches what the player and the stand-in wear. True when the result changed (bump the generation then).
pub fn update_worn(peds: &[FixPed<'_>]) -> bool {
    let (per_ped, slot) = with_rt(|rt| {
        let mut per_ped = Vec::new();
        let mut hits: Vec<PieceFix> = Vec::new();
        // The limits belong to one character: the player where their pieces have fixes, else whoever's do.
        let slot: Option<CharacterSlot> = peds
            .iter()
            .filter(|p| !rt.fixes.matching(p.worn).keys.is_empty())
            .max_by_key(|p| p.is_player)
            .map(|p| p.slot);
        for p in peds {
            let a = rt.fixes.matching(p.worn);
            if a.push_m.iter().any(|v| v.abs() > 1e-6) {
                per_ped.push((p.ped, a.push_m));
            }
            for k in a.keys.iter().filter(|_| Some(p.slot) == slot) {
                if let Some(f) = rt.fixes.items.values().find(|f| &f.key == k) {
                    if !hits.iter().any(|h| h.key == f.key) {
                        hits.push(f.clone());
                    }
                }
            }
        }
        let refs: Vec<&PieceFix> = hits.iter().collect();
        let all = combine(&refs);
        let changed_push = rt.per_ped != per_ped;
        rt.per_ped = per_ped.clone();
        (changed_push, slot.filter(|_| !all.is_empty()).map(|s| (s, all)))
    });
    let changed_limits = set_slot_limits(slot.clone());
    if (per_ped || changed_limits) && slot.is_some() {
        tracing::info!("vi_body [garment fixes]: worn now {:?}", slot.as_ref().map(|(_, a)| &a.keys));
    }
    per_ped || changed_limits
}

/// Extra garment push for a ped (zero for anyone but the player, the stand-in and the companion).
pub fn push_for_ped(ped: usize) -> [f32; 6] {
    with_rt(|rt| rt.per_ped.iter().find(|(p, _)| *p == ped).map(|(_, v)| *v).unwrap_or([0.0; 6]))
}

pub fn remember_player(slot: CharacterSlot, preset: Option<&BodyPreset>, push: [f32; 6]) {
    with_rt(|rt| rt.last_player = preset.map(|p| (slot, p.clone(), push)));
}

// ---------- clip reports ----------

/// A piece as the report shows it.
#[derive(Clone)]
pub struct ReportPiece {
    pub slot: u32,
    pub item: u32,
    pub variant: u32,
    pub body_slot: bool,
    pub label: Option<String>,
}

/// Keeps what the stand-in in the wardrobe or shop wears for the next clip report; `None` when there is none.
pub fn remember_stand_in(shown: Option<(CharacterSlot, Vec<ReportPiece>)>) {
    with_rt(|rt| rt.stand_in = shown);
}

/// The nonce of a new request, if clip_report_request.json changed and holds one not answered yet.
pub fn new_request(root: &Path) -> Option<String> {
    let path = root.join(REQUEST_FILE);
    let sig = file_sig(&path)?;
    let seen = with_rt(|rt| rt.last_request == Some(sig));
    if seen {
        return None;
    }
    let text = std::fs::read_to_string(&path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?; // half-written: try again next poll
    let nonce: String = v.get("nonce")?.as_str()?.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(40).collect();
    with_rt(|rt| {
        rt.last_request = Some(sig);
        if nonce.is_empty() || rt.last_nonce == nonce {
            None
        } else {
            rt.last_nonce = nonce.clone();
            Some(nonce)
        }
    })
}

fn hex(v: u32) -> String {
    format!("0x{v:08X}")
}

fn pieces_json(pieces: &[ReportPiece]) -> Vec<serde_json::Value> {
    pieces
        .iter()
        .map(|p| {
            let mut o = serde_json::json!({
                "slot": hex(p.slot), "item": hex(p.item), "variant": hex(p.variant), "body_slot": p.body_slot,
            });
            if let Some(l) = &p.label {
                o["label"] = serde_json::json!(l);
            }
            o
        })
        .collect()
}

/// Builds clip_report_state.json.
pub fn report_json(
    nonce: &str,
    slot: Option<CharacterSlot>,
    pieces: &[ReportPiece],
    refit: &GarmentRefitConfig,
    workout: Option<serde_json::Value>,
) -> serde_json::Value {
    let (shown, push) = with_rt(|rt| {
        let shown = rt.last_player.as_ref().filter(|(s, _, _)| Some(*s) == slot).map(|(_, p, push)| (p.clone(), *push));
        (shown.as_ref().map(|(p, _)| p.clone()), shown.map(|(_, push)| push).unwrap_or([0.0; 6]))
    });
    let (fixes_on, worn_fixes) = with_rt(|rt| {
        let worn: Vec<(u32, u32)> = pieces.iter().map(|p| (p.item, p.variant)).collect();
        let a = rt.fixes.matching(&worn);
        let list: Vec<serde_json::Value> = a
            .keys
            .iter()
            .filter_map(|k| rt.fixes.items.values().find(|f| &f.key == k))
            .map(|f| serde_json::json!({"key": f.key, "note": f.note}))
            .collect();
        (rt.fixes.enabled, list)
    });
    let zones = |o: [f32; 6]| -> serde_json::Value {
        serde_json::Value::Object(ZONES.iter().zip(o).map(|(z, v)| ((*z).to_owned(), serde_json::json!((v * 10000.0).round() / 10.0))).collect())
    };
    let (offsets, preset_json) = match &shown {
        Some(p) => (
            zones(crate::bones::garment_zone_offsets_m_with(p, refit, push)),
            serde_json::json!({
                "name": p.name,
                "uncapped": p.uncapped,
                "morphs": p.morphs,
                "bones": {
                    "breast": p.bones.breast_bone_scale, "butt": p.bones.butt_bone_scale,
                    "waist": p.bones.waist_bone_scale, "thigh": p.bones.thigh_bone_scale, "calf": p.bones.calf_bone_scale,
                },
            }),
        ),
        None => (serde_json::Value::Null, serde_json::Value::Null),
    };
    let stand_in = with_rt(|rt| rt.stand_in.clone())
        .map(|(s, pieces)| serde_json::json!({ "lead": s.id(), "worn": pieces_json(&pieces) }));
    serde_json::json!({
        "schema_version": 1,
        "nonce": nonce,
        "lead": slot.map(|s| s.id()),
        "worn": pieces_json(pieces),
        "stand_in": stand_in,
        "shown_body": preset_json,
        "preset": shown.as_ref().and_then(|p| serde_json::to_value(p).ok()),
        "physics": crate::jiggle::config(),
        "garment_offsets_mm": offsets,
        "garment_refit": refit,
        "piece_fixes_on": fixes_on,
        "piece_fixes_worn": worn_fixes,
        "extra_push_mm": zones(push),
        "workout": workout,
    })
}

/// Writes clip_report_state.json in one go (temp file, then rename).
pub fn write_report(root: &Path, json: &serde_json::Value) -> std::io::Result<()> {
    let path: PathBuf = root.join(STATE_FILE);
    let tmp = root.join(format!("{STATE_FILE}.tmp"));
    let mut text = serde_json::to_string_pretty(json).unwrap_or_else(|_| "{}".into());
    text.push('\n');
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use body_core::BodyGender;

    const FILE: &str = r#"{ "schema_version": 1,
        "items": {
          "0x0000AAAA": { "note": "tank top", "push_mm": { "chest": 6, "shoulder": 40 },
                          "morph_max": { "gcmuscleupperarm": 0.5 }, "bone_max": { "breast": 1.1 } },
          "0x0000AAAA:0x00000002": { "note": "tank top, red", "push_mm": { "chest": 9 } },
          "0x0000BBBB": { "morph_add": { "gcbreasts": -0.25 }, "push_mm": { "chest": 3, "thigh": 4 } },
          "nonsense": { "push_mm": { "chest": 5 } },
          "0x0000CCCC": { "morph_max": { "not_a_slider": 0.1 } }
        } }"#;

    fn body() -> BodyPreset {
        let mut p = BodyPreset::stock("Strong", BodyGender::Female);
        p.uncapped = true;
        p.set_morph("gcmuscleupperarm", 1.4);
        p.set_morph("gcbreasts", 0.8);
        p.bones.breast_bone_scale = 1.3;
        p
    }

    #[test]
    fn reads_the_file_and_skips_bad_entries() {
        let f = parse(FILE).unwrap();
        assert!(f.enabled);
        assert_eq!(f.items.len(), 4, "nonsense key skipped, bad slider entry kept empty");
        let tank = &f.items[&(0xAAAA, None)];
        assert_eq!(tank.push_m[0], 0.006);
        assert_eq!(tank.push_m[5], 0.015, "40 mm is cut to 15 mm");
        assert!(f.items[&(0xCCCC, None)].morph_max.is_empty());
    }

    #[test]
    fn a_half_written_file_is_ignored() {
        assert!(parse(&FILE[..FILE.len() / 2]).is_none());
        assert!(parse("").is_none());
        assert!(parse("[1,2]").is_none());
    }

    #[test]
    fn colour_entry_wins_and_pieces_combine() {
        let f = parse(FILE).unwrap();
        let red = f.matching(&[(0xAAAA, 2)]);
        assert_eq!(red.keys, vec!["0x0000AAAA:0x00000002"]);
        assert_eq!(red.push_m[0], 0.009);
        assert!(red.morph_max.is_empty(), "the colour entry replaces the item entry");
        let both = f.matching(&[(0xAAAA, 1), (0xBBBB, 0), (0x9999, 0)]);
        assert_eq!(both.keys.len(), 2);
        assert_eq!(both.push_m[0], 0.006, "the bigger push counts, they do not add up");
        assert_eq!(both.push_m[3], 0.004);
        assert_eq!(both.morph_max["gcmuscleupperarm"], 0.5);
        assert_eq!(both.morph_add["gcbreasts"], -0.25);
        assert!(f.matching(&[]).is_empty());
        let mut off = f.clone();
        off.enabled = false;
        assert!(off.matching(&[(0xAAAA, 1)]).is_empty(), "enabled=false switches every fix off");
    }

    #[test]
    fn a_fix_changes_only_the_render_copy() {
        let f = parse(FILE).unwrap();
        let saved = body();
        let mut shown = saved.clone();
        apply_to_body(&mut shown, &f.matching(&[(0xAAAA, 1), (0xBBBB, 0)]));
        assert_eq!(shown.get_morph("gcmuscleupperarm"), 0.5);
        assert!((shown.get_morph("gcbreasts") - 0.55).abs() < 1e-3);
        assert_eq!(shown.bones.breast_bone_scale, 1.1);
        assert_eq!(saved, body(), "the preset itself is untouched");
        let mut small = BodyPreset::stock("Small", BodyGender::Female);
        small.set_morph("gcmuscleupperarm", 0.2);
        let before = small.clone();
        apply_to_body(&mut small, &f.matching(&[(0xAAAA, 1)]));
        assert_eq!(small, before, "a limit never makes a smaller body bigger");
    }

    #[test]
    fn push_reaches_only_the_player_and_goes_when_taken_off() {
        // Fresh state for this test's own fixes.
        let f = parse(FILE).unwrap();
        with_rt(|rt| {
            rt.fixes = f;
            rt.per_ped.clear();
        });
        let worn = [(0xAAAAu32, 1u32)];
        let npc_ped = 0x2000usize;
        assert!(update_worn(&[FixPed { ped: 0x1000, slot: CharacterSlot::Lucia, is_player: true, worn: &worn }]));
        assert_eq!(push_for_ped(0x1000)[0], 0.006);
        assert_eq!(push_for_ped(npc_ped), [0.0; 6], "NPCs never get a push");
        assert!(slot_limits(CharacterSlot::Lucia).is_some());
        assert!(slot_limits(CharacterSlot::Jason).is_none());
        assert!(!update_worn(&[FixPed { ped: 0x1000, slot: CharacterSlot::Lucia, is_player: true, worn: &worn }]), "no change, no new generation");
        assert!(update_worn(&[FixPed { ped: 0x1000, slot: CharacterSlot::Lucia, is_player: true, worn: &[] }]), "taken off");
        assert_eq!(push_for_ped(0x1000), [0.0; 6]);
        assert!(slot_limits(CharacterSlot::Lucia).is_none());
    }

    #[test]
    fn zone_clamps_stay() {
        let refit = GarmentRefitConfig::default();
        let p = body();
        let base = crate::bones::garment_zone_offsets_m(&p, &refit);
        let more = crate::bones::garment_zone_offsets_m_with(&p, &refit, [0.015, 0.0, 0.0, 0.0, 0.0, 0.015]);
        assert!(more[0] >= base[0] && more[0] <= 0.025);
        assert!(more[5] <= 0.015);
        assert_eq!(crate::bones::garment_zone_offsets_m_with(&p, &refit, [0.0; 6]), base);
        let off = GarmentRefitConfig { enabled: false, ..Default::default() };
        assert_eq!(crate::bones::garment_zone_offsets_m_with(&p, &off, [0.01; 6]), [0.0; 6], "refit off means off");
    }

    #[test]
    fn report_has_pieces_and_nonce() {
        let refit = GarmentRefitConfig::default();
        remember_player(CharacterSlot::Lucia, Some(&body()), [0.0; 6]);
        let pieces = [ReportPiece { slot: 0x11, item: 0xAAAA, variant: 2, body_slot: false, label: Some("Tank".into()) }];
        let j = report_json("77-3", Some(CharacterSlot::Lucia), &pieces, &refit, None);
        assert_eq!(j["nonce"], "77-3");
        assert_eq!(j["lead"], "lucia");
        assert_eq!(j["worn"][0]["item"], "0x0000AAAA");
        assert_eq!(j["worn"][0]["label"], "Tank");
        assert!(j["shown_body"]["morphs"]["gcbreasts"].is_number());
        assert!(j["preset"]["bones"]["breast_bone_scale"].is_number(), "the whole preset is in it");
        assert!(j["physics"]["breast"].is_number());
        assert!(j["stand_in"].is_null());
        // In the wardrobe the picture shows the stand-in, who wears something else than the player.
        let shown = ReportPiece { slot: 0x22, item: 0xBBBB, variant: 0, body_slot: false, label: None };
        remember_stand_in(Some((CharacterSlot::Lucia, vec![shown])));
        let j = report_json("77-4", Some(CharacterSlot::Lucia), &pieces, &refit, None);
        assert_eq!(j["worn"][0]["item"], "0x0000AAAA");
        assert_eq!(j["stand_in"]["worn"][0]["item"], "0x0000BBBB");
        assert_eq!(j["stand_in"]["lead"], "lucia");
        // clip-report.asi reads the file itself, so check it as it is written.
        let dir = std::env::temp_dir().join("vi_body-clip-report-test");
        std::fs::create_dir_all(&dir).unwrap();
        write_report(&dir, &j).unwrap();
        let text = std::fs::read_to_string(dir.join(STATE_FILE)).unwrap();
        assert!(text.contains("\n  \"nonce\": \"77-4\","), "{text}");
        remember_stand_in(None);
    }
}
