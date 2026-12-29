//! Gym training: each exercise trains its own muscle groups.
//!
//! `scripts\gym_training.luau` hears of the exercises and adds up what each group got. VISE keeps those running totals in
//! `scripts\.data\gym_training.json`, which is read here once a second. What the groups are worth, how they grow and how
//! they fade is kept with the rest of the workout body (`WorkoutSave`), so an older save game brings all of it back.
//! `vi_body_gym` tells the menu page where each group is.

use body_core::{GymSeen, MuscleGroups, WorkoutProgress, WorkoutSave};
use serde_json::Value;

/// In the order of `WORKOUT_LEADS` and `MuscleGroup::ALL`, as the script spells them.
const LEADS: [&str; 2] = ["lucia", "jason"];
const GROUPS: [&str; 5] = ["legs", "chest", "arms", "back", "waist"];
/// A group keeps everything for this many days after it was trained.
const REST_DAYS: f32 = 3.0;
const DEFAULT_FADE_DAYS: f32 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Feed {
    pub on: bool,
    /// Days from full to nothing. 0: nothing fades.
    pub fade_days: f32,
    pub totals: [[f32; 5]; 2],
}

/// `None` for a file that is not there yet or not whole.
pub(crate) fn parse(text: &str) -> Option<Feed> {
    let v: Value = serde_json::from_str(text).ok()?;
    let v = v.as_object()?;
    let number = |key: &str| v.get(key).and_then(Value::as_f64).map(|n| n as f32).filter(|n| n.is_finite() && *n >= 0.0);
    Some(Feed {
        on: v.get("on").and_then(Value::as_bool).unwrap_or(true),
        fade_days: number("fade_days").unwrap_or(DEFAULT_FADE_DAYS),
        totals: LEADS.map(|lead| GROUPS.map(|group| number(&format!("{lead}_{group}")).unwrap_or(0.0))),
    })
}

/// Takes over what was trained since the last look. `level` is how far the game's own strength is (`0.0..=1.0`).
/// Returns whether something changed that is worth a line in the log.
pub(crate) fn take(save: &mut WorkoutSave, on: bool, totals: [f32; 5], level: f32) -> bool {
    if !on {
        return save.now.groups.as_mut().is_some_and(|g| std::mem::take(&mut g.on));
    }
    let began = !save.now.groups.is_some_and(|g| g.on);
    // The muscle that is there already belongs to every group.
    let muscle = save.now.muscle;
    let groups = save.now.groups.get_or_insert(MuscleGroups { on: true, shown: [muscle; 5], trained: [level; 5], idle: [0.0; 5] });
    groups.on = true;
    let seen = save.gym.get_or_insert(GymSeen { totals, level, reported: false });
    if began {
        seen.level = level;
    }
    let mut changed = began;
    for i in 0..5 {
        // Smaller than before: the script's own file was deleted.
        let gain = totals[i] - seen.totals[i];
        if gain > 0.0 {
            groups.trained[i] = (groups.trained[i] + gain).min(1.0);
            groups.idle[i] = 0.0;
            seen.reported = true;
            changed = true;
        }
    }
    seen.totals = totals;
    // The game counted a workout nobody told us about: there is no telling what was trained, so everything gets it.
    let rise = level - seen.level;
    if rise > 1e-4 {
        if !seen.reported {
            for i in 0..5 {
                groups.trained[i] = (groups.trained[i] + rise).min(1.0);
                groups.idle[i] = 0.0;
            }
        }
        seen.reported = false;
        changed = true;
    }
    seen.level = level;
    changed
}

/// `days` went by.
pub(crate) fn fade(now: &mut WorkoutProgress, fade_days: f32, days: f32) {
    let Some(g) = now.groups.as_mut().filter(|g| g.on) else { return };
    for (trained, idle) in g.trained.iter_mut().zip(&mut g.idle) {
        let before = *idle;
        *idle = (before + days).min(1_000.0);
        if fade_days > 0.0 {
            let over = (*idle - before.max(REST_DAYS)).max(0.0);
            *trained = (*trained - over / fade_days).max(0.0);
        }
    }
}

/// Where the groups of a lead (0 Lucia, 1 Jason) are: first the five the body shows, then the five that are trained.
/// Returns 1, or 0 while there is nothing to tell. For `gym_training.asi`.
///
/// # Safety
/// `out` points to ten numbers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vi_body_gym(lead: u32, out: *mut f32) -> u32 {
    let Some(&slot) = crate::state::WORKOUT_LEADS.get(lead as usize).filter(|_| !out.is_null()) else { return 0 };
    if !crate::state::workout(slot).enabled {
        return 0;
    }
    let Some(g) = crate::state::workout_progress(slot).groups.filter(|g| g.on) else { return 0 };
    unsafe {
        out.cast::<[f32; 5]>().write_unaligned(g.shown);
        out.cast::<[f32; 5]>().add(1).write_unaligned(g.trained);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f32; 5], b: [f32; 5]) {
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5), "{a:?} {b:?}");
    }

    #[test]
    fn the_scripts_file_is_read_and_a_broken_one_is_not() {
        let f = parse(r#"{"lucia_legs":0.15,"jason_waist":2.5,"fade_days":0,"lucia_arms":-1,"lucia_back":"x"}"#).unwrap();
        assert_eq!(f, Feed { on: true, fade_days: 0.0, totals: [[0.15, 0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0, 2.5]] });
        assert!(!parse(r#"{"on":false}"#).unwrap().on);
        assert_eq!(parse("{}").unwrap().fade_days, DEFAULT_FADE_DAYS);
        for text in ["", "{\"on\":tr", "[]", "3"] {
            assert_eq!(parse(text), None);
        }
    }

    #[test]
    fn an_exercise_only_trains_its_own_groups() {
        let mut s = WorkoutSave { now: WorkoutProgress { muscle: 0.2, ..Default::default() }, ..Default::default() };
        let mut totals = [5.0, 0.0, 0.0, 0.0, 0.0];
        assert!(take(&mut s, true, totals, 0.3));
        let g = s.now.groups.unwrap();
        near(g.shown, [0.2; 5]);
        near(g.trained, [0.3; 5]);
        assert!(!take(&mut s, true, totals, 0.3), "nothing new");

        totals[0] += 0.05;
        totals[4] += 0.025;
        assert!(take(&mut s, true, totals, 0.3));
        near(s.now.groups.unwrap().trained, [0.35, 0.3, 0.3, 0.3, 0.325]);
        // The game counts the same exercise: it is not given twice.
        assert!(take(&mut s, true, totals, 0.34));
        near(s.now.groups.unwrap().trained, [0.35, 0.3, 0.3, 0.3, 0.325]);
        // A workout nobody reported goes to everything.
        assert!(take(&mut s, true, totals, 0.38));
        near(s.now.groups.unwrap().trained, [0.39, 0.34, 0.34, 0.34, 0.365]);
        // The game's level going down takes nothing by itself, and a deleted file neither gives nor takes.
        take(&mut s, true, [0.0; 5], 0.1);
        near(s.now.groups.unwrap().trained, [0.39, 0.34, 0.34, 0.34, 0.365]);
        totals = [0.0, 9.0, 0.0, 0.0, 0.0];
        take(&mut s, true, totals, 0.1);
        assert_eq!(s.now.groups.unwrap().trained[1], 1.0, "never more than full");
    }

    #[test]
    fn switched_off_it_keeps_what_was_trained() {
        let mut s = WorkoutSave::default();
        assert!(!take(&mut s, false, [1.0; 5], 0.5));
        assert_eq!(s, WorkoutSave::default(), "nothing is written before it was ever used");
        take(&mut s, true, [0.0; 5], 0.5);
        take(&mut s, true, [0.1, 0.0, 0.0, 0.0, 0.0], 0.5);
        assert!(take(&mut s, false, [0.1, 0.0, 0.0, 0.0, 0.0], 0.5));
        assert!(!s.now.groups.unwrap().on);
        // What the level gained meanwhile is not given to the groups.
        take(&mut s, true, [0.1, 0.0, 0.0, 0.0, 0.0], 0.8);
        near(s.now.groups.unwrap().trained, [0.6, 0.5, 0.5, 0.5, 0.5]);
    }

    #[test]
    fn a_group_fades_after_its_rest() {
        let mut s = WorkoutSave::default();
        take(&mut s, true, [0.0; 5], 0.5);
        for _ in 0..30 {
            fade(&mut s.now, 60.0, 0.1);
        }
        near(s.now.groups.unwrap().trained, [0.5; 5]);
        fade(&mut s.now, 60.0, 2.0);
        near(s.now.groups.unwrap().trained, [0.5 - 2.0 / 60.0; 5]);
        take(&mut s, true, [0.05, 0.0, 0.0, 0.0, 0.0], 0.5);
        fade(&mut s.now, 60.0, 4.0);
        let g = s.now.groups.unwrap().trained;
        assert!((g[0] - (0.55 - 3.0 / 60.0)).abs() < 1e-5 && (g[1] - (0.5 - 6.0 / 60.0)).abs() < 1e-5, "{g:?}");
        let before = s.now.groups.unwrap().trained;
        fade(&mut s.now, 0.0, 50.0);
        assert_eq!(s.now.groups.unwrap().trained, before, "0 days: nothing fades");
        fade(&mut s.now, 60.0, 500.0);
        near(s.now.groups.unwrap().trained, [0.0; 5]);
    }
}
