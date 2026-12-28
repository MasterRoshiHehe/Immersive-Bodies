//! Dynamic tan lines for Lucia: glue between the game and `sun_exposure` / `tan_select`.
//!
//! `mods/body_studio/tan.json` (read every 2 s; written once with the defaults when missing):
//! ```json
//! { "enabled": false, "max_strength": 1.0, "speed": 1.0, "fade_days": 4.0, "tan_hours": 6.0,
//!   "min_refresh_s": 180, "reset": 0 }
//! ```
//! Off by default. While on, her tan per body region lives in `tan_state.json` beside it, and the game's
//! own tan line layer that fits it best is drawn instead of the preset's fixed tan style. Changing
//! `reset` to any other number clears the tan. Turned off, the preset's tan style is back at the next
//! skin refresh and the saved tan stays as it was.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use body_core::CharacterSlot;

use crate::sun_exposure::{self, REGIONS, Settings, SunSample};
use crate::tan_data::{FACE_LAYER, LOWER_AREA, LOWER_LAYERS, LOWER_REGIONS, UPPER_AREA, UPPER_LAYERS, UPPER_REGIONS};
use crate::tan_select::{self, LOWER_WEIGHT, Shown, UPPER_WEIGHT};

pub const CONFIG_FILE: &str = "tan.json";
pub const STATE_FILE: &str = "tan_state.json";
const CONFIG_POLL_MS: u64 = 2_000;
const TICK_MS: u64 = 1_000;
const SAVE_MS: u64 = 60_000;
/// The game clock may jump (loading a save, a cutscene); a jump this long or backwards is not counted.
const MAX_GAP_S: i64 = 3 * 86_400;

/// Only Lucia for now: the layers in `tan_data` are the female ones.
pub(crate) const TAN_SLOT: CharacterSlot = CharacterSlot::Lucia;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Config {
    pub(crate) enabled: bool,
    pub(crate) max_strength: f32,
    pub(crate) settings: Settings,
    pub(crate) min_refresh_s: u64,
    pub(crate) reset: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self { enabled: false, max_strength: 1.0, settings: Settings::default(), min_refresh_s: 180, reset: 0 }
    }
}

pub(crate) fn parse_config(text: &str) -> Option<Config> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let d = Config::default();
    let f = |k: &str, def: f32, lo: f32, hi: f32| {
        v.get(k).and_then(serde_json::Value::as_f64).map_or(def, |x| (x as f32).clamp(lo, hi))
    };
    Some(Config {
        enabled: v.get("enabled").and_then(serde_json::Value::as_bool).unwrap_or(d.enabled),
        max_strength: f("max_strength", d.max_strength, 0.0, 1.0),
        settings: Settings {
            speed: f("speed", d.settings.speed, 0.0, 50.0),
            fade_days: f("fade_days", d.settings.fade_days, 0.05, 365.0),
            tan_hours: f("tan_hours", d.settings.tan_hours, 0.1, 500.0),
        },
        min_refresh_s: v.get("min_refresh_s").and_then(serde_json::Value::as_u64).map_or(d.min_refresh_s, |x| x.clamp(10, 3600)),
        reset: v.get("reset").and_then(serde_json::Value::as_i64).unwrap_or(d.reset),
    })
}

const DEFAULT_CONFIG_TEXT: &str = "{\n  \"enabled\": false,\n  \"max_strength\": 1.0,\n  \"speed\": 1.0,\n  \"fade_days\": 4.0,\n  \"tan_hours\": 6.0,\n  \"min_refresh_s\": 180,\n  \"reset\": 0\n}\n";

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Saved {
    pub(crate) levels: [f32; REGIONS],
    pub(crate) clock: i64,
    pub(crate) reset: i64,
    pub(crate) shown_up: Shown,
    pub(crate) shown_lo: Shown,
}

fn region_name(i: usize) -> &'static str {
    if i < 8 { UPPER_REGIONS[i] } else { LOWER_REGIONS[i - 8] }
}

pub(crate) fn state_json(s: &Saved) -> String {
    let mut levels = serde_json::Map::new();
    for (i, l) in s.levels.iter().enumerate() {
        levels.insert(region_name(i).to_owned(), serde_json::json!((l * 10_000.0).round() / 10_000.0));
    }
    let shown = |z: Shown, layers: &[crate::tan_data::TanLayer]| match z {
        Some((i, p)) => serde_json::json!({ "layer": format!("{:#010x}", layers[i].layer), "percent": p }),
        None => serde_json::Value::Null,
    };
    let v = serde_json::json!({
        "schema_version": 1,
        "levels": levels,
        "game_clock": s.clock,
        "reset": s.reset,
        "upper": shown(s.shown_up, UPPER_LAYERS),
        "lower": shown(s.shown_lo, LOWER_LAYERS),
    });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

pub(crate) fn parse_state(text: &str) -> Option<Saved> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut s = Saved::default();
    let lv = v.get("levels")?;
    for (i, l) in s.levels.iter_mut().enumerate() {
        *l = lv.get(region_name(i)).and_then(serde_json::Value::as_f64).unwrap_or(0.0).clamp(0.0, 1.0) as f32;
    }
    s.clock = v.get("game_clock").and_then(serde_json::Value::as_i64).unwrap_or(0);
    s.reset = v.get("reset").and_then(serde_json::Value::as_i64).unwrap_or(0);
    let shown = |k: &str, layers: &[crate::tan_data::TanLayer]| -> Shown {
        let z = v.get(k)?;
        let hex = z.get("layer")?.as_str()?;
        let h = u32::from_str_radix(hex.trim_start_matches("0x"), 16).ok()?;
        let i = layers.iter().position(|l| l.layer == h)?;
        let p = z.get("percent")?.as_i64()? as i32;
        (p > 0).then_some((i, p.clamp(5, 100)))
    };
    s.shown_up = shown("upper", UPPER_LAYERS);
    s.shown_lo = shown("lower", LOWER_LAYERS);
    Some(s)
}

/// Packs what is shown: bit 63 on, upper index+1 and percent, lower index+1 and percent. 0 = nothing dynamic.
pub(crate) fn pack(up: Shown, lo: Shown) -> u64 {
    let z = |s: Shown| s.map_or(0u64, |(i, p)| (((i as u64) + 1) << 8) | (p as u64 & 0x7F));
    (1u64 << 63) | (z(up) << 16) | z(lo)
}

fn unpack_zone(v: u64, layers: &[crate::tan_data::TanLayer]) -> Option<(u32, i32)> {
    let i = ((v >> 8) & 0xFF) as usize;
    let p = (v & 0x7F) as i32;
    (i > 0 && i <= layers.len() && p > 0).then(|| (layers[i - 1].layer, p))
}

/// What the skin overlay hooks draw for the dynamic tan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DynTan {
    pub(crate) upper: Option<(u32, i32)>,
    pub(crate) lower: Option<(u32, i32)>,
    /// Face and neck, matched to the upper body where they meet (follows `upper`, any face).
    pub(crate) face: Option<(u32, i32)>,
}

/// Face strength that meets the upper layer evenly at the neck.
pub(crate) fn face_for(upper_index: usize, upper_pct: i32) -> Option<(u32, i32)> {
    let neck = UPPER_LAYERS.get(upper_index)?.neck;
    let p = tan_select::percent(upper_pct as f32 / 100.0 * neck, 1.0);
    (p > 0).then_some((FACE_LAYER, p))
}

pub(crate) fn unpack(v: u64) -> Option<DynTan> {
    (v >> 63 == 1).then(|| {
        let ui = ((v >> 24) & 0xFF) as usize;
        let up = unpack_zone(v >> 16, UPPER_LAYERS);
        DynTan {
            upper: up,
            lower: unpack_zone(v, LOWER_LAYERS),
            face: up.and_then(|(_, p)| face_for(ui.checked_sub(1)?, p)),
        }
    })
}

/// Lock-free: read by the render hooks.
static SHOWN: AtomicU64 = AtomicU64::new(0);

/// Packed state for the composer (0 while the dynamic tan is off or for another lead).
pub(crate) fn dyn_bits(slot: CharacterSlot) -> u64 {
    if slot == TAN_SLOT { SHOWN.load(Ordering::Acquire) } else { 0 }
}

#[cfg(test)]
pub(crate) fn set_shown_for_test(v: u64) {
    SHOWN.store(v, Ordering::Release);
}

/// The dynamic tan for `slot`, `None` when the preset's own tan style applies.
pub(crate) fn dyn_for(slot: CharacterSlot) -> Option<DynTan> {
    unpack(dyn_bits(slot))
}

static SAMPLE: Mutex<Option<SunSample>> = Mutex::new(None);
static WANT_SAMPLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The script thread reads the sun only while the dynamic tan is on.
pub(crate) fn wants_sample() -> bool {
    WANT_SAMPLE.load(Ordering::Relaxed)
}

/// From the script thread.
pub(crate) fn set_sample(s: SunSample) {
    *SAMPLE.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
}

/// Whether the played lead is outdoors. False while the sun is not read.
pub(crate) fn is_outside() -> bool {
    wants_sample() && SAMPLE.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|s| s.outside)
}

struct Live {
    root: PathBuf,
    cfg: Config,
    cfg_mtime: Option<std::time::SystemTime>,
    cfg_checked_ms: u64,
    saved: Saved,
    loaded: bool,
    dirty: bool,
    last_tick_ms: u64,
    last_save_ms: u64,
    last_publish_ms: u64,
    said_no_sample: bool,
    last_log_ms: u64,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);

fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

fn publish(l: &mut Live, now: u64) {
    WANT_SAMPLE.store(l.cfg.enabled, Ordering::Relaxed);
    let v = if l.cfg.enabled { pack(l.saved.shown_up, l.saved.shown_lo) } else { 0 };
    if SHOWN.swap(v, Ordering::AcqRel) != v {
        l.last_publish_ms = now;
        crate::state::bump_generation();
        tracing::info!("vi_body [tan]: shown {}", describe(&l.saved, l.cfg.enabled));
    }
}

fn describe(s: &Saved, on: bool) -> String {
    if !on {
        return "off (preset tan style)".to_owned();
    }
    let z = |z: Shown, layers: &[crate::tan_data::TanLayer]| match z {
        Some((i, p)) => format!("{:#010x} ({}) {p}%", layers[i].layer, layers[i].item),
        None => "none".to_owned(),
    };
    let head = if s.shown_up.and_then(|(i, p)| face_for(i, p)).is_some() { "matched to the neck" } else { "none" };
    format!("upper {} lower {} head {head}", z(s.shown_up, UPPER_LAYERS), z(s.shown_lo, LOWER_LAYERS))
}

/// Reads tan.json and tan_state.json. Call at start, before peds spawn, so they are drawn right at once.
pub(crate) fn init(root: &Path) {
    let mut l = Live {
        root: root.to_path_buf(),
        cfg: Config::default(),
        cfg_mtime: None,
        cfg_checked_ms: 0,
        saved: Saved::default(),
        loaded: false,
        dirty: false,
        last_tick_ms: 0,
        last_save_ms: 0,
        last_publish_ms: 0,
        said_no_sample: false,
        last_log_ms: 0,
    };
    let cfg_path = root.join(CONFIG_FILE);
    if !cfg_path.exists() {
        match write_atomic(&cfg_path, DEFAULT_CONFIG_TEXT) {
            Ok(()) => tracing::info!("vi_body [tan]: wrote {} (off)", cfg_path.display()),
            Err(e) => tracing::warn!("vi_body [tan]: could not write {}: {e}", cfg_path.display()),
        }
    }
    reload_config(&mut l, 0);
    if let Ok(t) = std::fs::read_to_string(root.join(STATE_FILE)) {
        match parse_state(&t) {
            Some(s) => {
                l.saved = s;
                l.loaded = true;
            }
            None => tracing::warn!("vi_body [tan]: {STATE_FILE} does not parse, starting untanned"),
        }
    }
    apply_reset(&mut l);
    if !tan_select::even(l.saved.shown_up, l.saved.shown_lo, UPPER_LAYERS, LOWER_LAYERS) {
        // Saved before the layers were matched all round the waist: pick again from the tan she has.
        (l.saved.shown_up, l.saved.shown_lo) = (None, None);
        reselect(&mut l, 0, true);
    }
    publish(&mut l, 0);
    tracing::info!("vi_body [tan]: start, {} ", describe(&l.saved, l.cfg.enabled));
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(l);
}

fn reload_config(l: &mut Live, now: u64) {
    l.cfg_checked_ms = now;
    let path = l.root.join(CONFIG_FILE);
    let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    if mtime.is_some() && mtime == l.cfg_mtime {
        return;
    }
    l.cfg_mtime = mtime;
    match std::fs::read_to_string(&path).ok().as_deref().map(parse_config) {
        Some(Some(c)) => {
            if c != l.cfg {
                tracing::info!("vi_body [tan]: settings {c:?}");
            }
            l.cfg = c;
        }
        Some(None) => tracing::warn!("vi_body [tan]: {CONFIG_FILE} does not parse, keeping the last settings"),
        None => {}
    }
}

fn apply_reset(l: &mut Live) {
    if l.cfg.reset != l.saved.reset {
        tracing::info!("vi_body [tan]: reset {} -> {}: tan cleared", l.saved.reset, l.cfg.reset);
        l.saved = Saved { reset: l.cfg.reset, clock: l.saved.clock, ..Saved::default() };
        l.dirty = true;
    }
}

/// True when a tick would do anything now (so the caller can skip reading what she wears).
pub(crate) fn due(now: u64) -> bool {
    LIVE.lock().ok().and_then(|g| g.as_ref().map(|l| now.saturating_sub(l.last_tick_ms) >= TICK_MS)).unwrap_or(false)
}

/// From the script update, for the played lead only, outside the wardrobe, shops and the first seconds
/// after loading. `worn_slots`: clothing categories of everything she wears; `None` when unknown.
pub(crate) fn tick(now: u64, slot: CharacterSlot, worn_slots: Option<&[u32]>) {
    let mut g = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(l) = g.as_mut() else { return };
    if now.saturating_sub(l.last_tick_ms) < TICK_MS {
        return;
    }
    l.last_tick_ms = now;
    if now.saturating_sub(l.cfg_checked_ms) >= CONFIG_POLL_MS {
        let was = l.cfg;
        reload_config(l, now);
        apply_reset(l);
        if was.enabled != l.cfg.enabled || was.max_strength != l.cfg.max_strength || l.dirty {
            reselect(l, now, true);
        }
    }
    if !l.cfg.enabled || slot != TAN_SLOT {
        save_if_due(l, now, false);
        return;
    }
    let Some(sample) = *SAMPLE.lock().unwrap_or_else(|e| e.into_inner()) else {
        if !l.said_no_sample {
            l.said_no_sample = true;
            tracing::warn!("vi_body [tan]: no sun reading from the game yet (ViceHook script)");
        }
        return;
    };
    let Some(worn) = worn_slots else { return };
    if sample.clock <= 0 {
        return;
    }
    let gap = sample.clock - l.saved.clock;
    if l.saved.clock > 0 && gap > 0 && gap <= MAX_GAP_S {
        let sun = sun_exposure::sun_strength(&sample);
        let cover = sun_exposure::coverage(worn.iter().copied());
        sun_exposure::step(&mut l.saved.levels, gap as f64, sun, &cover, &l.cfg.settings);
        l.dirty = true;
        if now.saturating_sub(l.last_log_ms) >= 300_000 {
            l.last_log_ms = now;
            tracing::info!(
                "vi_body [tan]: hour {:.1} outside={} car={} bike={} rain={:.2} sun={sun:.2} levels {:?}",
                sample.hour, sample.outside, sample.in_vehicle, sample.on_bike, sample.rain,
                l.saved.levels.iter().map(|v| (v * 100.0).round() as i32).collect::<Vec<_>>()
            );
        }
    }
    if gap != 0 {
        l.saved.clock = sample.clock;
    }
    reselect(l, now, false);
    save_if_due(l, now, false);
}

fn reselect(l: &mut Live, now: u64, force: bool) {
    let mut up = [0.0; 8];
    let mut lo = [0.0; 8];
    up.copy_from_slice(&l.saved.levels[..8]);
    lo.copy_from_slice(&l.saved.levels[8..]);
    let (pu, pl) = tan_select::pick_pair(
        (&up, UPPER_LAYERS, &UPPER_AREA, &UPPER_WEIGHT),
        (&lo, LOWER_LAYERS, &LOWER_AREA, &LOWER_WEIGHT),
        (l.saved.shown_up.map(|c| c.0), l.saved.shown_lo.map(|c| c.0)),
    );
    let pct = |z: Option<(usize, f32)>| -> Shown {
        z.map(|(i, s)| (i, tan_select::percent(s, l.cfg.max_strength))).filter(|&(_, p)| p > 0)
    };
    let (want_up, want_lo) = (pct(pu), pct(pl));
    let changed = tan_select::worth_refresh(l.saved.shown_up, want_up) || tan_select::worth_refresh(l.saved.shown_lo, want_lo);
    let gap_ok = now.saturating_sub(l.last_publish_ms) >= l.cfg.min_refresh_s * 1000 || l.last_publish_ms == 0;
    if force || (changed && gap_ok) {
        if changed {
            l.saved.shown_up = want_up;
            l.saved.shown_lo = want_lo;
            l.dirty = true;
        }
        publish(l, now);
    }
}

fn save_if_due(l: &mut Live, now: u64, force: bool) {
    if !l.dirty || (!force && now.saturating_sub(l.last_save_ms) < SAVE_MS) {
        return;
    }
    l.last_save_ms = now;
    let path = l.root.join(STATE_FILE);
    match write_atomic(&path, &state_json(&l.saved)) {
        Ok(()) => l.dirty = false,
        Err(e) => tracing::warn!("vi_body [tan]: could not write {}: {e}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_off_and_clamps() {
        let d = parse_config(DEFAULT_CONFIG_TEXT).unwrap();
        assert_eq!(d, Config::default());
        assert!(!d.enabled);
        let c = parse_config(r#"{"enabled":true,"max_strength":3,"speed":-1,"min_refresh_s":1,"reset":7}"#).unwrap();
        assert!(c.enabled);
        assert_eq!(c.max_strength, 1.0);
        assert_eq!(c.settings.speed, 0.0);
        assert_eq!(c.min_refresh_s, 10);
        assert_eq!(c.reset, 7);
        assert!(parse_config("{ half").is_none());
    }

    #[test]
    fn state_roundtrips() {
        let mut s = Saved { clock: 1_900_000_000, reset: 3, ..Saved::default() };
        s.levels[6] = 0.61;
        s.levels[14] = 0.25;
        s.shown_up = Some((2, 55));
        s.shown_lo = Some((1, 20));
        let back = parse_state(&state_json(&s)).unwrap();
        assert_eq!(back, s);
    }

    /// Days outside from 08:00 to 18:00 in the given clothes; what the picker shows after.
    fn days_in(slots: &[u32], days: u32) -> (Shown, Shown, [f32; REGIONS]) {
        let cfg = Settings::default();
        let cover = sun_exposure::coverage(slots.iter().copied());
        let mut l = [0.0; REGIONS];
        for _ in 0..days {
            for m in (0..24 * 60).step_by(1) {
                let hour = m as f32 / 60.0;
                let s = SunSample { clock: 1, hour, outside: (8.0..18.0).contains(&hour), ..SunSample::default() };
                sun_exposure::step(&mut l, 60.0, sun_exposure::sun_strength(&s), &cover, &cfg);
            }
        }
        let (mut up, mut lo) = ([0.0; 8], [0.0; 8]);
        up.copy_from_slice(&l[..8]);
        lo.copy_from_slice(&l[8..]);
        let (pu, pl) = tan_select::pick_pair(
            (&up, UPPER_LAYERS, &UPPER_AREA, &UPPER_WEIGHT),
            (&lo, LOWER_LAYERS, &LOWER_AREA, &LOWER_WEIGHT),
            (None, None),
        );
        let z = |p: Option<(usize, f32)>| p.map(|(i, s)| (i, tan_select::percent(s, 1.0))).filter(|&(_, p)| p > 0);
        (z(pu), z(pl), l)
    }

    #[test]
    fn days_outside_give_lines_that_follow_the_clothes() {
        // T-shirt + shorts + shoes, three days: sleeve line on the arms, shorts line on the legs.
        let (up, lo, l) = days_in(&[0xB717_4333, 0x9173_11A8, 0xD7C6_BADD], 3);
        let (ui, up_pct) = up.unwrap();
        let (li, lo_pct) = lo.unwrap();
        let u = &UPPER_LAYERS[ui].profile;
        let w = &LOWER_LAYERS[li].profile;
        assert!(u[0] < 0.2 && u[1] < 0.1 && u[6] > 0.8, "upper {} {up_pct}% levels {l:?}", UPPER_LAYERS[ui].item);
        assert!(w[0] == 0.0 && w[2] == 0.0 && w[6] > 0.9, "lower {} {lo_pct}% levels {l:?}", LOWER_LAYERS[li].item);
        assert!((40..=100).contains(&up_pct) && (40..=100).contains(&lo_pct), "{up_pct} {lo_pct}");
        // Bikini (bra + undies): a bikini-like line, chest less tanned than the belly's full tan shape.
        let (up, lo, _) = days_in(&[0xA997_270C, 0x768B_C00A], 3);
        let u = &UPPER_LAYERS[up.unwrap().0];
        let w = &LOWER_LAYERS[lo.unwrap().0];
        assert!(u.profile[1] > 0.7 && u.profile[6] > 0.9, "bikini upper {}", u.item);
        assert!(w.profile[0] < 0.8 && w.profile[4] > 0.9, "bikini lower {}", w.item);
        // Jeans, a hoodie and boots: only the bare hands get a tan, the body none.
        let (up, lo, _) = days_in(&[0x70D4_BE6A, 0x1D4C_528A, 0x777E_C6EF], 3);
        assert!(up.is_none_or(|(i, _)| UPPER_LAYERS[i].profile[0] < 0.2 && UPPER_LAYERS[i].profile[1] < 0.1), "{up:?}");
        assert!(lo.is_none_or(|(_, p)| p <= 10), "{lo:?}");
    }

    #[test]
    fn pack_unpack() {
        assert_eq!(unpack(0), None);
        let v = pack(Some((0, 60)), None);
        let d = unpack(v).unwrap();
        assert_eq!(d.upper, Some((UPPER_LAYERS[0].layer, 60)));
        assert_eq!(d.lower, None);
        let last = LOWER_LAYERS.len() - 1;
        let d = unpack(pack(None, Some((last, 100)))).unwrap();
        assert_eq!(d.lower, Some((LOWER_LAYERS[last].layer, 100)));
        assert_ne!(pack(None, None), 0, "on with no tan yet is still dynamic (draws no tan)");
        // The face follows the upper body: full body tan at 75% gives the face layer at the strength that meets it.
        let full = UPPER_LAYERS.iter().position(|l| l.layer == 0xEB27_9B01).unwrap();
        let d = unpack(pack(Some((full, 75)), None)).unwrap();
        let (h, p) = d.face.unwrap();
        assert_eq!(h, FACE_LAYER);
        assert!((80..=90).contains(&p), "{p}");
        // No upper tan, or an upper shape bare at the neck: no face tan.
        assert_eq!(unpack(pack(None, Some((0, 50)))).unwrap().face, None);
        let bare = UPPER_LAYERS.iter().position(|l| l.neck < 0.01).unwrap();
        assert_eq!(unpack(pack(Some((bare, 60)), None)).unwrap().face, None);
    }
}
