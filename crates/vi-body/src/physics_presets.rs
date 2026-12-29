//! Presets of how the breasts and the butt move, for the race menu and the outfit menu: one list for each of the two.
//!
//! `mods/body_studio/physics_presets.json` `{"breasts": {"Soft": {"bounce": 1.2, ...}}, "butt": {...}}`. A preset has only
//! what the "Motion" sliders set, no shape of the body. The names of the breasts' values are those of
//! `breast_support.json`, so that a preset fits her body (`physics.json`) and a single top alike. A value that a preset
//! does not have is the game's usual one; what is not known here is kept.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use body_core::BodyPhysicsConfig;
use serde_json::{Map, Value};

use crate::breast_support::{BACK, BOUNCE, DOWN, FORWARD, LEFT_RIGHT, SAG, SETTLING, SOFTNESS, UP, WEIGHT, CLEAVAGE, IN_TOP};

const FILE: &str = "physics_presets.json";
const HEIGHT: &str = "height_mm";
/// Values this close are the same: a slider moves in wider steps.
const SAME: f32 = 0.002;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Part {
    Breasts,
    Butt,
}

pub(crate) type Values = BTreeMap<&'static str, f32>;

/// A setting of physics.json by its name in a preset.
type Field = (&'static str, fn(&mut BodyPhysicsConfig) -> &mut f32);

const BREASTS: [Field; 12] = [
    (BOUNCE, |c| &mut c.breast),
    (SOFTNESS, |c| &mut c.softness),
    (SETTLING, |c| &mut c.settling),
    (WEIGHT, |c| &mut c.breast_weight),
    (CLEAVAGE, |c| &mut c.cleavage_bounce),
    (IN_TOP, |c| &mut c.top_bounce),
    (SAG, |c| &mut c.sag),
    (UP, |c| &mut c.swing_up),
    (DOWN, |c| &mut c.swing_down),
    (FORWARD, |c| &mut c.swing_forward),
    (BACK, |c| &mut c.swing_back),
    (LEFT_RIGHT, |c| &mut c.swing_left_right),
];
const BUTT: [Field; 4] = [
    (BOUNCE, |c| &mut c.butt),
    (SOFTNESS, |c| &mut c.butt_softness),
    (SETTLING, |c| &mut c.butt_settling),
    (HEIGHT, |c| &mut c.butt_height_mm),
];

impl Part {
    pub(crate) const ALL: [Self; 2] = [Self::Breasts, Self::Butt];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Breasts => "Breast",
            Self::Butt => "Butt",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Breasts => "breasts",
            Self::Butt => "butt",
        }
    }

    fn fields(self) -> &'static [Field] {
        match self {
            Self::Breasts => &BREASTS,
            Self::Butt => &BUTT,
        }
    }

    /// The names of the values.
    pub(crate) fn keys(self) -> impl Iterator<Item = &'static str> {
        self.fields().iter().map(|f| f.0)
    }

    /// What her body has.
    pub(crate) fn of(self, mut c: BodyPhysicsConfig) -> Values {
        self.fields().iter().map(|(k, at)| (*k, *at(&mut c))).collect()
    }

    /// Her body with these values. The other part stays as it is.
    pub(crate) fn put(self, values: &Values, mut c: BodyPhysicsConfig) -> BodyPhysicsConfig {
        for (k, at) in self.fields() {
            if let Some(v) = values.get(k) {
                *at(&mut c) = *v;
            }
        }
        c.sanitized()
    }
}

/// What a value was set for: her body or one top.
pub(crate) const BODY: u32 = 0;

#[derive(Default)]
struct Store {
    /// The file as it was read, with what is not known here.
    all: Map<String, Value>,
    /// The preset that the body or a top had last, to save changes over it.
    last: BTreeMap<(Part, u32), String>,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn path() -> Option<PathBuf> {
    crate::state::body_root().map(|r| r.join(FILE))
}

/// An unreadable file is put aside, not lost.
fn read(path: &Path) -> Map<String, Value> {
    let Ok(text) = std::fs::read_to_string(path) else { return Map::new() };
    match serde_json::from_str(&text) {
        Ok(Value::Object(all)) => all,
        _ => {
            tracing::warn!("vi_body [physics]: {FILE} does not parse; a copy is kept beside it");
            let _ = std::fs::copy(path, path.with_extension("json.broken"));
            Map::new()
        }
    }
}

fn with_store<R>(f: impl FnOnce(&mut Store) -> R) -> R {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(|| Store { all: path().map_or_else(Map::new, |p| read(&p)), last: BTreeMap::new() }))
}

impl Store {
    fn list(&self, part: Part) -> impl Iterator<Item = (&String, &Value)> {
        self.all.get(part.key()).and_then(Value::as_object).into_iter().flatten()
    }

    fn values(&self, part: Part, name: &str) -> Option<Values> {
        let (_, preset) = self.list(part).find(|(n, _)| *n == name)?;
        let mut values = part.of(BodyPhysicsConfig::default());
        for (k, v) in &mut values {
            // A preset from before up and down (forward and back) were apart has one value for both.
            let both = match *k {
                UP | DOWN => Some("swing_up_down"),
                FORWARD | BACK => Some("swing_back_forth"),
                _ => None,
            };
            let number = |key: &str| preset.get(key).and_then(Value::as_f64).filter(|x| x.is_finite());
            if let Some(x) = number(k).or_else(|| both.and_then(number)) {
                *v = x as f32;
            }
        }
        // Edited by hand it may be out of range.
        Some(part.of(part.put(&values, BodyPhysicsConfig::default())))
    }

    fn has_name(&self, part: Part, name: &str) -> bool {
        self.list(part).any(|(n, _)| n.to_lowercase() == name.to_lowercase())
    }

    fn change(&mut self, part: Part, f: impl FnOnce(&mut Map<String, Value>)) {
        let list = self.all.entry(part.key()).or_insert_with(|| Map::new().into());
        if !list.is_object() {
            *list = Map::new().into();
        }
        if let Some(list) = list.as_object_mut() {
            f(list);
        }
        if let Some(Err(e)) = path().map(|p| body_core::write_json_atomic(&p, &self.all)) {
            tracing::warn!("vi_body [physics]: {FILE} not saved: {e}");
        }
    }
}

fn is_same(a: &Values, b: &Values) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|((k, x), (l, y))| k == l && (x - y).abs() < SAME)
}

/// The names, as they are listed.
pub(crate) fn names(part: Part) -> Vec<String> {
    let mut names: Vec<_> = with_store(|s| s.list(part).map(|(n, _)| n.clone()).collect());
    names.sort_by_key(|n: &String| n.to_lowercase());
    names
}

pub(crate) fn values(part: Part, name: &str) -> Option<Values> {
    with_store(|s| s.values(part, name))
}

/// The preset that has these values, else the one that they were changed from, and whether they are still the same.
/// `of`: [`BODY`] or a top.
pub(crate) fn preset_of(part: Part, of: u32, now: &Values) -> Option<(String, bool)> {
    with_store(|s| {
        let is = |name: &String| s.values(part, name).is_some_and(|v| is_same(&v, now));
        let last = s.last.get(&(part, of)).cloned();
        let same = last.clone().filter(is).or_else(|| s.list(part).map(|(n, _)| n).find(|n| is(n)).cloned());
        match same {
            Some(name) => {
                s.last.insert((part, of), name.clone());
                Some((name, true))
            }
            None => last.map(|n| (n, false)),
        }
    })
}

/// It has this preset now, also when another one has the same values.
pub(crate) fn chosen(part: Part, of: u32, name: &str) {
    with_store(|s| _ = s.last.insert((part, of), name.to_owned()));
}

/// How a row says it.
pub(crate) fn shown(preset: &Option<(String, bool)>) -> String {
    match preset {
        Some((name, true)) => name.clone(),
        Some((name, false)) => format!("{name}, changed"),
        None => "Not saved".to_owned(),
    }
}

/// With `over`, in place of what the name has.
pub(crate) fn save(part: Part, of: u32, name: &str, now: &Values, over: bool) -> Result<(), &'static str> {
    if name.is_empty() {
        return Err("Nothing saved: it needs a name.");
    }
    with_store(|s| {
        if !over && s.has_name(part, name) {
            return Err("There is a preset with this name already.");
        }
        s.change(part, |list| {
            let mut preset = list.get(name).and_then(Value::as_object).cloned().unwrap_or_default();
            preset.extend(now.iter().map(|(k, v)| ((*k).to_owned(), ((f64::from(*v) * 1000.0).round() / 1000.0).into())));
            list.insert(name.to_owned(), preset.into());
        });
        s.last.insert((part, of), name.to_owned());
        Ok(())
    })
}

/// `None` deletes it. What moves by it stays as it is.
pub(crate) fn rename(part: Part, name: &str, to: Option<&str>) -> Result<(), &'static str> {
    with_store(|s| {
        if to.is_some_and(|to| to.to_lowercase() != name.to_lowercase() && s.has_name(part, to)) {
            return Err("There is a preset with this name already.");
        }
        if !s.list(part).any(|(n, _)| n == name) {
            return Err("It is gone already.");
        }
        s.change(part, |list| {
            if let (Some(preset), Some(to)) = (list.remove(name), to) {
                list.insert(to.to_owned(), preset);
            }
        });
        s.last.retain(|(p, _), n| *p != part || n != name || to.is_some());
        for (_, n) in s.last.iter_mut().filter(|((p, _), n)| *p == part && *n == name) {
            *n = to.unwrap_or_default().to_owned();
        }
        Ok(())
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    static ALONE: Mutex<()> = Mutex::new(());

    /// Starts without presets; the lists are one for all tests.
    pub(crate) fn alone() -> std::sync::MutexGuard<'static, ()> {
        let g = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        *STORE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Store::default());
        g
    }

    #[test]
    fn a_preset_has_its_part_alone() {
        let _g = alone();
        let mut c = BodyPhysicsConfig { breast: 1.5, softness: 0.8, butt: 0.3, butt_height_mm: -4.0, hand_grip: 0.9, ..Default::default() };
        let (breasts, butt) = (Part::Breasts.of(c), Part::Butt.of(c));
        save(Part::Breasts, BODY, "Soft", &breasts, false).unwrap();
        save(Part::Butt, BODY, "Soft", &butt, false).unwrap();
        c = BodyPhysicsConfig::default();
        let c = Part::Breasts.put(&values(Part::Breasts, "Soft").unwrap(), c);
        assert_eq!((c.breast, c.softness, c.butt, c.hand_grip), (1.5, 0.8, 1.0, 0.35));
        let c = Part::Butt.put(&values(Part::Butt, "Soft").unwrap(), c);
        assert_eq!((c.breast, c.butt, c.butt_height_mm), (1.5, 0.3, -4.0));
        // Every slider of the two parts, each once.
        let all: Vec<_> = Part::ALL.iter().flat_map(|p| p.of(BodyPhysicsConfig::default())).collect();
        assert_eq!(all.len(), BREASTS.len() + BUTT.len());
    }

    #[test]
    fn a_changed_preset_is_still_known_by_name() {
        let _g = alone();
        let mut now = Part::Breasts.of(BodyPhysicsConfig::default());
        assert_eq!(preset_of(Part::Breasts, BODY, &now), None);
        save(Part::Breasts, BODY, "Usual", &now, false).unwrap();
        assert_eq!(save(Part::Breasts, BODY, "usual", &now, false), Err("There is a preset with this name already."));
        assert!(save(Part::Breasts, BODY, "", &now, false).is_err());
        now.insert(BOUNCE, 1.7);
        assert_eq!(preset_of(Part::Breasts, BODY, &now), Some(("Usual".to_owned(), false)));
        assert_eq!(preset_of(Part::Breasts, 7, &now), None, "of another top");
        save(Part::Breasts, BODY, "Usual", &now, true).unwrap();
        assert_eq!(preset_of(Part::Breasts, 7, &now), Some(("Usual".to_owned(), true)));
        rename(Part::Breasts, "Usual", Some("Quick")).unwrap();
        assert_eq!((names(Part::Breasts), preset_of(Part::Breasts, 7, &now)), (vec!["Quick".to_owned()], Some(("Quick".to_owned(), true))));
        rename(Part::Breasts, "Quick", None).unwrap();
        assert_eq!((names(Part::Breasts), preset_of(Part::Breasts, BODY, &now)), (Vec::new(), None));
        assert!(rename(Part::Breasts, "Quick", None).is_err());
    }

    #[test]
    fn a_file_from_hand_or_from_later_is_read_and_kept() {
        let _g = alone();
        let text = r#"{"breasts": {"Odd": {"bounce": 9, "what": 1}, "Bad": 3}, "thighs": {}}"#;
        let all_again = || {
            let Value::Object(all) = serde_json::from_str(text).unwrap() else { panic!() };
            all
        };
        with_store(|s| s.all = all_again());
        assert_eq!(values(Part::Breasts, "Odd").unwrap()[BOUNCE], 2.0);
        assert_eq!(values(Part::Breasts, "Odd").unwrap()[SOFTNESS], 0.5);
        assert!(values(Part::Breasts, "Bad").is_some() && names(Part::Butt).is_empty());
        // Saved before up and down (forward and back) were apart: each side starts at the one value.
        let text = r#"{"breasts": {"Old": {"swing_up_down": 2, "swing_back_forth": 0.5}, "Both": {"swing_up_down": 2, "swing_up": 0.5}}}"#;
        let Value::Object(old) = serde_json::from_str(text).unwrap() else { panic!() };
        with_store(|s| s.all = old);
        let o = values(Part::Breasts, "Old").unwrap();
        assert_eq!([o[UP], o[DOWN], o[FORWARD], o[BACK]], [2.0, 2.0, 0.5, 0.5]);
        let b = values(Part::Breasts, "Both").unwrap();
        assert_eq!([b[UP], b[DOWN], b[FORWARD], b[BACK]], [0.5, 2.0, 1.0, 1.0]);
        with_store(|s| s.all = all_again());
        save(Part::Breasts, BODY, "Odd", &Part::Breasts.of(BodyPhysicsConfig::default()), true).unwrap();
        with_store(|s| assert!(s.all["breasts"]["Odd"]["what"] == 1 && s.all["breasts"]["Odd"]["bounce"] == 1.0 && s.all.contains_key("thighs")));

        let file = std::env::temp_dir().join(format!("vi_physics_presets_{}.json", std::process::id()));
        std::fs::write(&file, "[").unwrap();
        assert!(read(&file).is_empty() && file.with_extension("json.broken").exists());
        std::fs::remove_file(file.with_extension("json.broken")).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert!(read(&file).is_empty());
    }
}
