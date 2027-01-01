//! What each worn piece does to the breasts: how much it holds them up against their hang (`jiggle.rs`, physics.json
//! `sag`), and the breast sliders the player has set for it.
//!
//! `mods/body_studio/breast_support.json` `{"items": {"0xITEM[:0xVARIANT]": ...}}` is written by the outfit menu ([`set`],
//! [`clear`]) and read here every 0.5 s. An entry is a number, the support alone (`0.0..2.0`), or
//! `{"support": 0.5, "tightness": 1.0, "set": 3, "gcbreasts": 1.2, "sag": 0.4}` with any of [`SLIDERS`]. A piece without a
//! support holds nothing up, so that the breasts are those of her body with every top that the player has not changed.
//! Without a tightness it gets a default by its kind ([`default_tightness`]), and `"size": 0.8` is the same piece a size
//! smaller, which presses more ([`Entry::tightness`]). What she wears holds as much as its firmest
//! piece and presses as much as its tightest.
//!
//! A slider that is set takes the place of the one of her body while the piece is worn; the others stay hers. With two
//! such pieces on, the one that was changed last (`set`, a count) wins, so that a change always shows.
//!
//! `breast_presets.json` `{"presets": {"Tight": {...}}}` has such entries under a name, to put on other pieces
//! ([`save_preset`], [`wear_preset`]). A piece gets a copy, and remembers the name (`preset`). What an entry has that is
//! not known here is kept and goes along.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use body_core::{BodyGender, BodyPreset};

use crate::skin_room::Motion;
use crate::top_press::fit::Tune;
use crate::wardrobe_naked::WornPiece;

/// Of the slider and the file: 0 holds nothing, 1 holds the breasts fully up against their hang, 2 is a push-up.
pub const SUPPORT_RANGE: (f32, f32) = (0.0, 2.0);
/// Of the menu's Top Size: 1 fits as the piece was made, less is smaller.
pub const TOP_SIZE_RANGE: (f32, f32) = (0.5, 1.3);
/// How much tighter a piece gets, per size: at half its size a bra presses 2.5 times as much, at 1.3 nearly nothing.
const TIGHTER: f32 = 3.0;
const MOST_TIGHT: f32 = 2.5;
pub const FILE: &str = "breast_support.json";
const PRESETS_FILE: &str = "breast_presets.json";
const POLL_MS: u64 = 500;

/// Bras, the plain top the game puts below clothes, swimsuits.
pub(crate) const FIRM_SLOTS: [u32; 3] = [0xA997_270C, 0x3459_6CE1, 0x1FA3_2872];
/// The bra below nearly all of Lucia's outfits (no slot of its own in some looks).
pub(crate) const GAME_BRA: u32 = 0x4940_0CA6;
/// T-shirts, tank tops, sweatshirts, sweaters, one-pieces (dresses, bodysuits, jumpsuits...) and the bath towel's slot.
const CLOSED: [u32; 12] = [
    0x93D8_D754,
    0xB717_4333, 0x3F50_F104, 0x690F_FEE0, 0x1F46_FAEE, 0xE067_789F, 0xA292_6F9B, 0xAC82_AD6B, 0x8024_7D56, 0xA90A_E93C,
    0xBCFE_AD6C, 0xF2A8_5059,
];
/// Can be open in front: shirts, hoodies, jackets, body warmers, coats, vests, other tops.
const OPEN: [u32; 7] = [0x1B3E_549C, 0x70D4_BE6A, 0xB82D_0DBA, 0xAC64_1C9A, 0xE06D_30CE, 0x485E_E834, 0x96B7_9275];

/// Whether pieces of this kind go over the chest.
pub(crate) fn is_over_chest(slot: u32, item: u32) -> bool {
    item == GAME_BRA || FIRM_SLOTS.contains(&slot) || CLOSED.contains(&slot) || OPEN.contains(&slot)
}

/// How tight a piece sits when the file has no `tightness` for it (0 presses nothing, 2 is far too small). How close its
/// cloth lies to the skin counts on top of this (`top_press`).
pub(crate) fn default_tightness(slot: u32, item: u32) -> f32 {
    if item == GAME_BRA || FIRM_SLOTS.contains(&slot) {
        1.0
    } else if CLOSED.contains(&slot) {
        0.7
    } else if OPEN.contains(&slot) {
        0.4
    } else {
        0.0
    }
}

/// About how big the breasts are with these sliders, 1 = the game's own (measured on the bones: 1.8 at Breasts 2.19).
pub(crate) fn size(body: Option<&BodyPreset>) -> f32 {
    let Some(body) = body else { return 1.0 };
    let bone = body.bones.breast_bone_scale;
    let bone = if bone.is_finite() && bone > 0.0 { bone } else { 1.0 };
    ((1.0 + 0.37 * body.get_morph("gcbreasts")) * bone).clamp(0.5, 4.0)
}

/// The breast sliders of the body menu, by the names they have in the file.
pub const SLIDERS: [&str; 20] = [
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
    WEIGHT,
    CLEAVAGE,
    IN_TOP,
    UP,
    DOWN,
    FORWARD,
    BACK,
    LEFT_RIGHT,
];
pub const BONE: &str = "bone";
pub const SAG: &str = "sag";
pub const BOUNCE: &str = "bounce";
pub const SOFTNESS: &str = "softness";
pub const SETTLING: &str = "settling";
pub const UP: &str = "swing_up";
pub const DOWN: &str = "swing_down";
pub const FORWARD: &str = "swing_forward";
pub const BACK: &str = "swing_back";
/// One value for both sides, from before they were apart: read as both, never written.
const UP_DOWN: &str = "swing_up_down";
const BACK_FORTH: &str = "swing_back_forth";
pub const LEFT_RIGHT: &str = "swing_left_right";
/// Read once it is in `SLIDERS` (with its row in the outfit menu's `SHAPE`).
pub const WEIGHT: &str = "weight";
/// How far what the top leaves bare bounces, and what is in it.
pub const CLEAVAGE: &str = "cleavage_bounce";
pub const IN_TOP: &str = "top_bounce";

type Sliders = BTreeMap<&'static str, f32>;

/// What the file has for a piece.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Entry {
    support: Option<f32>,
    sliders: Sliders,
    /// Higher: changed later.
    set: u32,
    /// The preset it was taken from or saved as.
    preset: Option<String>,
    /// How big the piece is on her ([`TOP_SIZE_RANGE`]). It belongs to the piece and not to the shape of the breasts: no
    /// preset has it, and [`clear`] leaves it.
    size: Option<f32>,
    /// Whether the cloth goes straight from one breast to the other (`bridge`). `None`: as the rule says. The piece's own,
    /// as its size.
    bridge: Option<bool>,
    /// The user's own share of the usual way a smaller size takes ([`Tune`]), the piece's own as its size. `None`: the usual.
    tune: [Option<f32>; 8],
    /// `tightness` (`top_press`), which the menu has no slider for, and what this version does not know.
    more: serde_json::Map<String, serde_json::Value>,
}

impl Entry {
    fn is_empty(&self) -> bool {
        self.is_same_piece(&Self::default()) && self.has_no_shape()
    }

    /// What belongs to the piece and not to the shape of the breasts, and nothing else.
    fn piece(&self) -> Self {
        Self { size: self.size, bridge: self.bridge, tune: self.tune, ..Default::default() }
    }

    fn is_same_piece(&self, other: &Self) -> bool {
        (self.size, self.bridge, self.tune) == (other.size, other.bridge, other.tune)
    }

    fn has_no_shape(&self) -> bool {
        self.support.is_none() && self.sliders.is_empty() && self.more.is_empty()
    }

    fn tightness(&self, by_kind: f32) -> f32 {
        let made = self.more.get("tightness").and_then(|x| x.as_f64()).map_or(by_kind, |x| (x as f32).clamp(0.0, 2.0));
        (made * (1.0 + (1.0 - self.size.unwrap_or(1.0)) * TIGHTER)).clamp(0.0, MOST_TIGHT)
    }

    fn is_same(&self, other: &Self) -> bool {
        (self.support, &self.sliders, &self.more) == (other.support, &other.sliders, &other.more)
    }

    fn from_json(v: &serde_json::Value) -> Option<Self> {
        let number = |v: &serde_json::Value| v.as_f64().filter(|f| f.is_finite()).map(|f| f as f32);
        let support = |v| number(v).map(|x| x.clamp(SUPPORT_RANGE.0, SUPPORT_RANGE.1));
        let Some(o) = v.as_object() else {
            return support(v).map(|x| Self { support: Some(x), ..Default::default() });
        };
        let is_known =
            |k: &str| ["support", "size", "bridge", "set", "preset", UP_DOWN, BACK_FORTH].contains(&k) || TUNES.contains(&k) || SLIDERS.contains(&k);
        Some(Self {
            support: o.get("support").and_then(support),
            sliders: SLIDERS
                .iter()
                .filter_map(|&s| {
                    let both = match s {
                        UP | DOWN => Some(UP_DOWN),
                        FORWARD | BACK => Some(BACK_FORTH),
                        _ => None,
                    };
                    let v = o.get(s).and_then(number).or_else(|| number(o.get(both?)?))?;
                    Some((s, v))
                })
                .collect(),
            set: o.get("set").and_then(|n| n.as_u64()).map_or(0, |n| n.min(u64::from(u32::MAX / 2)) as u32),
            preset: o.get("preset").and_then(|n| n.as_str()).map(str::to_owned),
            size: o.get("size").and_then(number).map(|x| x.clamp(TOP_SIZE_RANGE.0, TOP_SIZE_RANGE.1)),
            bridge: o.get("bridge").and_then(|b| b.as_bool()),
            tune: std::array::from_fn(|k| o.get(TUNES[k]).and_then(number).map(|x| x.clamp(0.0, Tune::LIMITS[k]))),
            more: o.iter().filter(|(k, _)| !is_known(k)).map(|(k, v)| (k.clone(), v.clone())).collect(),
        })
    }

    /// A support alone is written as the number that it always was.
    fn to_json(&self) -> serde_json::Value {
        let number = |x: f32| serde_json::Value::from((f64::from(x) * 1000.0).round() / 1000.0);
        let support = self.support.map(number);
        if self.sliders.is_empty() && self.more.is_empty() && self.preset.is_none() && self.is_same_piece(&Self::default()) {
            return support.unwrap_or_default();
        }
        let mut all = self.more.clone();
        all.extend(self.sliders.iter().map(|(k, &x)| ((*k).to_owned(), number(x))));
        all.extend(support.map(|x| ("support".to_owned(), x)));
        all.extend(self.size.map(|x| ("size".to_owned(), number(x))));
        all.extend(self.bridge.map(|b| ("bridge".to_owned(), b.into())));
        all.extend(TUNES.iter().zip(self.tune).filter_map(|(k, x)| Some(((*k).to_owned(), number(x?)))));
        all.extend(self.preset.clone().map(|n| ("preset".to_owned(), n.into())));
        all.insert("set".to_owned(), self.set.into());
        all.into()
    }
}

/// The sliders that the worn pieces set.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Fit(Sliders);

impl Fit {
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the clothes have their own value for this one of [`SLIDERS`].
    pub(crate) fn sets(&self, slider: &str) -> bool {
        self.0.contains_key(slider)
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
        Motion {
            bounce: at(BOUNCE),
            softness: at(SOFTNESS),
            settling: at(SETTLING),
            sag: at(SAG),
            up: at(UP),
            down: at(DOWN),
            forward: at(FORWARD),
            back: at(BACK),
            left_right: at(LEFT_RIGHT),
            weight: at(WEIGHT),
            cleavage: at(CLEAVAGE),
            in_top: at(IN_TOP),
        }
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
    /// By name. `None`: not read yet.
    presets: Option<BTreeMap<String, Entry>>,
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
            let (Some(key), Some(entry)) = (crate::garment_fixes::parse_key(k), Entry::from_json(v)) else {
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
            (variant.map_or_else(|| format!("0x{item:08X}"), |v| format!("0x{item:08X}:0x{v:08X}")), entry.to_json())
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
        rt.put(piece.item, entry);
    });
}

/// Several sliders at once, for the piece in every style.
pub(crate) fn set_all(piece: &WornPiece, sliders: &Sliders) {
    with_rt(|rt| {
        let mut entry = entry_in(&rt.items, piece).cloned().unwrap_or_default();
        entry.sliders.extend(sliders);
        rt.put(piece.item, entry);
    });
}

impl Runtime {
    /// The entry of the piece in every style, as the one that was changed last.
    fn put(&mut self, item: u32, mut entry: Entry) {
        entry.set = self.items.values().map(|e| e.set).max().unwrap_or(0) + 1;
        self.items.retain(|k, _| k.0 != item);
        if !entry.is_empty() {
            self.items.insert((item, None), entry);
        }
        self.unsaved = true;
    }
}

/// The size of a piece ([`TOP_SIZE_RANGE`]), `None` for as it was made.
pub(crate) fn set_top_size(piece: &WornPiece, to: Option<f32>) {
    with_rt(|rt| {
        let entry = entry_in(&rt.items, piece).cloned().unwrap_or_default();
        rt.put(piece.item, Entry { size: to, ..entry });
    });
}

pub(crate) fn top_size_of(piece: &WornPiece) -> f32 {
    with_rt(|rt| entry_in(&rt.items, piece)?.size).unwrap_or(1.0)
}

/// Of the piece's tune, by the names in the file, in the order of [`Tune`]'s parts.
pub(crate) const TUNES: [&str; 8] = ["neckline", "hem", "cups", "closeness", "front_hem", "loose", "longer", "bulge"];

/// One part of the piece's tune (`k` of [`TUNES`]), `None` for the usual.
pub(crate) fn set_tune(piece: &WornPiece, k: usize, to: Option<f32>) {
    with_rt(|rt| {
        let mut entry = entry_in(&rt.items, piece).cloned().unwrap_or_default();
        entry.tune[k] = to;
        rt.put(piece.item, entry);
    });
}

pub(crate) fn tune_part_of(piece: &WornPiece, k: usize) -> f32 {
    with_rt(|rt| entry_in(&rt.items, piece)?.tune[k]).unwrap_or(1.0)
}

/// What is set for this item, in whatever style.
pub(crate) fn tune_of(item: u32) -> Tune {
    let of = with_rt(|rt| rt.items.iter().filter(|(k, _)| k.0 == item).map(|(_, e)| e.tune).find(|t| *t != [None; 8]));
    let (of, usual) = (of.unwrap_or_default(), Tune::default().parts());
    Tune::of(std::array::from_fn(|k| of[k].unwrap_or(usual[k])))
}

/// The size set for this item, in whatever style: ogc-cloth shows it in that one.
pub(crate) fn size_of(item: u32) -> f32 {
    with_rt(|rt| rt.items.iter().filter(|(k, _)| k.0 == item).find_map(|(_, e)| e.size)).unwrap_or(1.0)
}

/// Whether the cloth goes straight between the breasts, `None` for as the rule says (`bridge.rs`).
pub(crate) fn set_bridge(piece: &WornPiece, to: Option<bool>) {
    with_rt(|rt| {
        let entry = entry_in(&rt.items, piece).cloned().unwrap_or_default();
        rt.put(piece.item, Entry { bridge: to, ..entry });
    });
}

pub(crate) fn bridge_of(item: u32) -> Option<bool> {
    with_rt(|rt| rt.items.iter().filter(|(k, _)| k.0 == item).find_map(|(_, e)| e.bridge))
}

/// The piece leaves her breasts as they are, but for what its kind holds up. It keeps its size and its bridge.
pub(crate) fn clear(item: u32) {
    with_rt(|rt| {
        rt.items.retain(|k, e| {
            if k.0 == item {
                *e = e.piece();
            }
            !e.is_empty()
        });
        rt.unsaved = true;
    });
}

/// What the piece has now, to be put back with [`put_back`].
pub(crate) fn entry_of(piece: &WornPiece) -> Entry {
    with_rt(|rt| entry_in(&rt.items, piece).cloned().unwrap_or_default())
}

pub(crate) fn put_back(item: u32, entry: Entry) {
    with_rt(|rt| rt.put(item, entry));
}

fn presets_path() -> Option<PathBuf> {
    crate::state::body_root().map(|r| r.join(PRESETS_FILE))
}

/// An unreadable file is put aside, not lost.
fn read_presets(path: &Path) -> BTreeMap<String, Entry> {
    let Ok(text) = std::fs::read_to_string(path) else { return BTreeMap::new() };
    let root: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let Some(list) = root.get("presets").and_then(|v| v.as_object()) else {
        tracing::warn!("vi_body [breast support]: {PRESETS_FILE} does not parse; a copy is kept beside it");
        let _ = std::fs::copy(path, path.with_extension("json.broken"));
        return BTreeMap::new();
    };
    list.iter().filter_map(|(name, v)| Some((name.clone(), Entry::from_json(v)?))).collect()
}

fn with_presets<R>(f: impl FnOnce(&mut Runtime, &mut BTreeMap<String, Entry>) -> R) -> R {
    with_rt(|rt| {
        let mut all = rt.presets.take().unwrap_or_else(|| presets_path().map_or_else(BTreeMap::new, |p| read_presets(&p)));
        let out = f(rt, &mut all);
        rt.presets = Some(all);
        out
    })
}

fn keep_presets(all: &BTreeMap<String, Entry>) {
    let list: serde_json::Map<_, _> = all.iter().map(|(name, e)| (name.clone(), e.to_json())).collect();
    if let Some(Err(e)) = presets_path().map(|p| body_core::write_json_atomic(&p, &serde_json::json!({ "presets": list }))) {
        tracing::warn!("vi_body [breast support]: {PRESETS_FILE} not saved: {e}");
    }
}

/// The names of the presets, as they are listed.
pub(crate) fn presets() -> Vec<String> {
    let mut names: Vec<_> = with_presets(|_, all| all.keys().cloned().collect());
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// The preset that the piece has, and whether it is still as it was saved.
pub(crate) fn preset_of(piece: &WornPiece) -> Option<(String, bool)> {
    with_presets(|rt, all| {
        let entry = entry_in(&rt.items, piece)?;
        let name = entry.preset.clone()?;
        let is_same = all.get(&name)?.is_same(entry);
        Some((name, is_same))
    })
}

/// Saves what the piece has under the name. With `over`, in place of what the name has.
pub(crate) fn save_preset(piece: &WornPiece, name: &str, over: bool) -> Result<(), &'static str> {
    with_presets(|rt, all| {
        let Some(mut entry) = entry_in(&rt.items, piece).filter(|e| !e.has_no_shape()).cloned() else {
            return Err("There is nothing to save yet: move a slider first.");
        };
        if !over && all.keys().any(|n| n.to_lowercase() == name.to_lowercase()) {
            return Err("There is a preset with this name already.");
        }
        entry.preset = None;
        all.insert(name.to_owned(), Entry { set: 0, size: None, bridge: None, ..entry.clone() });
        keep_presets(all);
        entry.preset = Some(name.to_owned());
        rt.put(piece.item, entry);
        Ok(())
    })
}

/// The piece gets everything that the preset has, in place of its own.
pub(crate) fn wear_preset(item: u32, name: &str) {
    with_presets(|rt, all| {
        if let Some(entry) = all.get(name) {
            let own = rt.items.iter().find(|(k, _)| k.0 == item).map(|(_, e)| e.piece()).unwrap_or_default();
            rt.put(item, Entry { preset: Some(name.to_owned()), size: own.size, bridge: own.bridge, ..entry.clone() });
        }
    });
}

/// `None` deletes it. The pieces that have it keep their sliders.
pub(crate) fn rename_preset(name: &str, to: Option<&str>) -> Result<(), &'static str> {
    with_presets(|rt, all| {
        if to.is_some_and(|to| all.keys().any(|n| n != name && n.to_lowercase() == to.to_lowercase())) {
            return Err("There is a preset with this name already.");
        }
        let entry = all.remove(name).ok_or("It is gone already.")?;
        if let Some(to) = to {
            all.insert(to.to_owned(), entry);
        }
        keep_presets(all);
        for e in rt.items.values_mut().filter(|e| e.preset.as_deref() == Some(name)) {
            e.preset = to.map(str::to_owned);
        }
        rt.unsaved = true;
        Ok(())
    })
}

/// A slider of the piece, if it is set.
pub(crate) fn slider_of(piece: &WornPiece, slider: &str) -> Option<f32> {
    with_rt(|rt| entry_in(&rt.items, piece)?.sliders.get(slider).copied())
}

/// How many sliders of the piece are set.
pub(crate) fn set_in(piece: &WornPiece) -> usize {
    with_rt(|rt| entry_in(&rt.items, piece).map_or(0, |e| e.sliders.len()))
}

/// The piece leaves her breasts as her body has them.
pub(crate) fn is_her_body(piece: &WornPiece) -> bool {
    support_of(piece) == Some(0.0) && set_in(piece) == 0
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

#[cfg(test)]
pub(crate) fn fit_of(text: &str, item: u32) -> Fit {
    fit_in(&parse(text).unwrap(), &[WornPiece { item, variant: 0, slot: 0 }])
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

/// For the game's own rebuilds of the body, at every change of pieces: her body with the sliders and the sag of what she
/// wears now, or of what she was shown with last where that can't be read. So she never shows another shape first.
pub(crate) fn shape_as_worn(ped: usize, preset: &mut Option<BodyPreset>) {
    let worn = crate::wardrobe_naked::worn_pieces(ped);
    if worn.is_empty() {
        let fit = with_rt(|rt| rt.shown.iter().find(|(p, _)| *p == ped).map(|(_, fit)| fit.clone()));
        fit.unwrap_or_default().shape(preset);
        return;
    }
    let fit = fit(&worn);
    fit.shape(preset);
    let (sag, support) = fit.motion().sag.map_or_else(|| (crate::jiggle::config().sag, support(&worn)), |own| (own, 0.0));
    crate::sag_shape::set(ped, crate::sag_shape::hold(sag, support));
}

/// Whether one of the shown people changed clothes since the last call. For the menus, where the next scan is too late.
pub(crate) fn changed_clothes() -> bool {
    static LAST: Mutex<Vec<(usize, Vec<(u32, u32)>)>> = Mutex::new(Vec::new());
    let peds: Vec<usize> = with_rt(|rt| rt.shown.iter().map(|(p, _)| *p).collect());
    let now: Vec<_> = peds
        .into_iter()
        .map(|p| (p, crate::wardrobe_naked::worn_pieces(p).iter().map(|w| (w.item, w.variant)).collect::<Vec<_>>()))
        .collect();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let changed = *last != now;
    *last = now;
    changed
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

/// Support of one piece, for the outfit menu: its colour in the file, then the piece in any colour, or none.
/// `None` for what does not hold the chest.
pub(crate) fn support_of(piece: &WornPiece) -> Option<f32> {
    with_rt(|rt| {
        let named = rt.items.keys().any(|k| k.0 == piece.item);
        (named || is_over_chest(piece.slot, piece.item)).then(|| support_in(&rt.items, piece))
    })
}

fn entry_in<'a>(items: &'a Items, p: &WornPiece) -> Option<&'a Entry> {
    items.get(&(p.item, Some(p.variant))).or_else(|| items.get(&(p.item, None)))
}

fn support_in(items: &Items, p: &WornPiece) -> f32 {
    entry_in(items, p).and_then(|e| e.support).unwrap_or(0.0)
}

/// What she wears holds as much as its firmest piece ([`SUPPORT_RANGE`]).
pub(crate) fn support(worn: &[WornPiece]) -> f32 {
    with_rt(|rt| worn.iter().filter(|p| p.item != 0).map(|p| support_in(&rt.items, p)).fold(0.0, f32::max))
}

/// Hoodies, jackets, body warmers, coats and vests over another top or a bra: that shapes her, whatever size they have.
pub(crate) fn outer(worn: &[WornPiece]) -> Vec<u32> {
    let is_outer = |p: &&WornPiece| crate::skin_room::OPEN_FRONTS.contains(&p.slot);
    let over_chest = || worn.iter().filter(|p| p.item != 0 && p.item != GAME_BRA && is_over_chest(p.slot, p.item));
    if over_chest().all(|p| is_outer(&p)) { return Vec::new() }
    over_chest().filter(is_outer).map(|p| p.item).collect()
}

/// The tightest of what she wears.
pub(crate) fn tightness(worn: &[WornPiece]) -> f32 {
    with_rt(|rt| tightness_in(&rt.items, worn))
}

fn tightness_in(items: &Items, worn: &[WornPiece]) -> f32 {
    let of = |p: &WornPiece| {
        let by_kind = default_tightness(p.slot, p.item);
        entry_in(items, p).map_or(by_kind, |e| e.tightness(by_kind))
    };
    // The game puts its own bra under many tops and hides it: it only counts when nothing else is worn over the breasts.
    let outer = outer(worn);
    let most = |bra: bool| worn.iter().filter(|p| p.item != 0 && !outer.contains(&p.item) && (p.item == GAME_BRA) == bra).map(of).fold(0.0, f32::max);
    let tops = most(false);
    if tops > 0.0 { tops } else { most(true) }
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
    fn a_jacket_over_a_top_does_not_shape_her() {
        let (jacket, tee, bra) = (w(0x7001, 0, 0xB82D_0DBA), w(0x7002, 0, 0xB717_4333), w(0x7003, 0, 0xA997_270C));
        let shorts = w(0x7004, 0, 0x9173_11A8);
        for top in [tee, bra] {
            assert_eq!(outer(&[jacket, top, shorts]), [0x7001]);
        }
        assert!(outer(&[jacket, shorts]).is_empty() && outer(&[tee, shorts]).is_empty(), "alone it does");
        assert!(outer(&[jacket, w(GAME_BRA, 0, 0xA997_270C)]).is_empty(), "nobody sees the game's own bra");
        let items = parse(r#"{"items": {"0x7001": {"tightness": 2.0}, "0x7002": {"tightness": 0.5}}}"#).unwrap();
        assert_eq!((tightness_in(&items, &[jacket, tee]), tightness_in(&items, &[jacket])), (0.5, 2.0));
    }

    #[test]
    fn only_the_file_holds_the_breasts_up() {
        let items = parse(r#"{"items": {"0x10": 0.1, "0x10:0x2": 0.9, "0x20": 7, "nonsense": 1, "0x30": "x"}}"#).unwrap();
        assert_eq!(items.len(), 2 + 1, "two good keys and 0x20 clamped");
        let tee = 0xB717_4333;
        assert_eq!(support_in(&items, &w(0x10, 1, tee)), 0.1);
        assert_eq!(support_in(&items, &w(0x10, 2, tee)), 0.9);
        assert_eq!(support_in(&items, &w(0x20, 0, tee)), 2.0);
        for (item, slot) in [(0x40, tee), (0x40, 0xA997_270C), (GAME_BRA, 0), (0x40, 0x70D4_BE6A), (0x40, 0xD7C6_BADD)] {
            assert_eq!(support_in(&items, &w(item, 0, slot)), 0.0, "{item:x} {slot:x} is as her body is");
        }
        assert!(parse("{\"items\": ").is_none());
        assert_eq!(parse(&write(&items)).unwrap(), items);
    }

    #[test]
    fn the_menus_changes_go_to_the_file_and_come_back() {
        // Others change the list too.
        let _g = crate::bridge::tests::only_one();
        let root = std::env::temp_dir().join(format!("vi_breast_support_{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join(FILE);
        std::fs::write(&file, r#"{"items": {"0xF001": 0.25, "0xF002:0x5": 0.9}}"#).unwrap();
        poll(10_000, &root);
        let tee = |item, variant| w(item, variant, 0xB717_4333);
        assert_eq!((support_of(&tee(0xF001, 1)), support_of(&tee(0xF002, 5)), support_of(&tee(0xF003, 1))), (Some(0.25), Some(0.9), Some(0.0)));
        assert_eq!(support_of(&w(0xF004, 1, 0xD7C6_BADD)), None, "shoes");
        set(&tee(0xF002, 5), SAG, Some(0.7));
        set(&tee(0xF002, 5), "gcbreasts", Some(1.5));
        clear(0xF001);
        poll(10_100, &root);
        assert!(std::fs::read_to_string(&file).unwrap().contains("F001"), "not at every step of the slider");
        poll(10_600, &root);
        let text = std::fs::read_to_string(&file).unwrap();
        let entry = Entry { support: Some(0.9), sliders: Sliders::from([("gcbreasts", 1.5), (SAG, 0.7)]), set: 2, ..Default::default() };
        assert_eq!(parse(&text).unwrap(), BTreeMap::from([((0xF002, None), entry)]), "{text}");
        poll(11_200, &root);
        assert_eq!((support_of(&tee(0xF001, 1)), support_of(&tee(0xF002, 5))), (Some(0.0), Some(0.9)));
        assert_eq!((slider_of(&tee(0xF002, 8), SAG), set_in(&tee(0xF002, 8))), (Some(0.7), 2), "in every colour");
        set(&tee(0xF002, 5), SAG, None);
        assert_eq!((support_of(&tee(0xF002, 5)), set_in(&tee(0xF002, 5))), (Some(0.0), 1), "as her body");
        clear(0xF002);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_top_is_as_tight_as_the_file_or_its_kind_says() {
        let items = parse(r#"{"items": {"0xE010": {"tightness": 1.4}, "0xE011": {"tightness": 9, "sag": 0.2}}}"#).unwrap();
        assert_eq!(parse(&write(&items)).unwrap(), items);
        let tightness = |worn: &[WornPiece]| tightness_in(&items, worn);
        assert_eq!(tightness(&[w(GAME_BRA, 0, 0xDC6B_933B), w(1, 0, CLOSED[0])]), 0.7, "the game's hidden bra does not make a loose top tight");
        assert_eq!(tightness(&[w(GAME_BRA, 0, 0xDC6B_933B)]), 1.0);
        let (tee, jacket, bra, shoes) = (0xB717_4333, 0x70D4_BE6A, 0xA997_270C, 0xD7C6_BADD);
        assert_eq!(tightness(&[w(0xE010, 1, tee)]), 1.4);
        assert_eq!(tightness(&[w(0xE011, 1, tee)]), 2.0);
        assert_eq!(tightness(&[w(0xE012, 1, jacket), w(0xE013, 1, tee), w(0xE014, 1, shoes)]), 0.7, "the tightest counts");
        assert_eq!((tightness(&[w(0xE012, 1, bra)]), tightness(&[w(0xE014, 1, shoes)]), tightness(&[])), (1.0, 0.0, 0.0));
        let sized = |size: f32, slot| tightness_in(&BTreeMap::from([((7, None), Entry { size: Some(size), ..Default::default() })]), &[w(7, 1, slot)]);
        assert_eq!([0.5, 1.0].map(|s| (sized(s, bra), sized(s, tee))), [(2.5, 1.75), (1.0, 0.7)], "smaller is tighter");
        assert!(sized(1.3, bra) < 0.11 && sized(0.5, shoes) == 0.0);
        let mut big = BodyPreset::stock("Big", BodyGender::Female);
        assert_eq!((size(None), size(Some(&big))), (1.0, 1.0));
        big.set_morph("gcbreasts", 2.188);
        assert!((size(Some(&big)) - 1.81).abs() < 0.01);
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
        let swings = parse(r#"{"items": {"0x10": {"swing_up_down": 2, "swing_back_forth": 0, "set": 1}}}"#).unwrap();
        assert_eq!(parse(&write(&swings)).unwrap(), swings);
        let own = Motion { up: Some(2.0), down: Some(2.0), forward: Some(0.0), back: Some(0.0), ..Default::default() };
        assert_eq!(fit_in(&swings, &[tee]).motion(), own, "left/right follows her body");
        let sides = parse(r#"{"items": {"0x10": {"swing_up_down": 2, "swing_down": 0.5, "swing_back": 3, "set": 1}}}"#).unwrap();
        let own = Motion { up: Some(2.0), down: Some(0.5), back: Some(3.0), ..Default::default() };
        assert_eq!(fit_in(&sides, &[tee]).motion(), own, "a side of its own wins over the old one for both");
        assert!(!write(&sides).contains("swing_up_down"), "the old key is not written back");
        assert_eq!(parse(&write(&sides)).unwrap(), sides);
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

    /// Without presets, and nothing set for these pieces.
    pub(crate) fn forget(items: &[u32]) {
        with_rt(|rt| {
            rt.presets = Some(BTreeMap::new());
            rt.items.retain(|k, _| !items.contains(&k.0));
        });
    }

    #[test]
    fn presets_keep_what_is_not_known_and_read_back() {
        let e = Entry::from_json(&serde_json::json!({"support": 0.4, "sag": 0.5, "tightness": 1.25, "deep": {"a": [1]}, "set": 3, "preset": "Tight"})).unwrap();
        assert_eq!((e.more.len(), e.preset.as_deref(), e.sliders.len()), (2, Some("Tight"), 1));
        assert_eq!(Entry::from_json(&e.to_json()).unwrap(), e);
        let alone = Entry::from_json(&serde_json::json!({"tightness": 2})).unwrap();
        assert!(!alone.is_empty() && !alone.is_same(&e), "a value of a later version is worth keeping alone");
        assert!(e.is_same(&Entry { set: 9, preset: None, size: Some(0.8), ..e.clone() }));
        let small = Entry::from_json(&serde_json::json!({"size": 0.1})).unwrap();
        assert_eq!((small.size, small.is_empty(), small.has_no_shape()), (Some(0.5), false, true));
        let along = Entry::from_json(&serde_json::json!({"bridge": false})).unwrap();
        assert_eq!((along.bridge, along.is_empty(), along.has_no_shape()), (Some(false), false, true));
        assert_eq!(Entry::from_json(&along.to_json()), Some(along));
        assert_eq!(Entry::from_json(&small.to_json()).unwrap(), small);

        let root = std::env::temp_dir().join(format!("vi_breast_presets_{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join(PRESETS_FILE);
        assert!(read_presets(&file).is_empty());
        std::fs::write(&file, r#"{"presets": {"Tight": {"sag": -0.5, "tightness": 1}, "Old": 0.8}}"#).unwrap();
        let all = read_presets(&file);
        assert_eq!((all.len(), all["Tight"].sliders[SAG], all["Old"].support), (2, -0.5, Some(0.8)));
        std::fs::write(&file, "{").unwrap();
        assert!(read_presets(&file).is_empty() && root.join("breast_presets.json.broken").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_new_fit_is_told_once() {
        let fit = |x| Fit(Sliders::from([("gcbreasts", x)]));
        assert!(!is_new_for(0xD1, &Fit::default()));
        assert!(is_new_for(0xD1, &fit(1.0)));
        assert!(!is_new_for(0xD1, &fit(1.0)));
        // The game builds the body again: it gets the sliders she is shown with, not only her body's.
        let mut body = Some(BodyPreset::stock("Body", BodyGender::Female));
        shape_as_worn(0xD1, &mut body);
        assert_eq!(body.as_ref().unwrap().get_morph("gcbreasts"), 1.0);
        assert!(is_new_for(0xD1, &Fit::default()));
        let mut body = None;
        shape_as_worn(0xD1, &mut body);
        assert!(body.is_none());
    }
}
