//! What each worn piece does to the breasts: how much it holds them up against their hang (`jiggle.rs`, physics.json
//! `sag`), and the breast sliders the player has set for it.
//!
//! `mods/body_studio/breast_support.json` `{"items": {"0xITEM[:0xVARIANT]": ...}}` is written by the outfit menu ([`set`],
//! [`clear`]) and read here every 0.5 s. An entry is a number, the support alone (`0.0..2.0`), or
//! `{"support": 0.5, "set": 3, "gcbreasts": 1.2, "sag": 0.4}` with any of [`SLIDERS`]. A piece without a support gets a
//! default by its kind ([`default_support`]). What she wears holds as much as its firmest piece.
//!
//! A slider that is set takes the place of the one of her body while the piece is worn; the others stay hers. With two
//! such pieces on, the one that was changed last (`set`, a count) wins, so that a change always shows.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::SystemTime;

use body_core::{BodyGender, BodyPreset};

use crate::skin_room::Motion;
use crate::wardrobe_naked::WornPiece;

/// Of the slider and the file: 0 holds nothing, 1 holds the breasts fully up against their hang, 2 is a push-up.
pub const SUPPORT_RANGE: (f32, f32) = (0.0, 2.0);
pub const FILE: &str = "breast_support.json";
const POLL_MS: u64 = 500;

/// Bras, the plain top the game puts below clothes, swimsuits.
const FIRM_SLOTS: [u32; 3] = [0xA997_270C, 0x3459_6CE1, 0x1FA3_2872];
/// The bra below nearly all of Lucia's outfits (no slot of its own in some looks).
const GAME_BRA: u32 = 0x4940_0CA6;
/// T-shirts, tank tops, sweatshirts, sweaters, and one-pieces (dresses, bodysuits, jumpsuits...).
const CLOSED: [u32; 11] = [
    0xB717_4333, 0x3F50_F104, 0x690F_FEE0, 0x1F46_FAEE, 0xE067_789F, 0xA292_6F9B, 0xAC82_AD6B, 0x8024_7D56, 0xA90A_E93C,
    0xBCFE_AD6C, 0xF2A8_5059,
];
/// Can be open in front: shirts, hoodies, jackets, body warmers, coats, vests, other tops.
const OPEN: [u32; 7] = [0x1B3E_549C, 0x70D4_BE6A, 0xB82D_0DBA, 0xAC64_1C9A, 0xE06D_30CE, 0x485E_E834, 0x96B7_9275];

/// Support a piece has when the file does not name it: a bra or swimsuit 0.8, a closed top or one-piece 0.5, a top
/// that can be open 0.3, anything else (not over the chest) 0.
pub(crate) fn default_support(slot: u32, item: u32) -> f32 {
    if item == GAME_BRA || FIRM_SLOTS.contains(&slot) {
        0.8
    } else if CLOSED.contains(&slot) {
        0.5
    } else if OPEN.contains(&slot) {
        0.3
    } else {
        0.0
    }
}

/// The breast sliders of the body menu, by the names they have in the file.
pub const SLIDERS: [&str; 12] = [
    "gcbreasts",
    "gcbreastheight",
    "gcbreastspacing",
    "gccleavage",
    "gcplasticbreasts",
    "gcweightchest",
    "gcmusclechest",
    BONE,
    SAG,
    BOUNCE,
    SOFTNESS,
    SETTLING,
];
pub const BONE: &str = "bone";
pub const SAG: &str = "sag";
pub const BOUNCE: &str = "bounce";
pub const SOFTNESS: &str = "softness";
pub const SETTLING: &str = "settling";

type Sliders = BTreeMap<&'static str, f32>;

/// What the file has for a piece.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Entry {
    support: Option<f32>,
    sliders: Sliders,
    /// Higher: changed later.
    set: u32,
}

/// The sliders that the worn pieces set.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Fit(Sliders);

impl Fit {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Her body with these sliders. Only ever for the copy that is shown.
    pub(crate) fn shape(&self, preset: &mut Option<BodyPreset>) {
        for (&key, &x) in self.0.iter().filter(|(k, _)| **k == BONE || k.starts_with("gc")) {
            let body = preset.get_or_insert_with(|| BodyPreset::stock("Vanilla Stock", BodyGender::Female));
            if key == BONE { body.bones.breast_bone_scale = x } else { body.set_morph(key, x) }
        }
    }

    pub(crate) fn motion(&self) -> Motion {
        let at = |key| self.0.get(key).copied();
        Motion { bounce: at(BOUNCE), softness: at(SOFTNESS), settling: at(SETTLING), sag: at(SAG) }
    }
}

/// The sag that looks the same without the clothes' support: what a top starts at.
pub(crate) fn held_sag(sag: f32, support: f32) -> f32 {
    if support > 1.0 { sag.min(1.0 - support) } else if sag > 0.0 { sag * (1.0 - support) } else { sag }
}

#[derive(Default)]
struct Runtime {
    last_poll_ms: u64,
    sig: Option<(SystemTime, u64)>,
    items: Items,
    /// Changed by the menu and not in the file yet.
    unsaved: bool,
    /// Her body without what the clothes set, for the menu.
    body: Option<BodyPreset>,
    /// By ped: what was put on last.
    shown: Vec<(usize, Fit)>,
}

/// By piece, and by its colour or style if the file names one.
type Items = BTreeMap<(u32, Option<u32>), Entry>;

static RT: Mutex<Option<Runtime>> = Mutex::new(None);

fn with_rt<R>(f: impl FnOnce(&mut Runtime) -> R) -> R {
    let mut g = RT.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Runtime::default))
}

/// `None` when the text is not a whole, valid file (keep the last good one then).
pub(crate) fn parse(text: &str) -> Option<Items> {
    let root: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut out = BTreeMap::new();
    if let Some(list) = root.as_object()?.get("items").and_then(|v| v.as_object()) {
        for (k, v) in list {
            let number = |v: &serde_json::Value| v.as_f64().filter(|f| f.is_finite()).map(|f| f as f32);
            let support = |v| number(v).map(|x| x.clamp(SUPPORT_RANGE.0, SUPPORT_RANGE.1));
            let entry = match v.as_object() {
                Some(o) => Some(Entry {
                    support: o.get("support").and_then(support),
                    sliders: SLIDERS.iter().filter_map(|&s| Some((s, number(o.get(s)?)?))).collect(),
                    set: o.get("set").and_then(|n| n.as_u64()).map_or(0, |n| n.min(u64::from(u32::MAX / 2)) as u32),
                }),
                None => support(v).map(|x| Entry { support: Some(x), ..Default::default() }),
            };
            let (Some(key), Some(entry)) = (crate::garment_fixes::parse_key(k), entry) else {
                tracing::warn!("vi_body [breast support]: entry {k:?} skipped (0xITEM or 0xITEM:0xVARIANT, a number or sliders)");
                continue;
            };
            out.insert(key, entry);
        }
    }
    Some(out)
}

fn write(items: &Items) -> String {
    let list: serde_json::Map<_, _> = items
        .iter()
        .map(|(&(item, variant), entry)| {
            let number = |x: f32| serde_json::Value::from((f64::from(x) * 1000.0).round() / 1000.0);
            let key = variant.map_or_else(|| format!("0x{item:08X}"), |v| format!("0x{item:08X}:0x{v:08X}"));
            let support = entry.support.map(number);
            if entry.sliders.is_empty() {
                return (key, support.unwrap_or_default());
            }
            let mut all: serde_json::Map<_, _> = entry.sliders.iter().map(|(k, &x)| ((*k).to_owned(), number(x))).collect();
            all.extend(support.map(|x| ("support".to_owned(), x)));
            all.insert("set".to_owned(), entry.set.into());
            (key, all.into())
        })
        .collect();
    format!("{:#}\n", serde_json::json!({ "items": list }))
}

/// The menu's slider: `to` for the piece in every style, `None` to follow her body again. In the file with the next
/// poll. Sag without a value of its own also forgets a support that was set.
pub(crate) fn set(piece: &WornPiece, slider: &'static str, to: Option<f32>) {
    with_rt(|rt| {
        let mut entry = entry_in(&rt.items, piece).cloned().unwrap_or_default();
        match to {
            Some(x) => _ = entry.sliders.insert(slider, x),
            None => _ = entry.sliders.remove(slider),
        }
        if slider == SAG && to.is_none() {
            entry.support = None;
        }
        entry.set = rt.items.values().map(|e| e.set).max().unwrap_or(0) + 1;
        rt.items.retain(|k, _| k.0 != piece.item);
        if entry.support.is_some() || !entry.sliders.is_empty() {
            rt.items.insert((piece.item, None), entry);
        }
        rt.unsaved = true;
    });
}

/// The piece leaves her breasts as they are, but for what its kind holds up.
pub(crate) fn clear(item: u32) {
    with_rt(|rt| {
        rt.items.retain(|k, _| k.0 != item);
        rt.unsaved = true;
    });
}

/// A slider of the piece, if it is set.
pub(crate) fn slider_of(piece: &WornPiece, slider: &str) -> Option<f32> {
    with_rt(|rt| entry_in(&rt.items, piece)?.sliders.get(slider).copied())
}

/// How many sliders of the piece are set.
pub(crate) fn set_in(piece: &WornPiece) -> usize {
    with_rt(|rt| entry_in(&rt.items, piece).map_or(0, |e| e.sliders.len()))
}

/// Her body as it is without her clothes' own sliders.
pub(crate) fn body() -> BodyPreset {
    with_rt(|rt| rt.body.clone()).unwrap_or_else(|| BodyPreset::stock("Vanilla Stock", BodyGender::Female))
}

pub(crate) fn remember_body(body: Option<&BodyPreset>) {
    with_rt(|rt| {
        if rt.body.as_ref() != body {
            rt.body = body.cloned();
        }
    });
}

/// Everything the worn pieces set.
pub(crate) fn fit(worn: &[WornPiece]) -> Fit {
    with_rt(|rt| fit_in(&rt.items, worn))
}

fn fit_in(items: &Items, worn: &[WornPiece]) -> Fit {
    let mut all: Vec<_> = worn.iter().filter(|p| p.item != 0).filter_map(|p| entry_in(items, p)).collect();
    all.sort_by_key(|e| e.set);
    Fit(all.into_iter().flat_map(|e| e.sliders.iter().map(|(&k, &x)| (k, x))).collect())
}

/// Whether this ped was shown with other sliders until now.
pub(crate) fn is_new_for(ped: usize, fit: &Fit) -> bool {
    const KEEP: usize = 4;
    with_rt(|rt| match rt.shown.iter_mut().find(|(p, _)| *p == ped) {
        Some((_, is)) => std::mem::replace(is, fit.clone()) != *fit,
        None => {
            if rt.shown.len() >= KEEP {
                rt.shown.remove(0);
            }
            rt.shown.push((ped, fit.clone()));
            !fit.is_empty()
        }
    })
}

/// Main loop: writes what the menu changed, or reads the file again when it changed (at most every 0.5 s).
pub fn poll(now: u64, root: &Path) {
    let path = root.join(FILE);
    let sig_of = |path: &Path| std::fs::metadata(path).ok().map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()));
    let changed = with_rt(|rt| {
        let due = rt.unsaved && now.saturating_sub(rt.last_poll_ms) >= POLL_MS;
        due.then(|| {
            (rt.last_poll_ms, rt.unsaved) = (now, false);
            write(&rt.items)
        })
    });
    if let Some(text) = changed {
        let tmp = path.with_extension("json.tmp");
        match std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path)) {
            Ok(()) => with_rt(|rt| rt.sig = sig_of(&path)),
            Err(e) => tracing::warn!("vi_body [breast support]: {FILE} not saved: {e}"),
        }
        return;
    }
    let due = with_rt(|rt| {
        if now.saturating_sub(rt.last_poll_ms) < POLL_MS {
            return None;
        }
        rt.last_poll_ms = now;
        let sig = sig_of(&path);
        (sig != rt.sig).then_some(sig)
    });
    let Some(sig) = due else { return };
    let parsed = match sig {
        None => Some(BTreeMap::new()),
        Some(_) => std::fs::read_to_string(&path).ok().and_then(|t| parse(&t)),
    };
    with_rt(|rt| match parsed {
        Some(items) => {
            if rt.items != items {
                tracing::info!("vi_body [breast support]: {} piece(s) set in {FILE}", items.len());
            }
            rt.sig = sig;
            rt.items = items;
        }
        None => tracing::warn!("vi_body [breast support]: {FILE} does not parse; keeping the last good one"),
    });
}

/// Support of one piece, for the outfit menu: its colour in the file, then the piece in any colour, then its kind.
/// `None` for what does not hold the chest.
pub(crate) fn support_of(piece: &WornPiece) -> Option<f32> {
    with_rt(|rt| {
        let named = rt.items.keys().any(|k| k.0 == piece.item);
        (named || default_support(piece.slot, piece.item) > 0.0).then(|| support_in(&rt.items, piece))
    })
}

fn entry_in<'a>(items: &'a Items, p: &WornPiece) -> Option<&'a Entry> {
    items.get(&(p.item, Some(p.variant))).or_else(|| items.get(&(p.item, None)))
}

fn support_in(items: &Items, p: &WornPiece) -> f32 {
    entry_in(items, p).and_then(|e| e.support).unwrap_or_else(|| default_support(p.slot, p.item))
}

/// What she wears holds as much as its firmest piece ([`SUPPORT_RANGE`]).
pub(crate) fn support(worn: &[WornPiece]) -> f32 {
    with_rt(|rt| worn.iter().filter(|p| p.item != 0).map(|p| support_in(&rt.items, p)).fold(0.0, f32::max))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// As a file from before the sliders has it.
    pub(crate) fn support(item: u32, x: f32) {
        with_rt(|rt| rt.items.insert((item, None), Entry { support: Some(x), ..Default::default() }));
    }

    fn w(item: u32, variant: u32, slot: u32) -> WornPiece {
        WornPiece { item, variant, slot }
    }

    #[test]
    fn the_file_wins_then_the_kind_of_piece() {
        let items = parse(r#"{"items": {"0x10": 0.1, "0x10:0x2": 0.9, "0x20": 7, "nonsense": 1, "0x30": "x"}}"#).unwrap();
        assert_eq!(items.len(), 2 + 1, "two good keys and 0x20 clamped");
        let tee = 0xB717_4333;
        assert_eq!(support_in(&items, &w(0x10, 1, tee)), 0.1);
        assert_eq!(support_in(&items, &w(0x10, 2, tee)), 0.9);
        assert_eq!(support_in(&items, &w(0x20, 0, tee)), 2.0);
        assert_eq!(support_in(&items, &w(0x40, 0, tee)), 0.5);
        assert_eq!(support_in(&items, &w(0x40, 0, 0xA997_270C)), 0.8);
        assert_eq!(support_in(&items, &w(GAME_BRA, 0, 0)), 0.8);
        assert_eq!(support_in(&items, &w(0x40, 0, 0x70D4_BE6A)), 0.3);
        assert_eq!(support_in(&items, &w(0x40, 0, 0xD7C6_BADD)), 0.0, "shoes hold nothing up");
        assert!(parse("{\"items\": ").is_none());
        assert_eq!(parse(&write(&items)).unwrap(), items);
    }

    #[test]
    fn the_menus_changes_go_to_the_file_and_come_back() {
        let root = std::env::temp_dir().join(format!("vi_breast_support_{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join(FILE);
        std::fs::write(&file, r#"{"items": {"0xF001": 0.25, "0xF002:0x5": 0.9}}"#).unwrap();
        poll(10_000, &root);
        let tee = |item, variant| w(item, variant, 0xB717_4333);
        assert_eq!((support_of(&tee(0xF001, 1)), support_of(&tee(0xF002, 5)), support_of(&tee(0xF003, 1))), (Some(0.25), Some(0.9), Some(0.5)));
        assert_eq!(support_of(&w(0xF004, 1, 0xD7C6_BADD)), None, "shoes");
        set(&tee(0xF002, 5), SAG, Some(0.7));
        set(&tee(0xF002, 5), "gcbreasts", Some(1.5));
        clear(0xF001);
        poll(10_100, &root);
        assert!(std::fs::read_to_string(&file).unwrap().contains("F001"), "not at every step of the slider");
        poll(10_600, &root);
        let text = std::fs::read_to_string(&file).unwrap();
        let entry = Entry { support: Some(0.9), sliders: Sliders::from([("gcbreasts", 1.5), (SAG, 0.7)]), set: 2 };
        assert_eq!(parse(&text).unwrap(), BTreeMap::from([((0xF002, None), entry)]), "{text}");
        poll(11_200, &root);
        assert_eq!((support_of(&tee(0xF001, 1)), support_of(&tee(0xF002, 5))), (Some(0.5), Some(0.9)));
        assert_eq!((slider_of(&tee(0xF002, 8), SAG), set_in(&tee(0xF002, 8))), (Some(0.7), 2), "in every colour");
        set(&tee(0xF002, 5), SAG, None);
        assert_eq!((support_of(&tee(0xF002, 5)), set_in(&tee(0xF002, 5))), (Some(0.5), 1), "as its kind holds");
        clear(0xF002);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_tops_sliders_take_the_place_of_her_bodys() {
        let items = parse(
            r#"{"items": {"0x10": {"gcbreasts": 1.5, "sag": -1, "set": 4}, "0x20": {"gcbreasts": 0.5, "bone": 1.2, "bounce": 0.1, "set": 9, "what": 1}, "0x30": 0.4}}"#,
        )
        .unwrap();
        let (tee, bra, vest) = (w(0x10, 1, 0xB717_4333), w(0x20, 1, 0xA997_270C), w(0x30, 1, 0x485E_E834));
        let mut her = Some(BodyPreset::stock("x", BodyGender::Female));
        her.as_mut().unwrap().set_morph("gcbreasts", 2.0);
        her.as_mut().unwrap().set_morph("gcbutt", 1.0);
        let shaped = |worn: &[WornPiece]| {
            let mut p = her.clone();
            fit_in(&items, worn).shape(&mut p);
            let p = p.unwrap();
            (p.get_morph("gcbreasts"), p.get_morph("gcbutt"), p.bones.breast_bone_scale)
        };
        assert_eq!(shaped(&[vest]), (2.0, 1.0, 1.0), "support alone leaves her shape");
        assert_eq!(shaped(&[tee, vest]), (1.5, 1.0, 1.0));
        assert_eq!(shaped(&[bra, tee]), (0.5, 1.0, 1.2), "the one changed last");
        assert_eq!(fit_in(&items, &[bra, tee]).motion(), Motion { bounce: Some(0.1), sag: Some(-1.0), ..Default::default() });
        let mut none = None;
        fit_in(&items, &[vest]).shape(&mut none);
        assert!(none.is_none(), "the game's own body stays the game's");
        fit_in(&items, &[tee]).shape(&mut none);
        assert_eq!(none.unwrap().get_morph("gcbreasts"), 1.5);
        assert_eq!(parse(&write(&items)).unwrap(), items);
    }

    #[test]
    fn a_saved_support_becomes_the_sag_a_top_starts_at() {
        assert_eq!(held_sag(1.0, 0.25), 0.75);
        assert_eq!(held_sag(0.8, 1.0), 0.0);
        assert_eq!(held_sag(1.0, 2.0), -1.0, "a push-up is the firm end");
        assert_eq!(held_sag(-0.5, 0.5), -0.5);
        for (sag, support) in [(1.0, 0.25), (0.4, 0.8), (-0.5, 0.5), (2.0, 0.5)] {
            let (a, b) = (crate::sag_shape::hold(sag, support), crate::sag_shape::hold(held_sag(sag, support), 0.0));
            assert!((a.height - b.height).abs() < 0.03 && (a.turn - b.turn).abs() < 1e-5, "{sag} {support}");
        }
    }

    #[test]
    fn a_new_fit_is_told_once() {
        let fit = |x| Fit(Sliders::from([("gcbreasts", x)]));
        assert!(!is_new_for(0xD1, &Fit::default()));
        assert!(is_new_for(0xD1, &fit(1.0)));
        assert!(!is_new_for(0xD1, &fit(1.0)));
        assert!(is_new_for(0xD1, &Fit::default()));
    }
}
