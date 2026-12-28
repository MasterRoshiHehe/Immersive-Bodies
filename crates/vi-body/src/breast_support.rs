//! How much each worn piece holds the breasts up against their hang (`jiggle.rs`, physics.json `sag`).
//!
//! `mods/body_studio/breast_support.json` `{"items": {"0xITEM[:0xVARIANT]": 0.0..1.0}}` is written by the outfit menu
//! (one Support slider for each worn upper-body piece, [`set`]) and read here every 0.5 s. A piece that is not in it gets a
//! default by its kind ([`default_support`]). What she wears holds as much as its firmest piece.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::SystemTime;

use crate::wardrobe_naked::WornPiece;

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

#[derive(Default)]
struct Runtime {
    last_poll_ms: u64,
    sig: Option<(SystemTime, u64)>,
    items: Items,
    /// Changed by the menu and not in the file yet.
    unsaved: bool,
}

/// By piece, and by its colour or style if the file names one.
type Items = BTreeMap<(u32, Option<u32>), f32>;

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
            let (Some(key), Some(x)) = (crate::garment_fixes::parse_key(k), v.as_f64().filter(|f| f.is_finite())) else {
                tracing::warn!("vi_body [breast support]: entry {k:?} skipped (0xITEM or 0xITEM:0xVARIANT, a number)");
                continue;
            };
            out.insert(key, (x as f32).clamp(0.0, 1.0));
        }
    }
    Some(out)
}

fn write(items: &Items) -> String {
    let list: serde_json::Map<_, _> = items
        .iter()
        .map(|(&(item, variant), &x)| {
            let key = variant.map_or_else(|| format!("0x{item:08X}"), |v| format!("0x{item:08X}:0x{v:08X}"));
            (key, ((f64::from(x) * 100.0).round() / 100.0).into())
        })
        .collect();
    format!("{:#}\n", serde_json::json!({ "items": list }))
}

/// The menu's slider: `to` for the piece in every style, `None` for what its kind has. In the file with the next poll.
pub(crate) fn set(item: u32, to: Option<f32>) {
    with_rt(|rt| {
        rt.items.retain(|k, _| k.0 != item);
        rt.items.extend(to.map(|x| ((item, None), x.clamp(0.0, 1.0))));
        rt.unsaved = true;
    });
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

fn support_in(items: &Items, p: &WornPiece) -> f32 {
    items
        .get(&(p.item, Some(p.variant)))
        .or_else(|| items.get(&(p.item, None)))
        .copied()
        .unwrap_or_else(|| default_support(p.slot, p.item))
}

/// What she wears holds as much as its firmest piece (0 = nothing holds, 1 = held fully up).
pub(crate) fn support(worn: &[WornPiece]) -> f32 {
    with_rt(|rt| worn.iter().filter(|p| p.item != 0).map(|p| support_in(&rt.items, p)).fold(0.0, f32::max))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(support_in(&items, &w(0x20, 0, tee)), 1.0);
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
        set(0xF002, Some(0.7));
        set(0xF001, None);
        poll(10_100, &root);
        assert!(std::fs::read_to_string(&file).unwrap().contains("F001"), "not at every step of the slider");
        poll(10_600, &root);
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(parse(&text).unwrap(), BTreeMap::from([((0xF002, None), 0.7)]), "{text}");
        poll(11_200, &root);
        assert_eq!((support_of(&tee(0xF001, 1)), support_of(&tee(0xF002, 5))), (Some(0.5), Some(0.7)));
        set(0xF002, None);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
