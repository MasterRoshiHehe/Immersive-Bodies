//! Gym training: each exercise trains its own muscle groups.
//!
//! `scripts\gym_training.luau` hears of the exercises and adds up what each group got. VISE keeps those running totals in
//! `scripts\.data\gym_training.json`, which is read here once a second. What the groups are worth, how they grow and how
//! they fade is kept with the rest of the workout body (`WorkoutSave`), so an older save game brings all of it back.
//! `vi_body_gym12` tells the menu page where each group is.

use body_core::{GymSeen, MuscleGroup, MuscleGroups, PerMuscle, WorkoutSave};
use serde_json::Value;

use crate::workout::IN_SHAPE;

/// In the order of `WORKOUT_LEADS` and `MuscleGroup::ALL`, as the script spells them.
const LEADS: [&str; 2] = ["lucia", "jason"];
const GROUPS: [&str; MuscleGroup::COUNT] = [
    "thighs", "butt", "calves", "chest", "shoulders", "biceps", "triceps", "forearms", "back", "neck", "abs", "obliques",
];
/// The first version's groups. A muscle the script has not written yet has the total of its old group.
const FIRST: [&str; 5] = ["legs", "chest", "arms", "back", "waist"];
/// A group keeps everything for this many days after it was trained.
const REST_DAYS: f32 = 3.0;
const DEFAULT_FADE_DAYS: f32 = 60.0;
/// Shares of a workout the game counted: for the groups that were trained most, and for those that were not at all.
const MOST: f32 = 1.5;
const LEAST: f32 = 0.5;
/// What one good set of its main exercise adds to a muscle's total. A workout of less, a run, is worth less.
const FULL_SET: f32 = 0.05;
/// Closer than this is the same.
const NEAR: f32 = 1e-4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Feed {
    pub on: bool,
    /// Days from full back to in shape. 0: nothing fades.
    pub fade_days: f32,
    pub totals: [PerMuscle; 2],
    /// Good sets of cardio, 0.05 each: that much comes off the weight past the game's own.
    pub cardio: [f32; 2],
}

/// `None` for a file that is not there yet or not whole.
pub(crate) fn parse(text: &str) -> Option<Feed> {
    let v: Value = serde_json::from_str(text).ok()?;
    let v = v.as_object()?;
    let number = |key: &str| v.get(key).and_then(Value::as_f64).map(|n| n as f32).filter(|n| n.is_finite() && *n >= 0.0);
    Some(Feed {
        on: v.get("on").and_then(Value::as_bool).unwrap_or(true),
        fade_days: number("fade_days").unwrap_or(DEFAULT_FADE_DAYS),
        totals: LEADS.map(|lead| {
            let total = |group: &str| number(&format!("{lead}_{group}"));
            std::array::from_fn(|i| total(GROUPS[i]).or_else(|| total(FIRST[MuscleGroup::WAS[i]])).unwrap_or(0.0))
        }),
        cardio: LEADS.map(|lead| number(&format!("{lead}_cardio")).unwrap_or(0.0)),
    })
}

/// Takes over what was trained since the last look. `level` is how far the game's own strength takes the body
/// (`0.0..=IN_SHAPE`). Returns whether something changed that is worth a line in the log.
///
/// Until the game's strength is full its workouts build the body: the groups that were trained since the last one get the
/// most of it, the others a third of that. From then on each exercise sculpts its own groups, up to the full preset.
pub(crate) fn take(save: &mut WorkoutSave, on: bool, totals: PerMuscle, level: f32) -> bool {
    if !on {
        return save.now.groups.as_mut().is_some_and(|g| std::mem::take(&mut g.on));
    }
    let began = !save.now.groups.is_some_and(|g| g.on);
    // The muscle that is there already belongs to every group.
    let muscle = save.now.muscle;
    let groups = save.now.groups.get_or_insert(MuscleGroups { on: true, shown: [muscle; _], trained: [level; _], idle: [0.0; _] });
    groups.on = true;
    let seen = save.gym.get_or_insert(GymSeen { totals, level, ..Default::default() });
    if began {
        seen.level = level;
        seen.since = [0.0; _];
    }
    let mut changed = began;
    // An exercise that filled the game's strength up still belongs to that workout.
    let sculpts = seen.level >= IN_SHAPE - NEAR;
    for i in 0..MuscleGroup::COUNT {
        // Smaller than before: the script's own file was deleted.
        let gain = totals[i] - seen.totals[i];
        if gain > 0.0 {
            if sculpts {
                groups.trained[i] = (groups.trained[i] + gain * (1.0 - IN_SHAPE)).min(1.0);
            } else {
                seen.since[i] += gain;
            }
            groups.idle[i] = 0.0;
            changed = true;
        }
    }
    seen.totals = totals;
    let change = level - seen.level;
    if change > NEAR {
        let most = seen.since.iter().fold(0.0, |a: f32, &b| a.max(b));
        for (trained, since) in groups.trained.iter_mut().zip(seen.since) {
            // Nobody told us what was trained: everything gets the same.
            let share = if most > 0.0 { LEAST + (MOST - LEAST) * since / most.max(FULL_SET) } else { 1.0 };
            *trained = trained.max((*trained + change * share).min(IN_SHAPE));
        }
    } else if change < -NEAR {
        // The game takes its workouts back. A group below its level keeps its distance, sculpted muscle stays on top.
        for trained in &mut groups.trained {
            *trained = (*trained + change * (*trained / seen.level).min(1.0)).max(0.0);
        }
    }
    if change.abs() > NEAR {
        seen.since = [0.0; _];
        changed = true;
    }
    seen.level = level;
    changed
}

/// Cardio since the last look takes weight off, only from what came on past the game's own levels.
pub(crate) fn burn(save: &mut WorkoutSave, cardio: f32) {
    let Some(seen) = &mut save.gym else { return };
    let burnt = cardio - seen.cardio.replace(cardio).unwrap_or(cardio);
    if burnt > 0.0 {
        save.now.overweight = (save.now.overweight - burnt).max(0.0);
    }
}

/// `days` went by. A group that is as far as the game's strength never falls below it here: the game takes that part back
/// by itself. One that lags behind it can fade all the way, but only once the game's strength is full.
pub(crate) fn fade(save: &mut WorkoutSave, fade_days: f32, days: f32) {
    let Some(level) = save.gym.map(|s| s.level) else { return };
    let Some(g) = save.now.groups.as_mut().filter(|g| g.on) else { return };
    for (trained, idle) in g.trained.iter_mut().zip(&mut g.idle) {
        let before = *idle;
        *idle = (before + days).min(1_000.0);
        let floor = if *trained >= level - NEAR {
            level.min(*trained)
        } else if level >= IN_SHAPE - NEAR {
            0.0
        } else {
            continue;
        };
        if fade_days > 0.0 {
            let over = (*idle - before.max(REST_DAYS)).max(0.0);
            *trained = (*trained - over * (1.0 - IN_SHAPE) / fade_days).max(floor);
        }
    }
}

/// Where the groups of a lead (0 Lucia, 1 Jason) are: first what the body shows, then what is trained,
/// in the order of `MuscleGroup::ALL`.
/// Returns 1, or 0 while there is nothing to tell. For `gym_training.asi`.
///
/// # Safety
/// `out` points to 24 numbers. The name changes with their count: a plugin of another version finds nothing.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vi_body_gym12(lead: u32, out: *mut f32) -> u32 {
    let Some(&slot) = crate::state::WORKOUT_LEADS.get(lead as usize).filter(|_| !out.is_null()) else { return 0 };
    if !crate::state::workout(slot).enabled {
        return 0;
    }
    let Some(g) = crate::state::workout_progress(slot).groups.filter(|g| g.on) else { return 0 };
    unsafe {
        out.cast::<PerMuscle>().write_unaligned(g.shown);
        out.cast::<PerMuscle>().add(1).write_unaligned(g.trained);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use body_core::WorkoutProgress;

    /// The rules of the first version's groups still hold: here every muscle of a group is trained the same.
    fn take(s: &mut WorkoutSave, on: bool, totals: [f32; 5], level: f32) -> bool {
        super::take(s, on, five(totals), level)
    }
    fn five(v: [f32; 5]) -> PerMuscle {
        MuscleGroups::from_five(v)
    }

    fn near(a: PerMuscle, b: [f32; 5]) {
        let b = five(b);
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5), "{a:?} {b:?}");
    }

    #[test]
    fn the_scripts_file_is_read_and_a_broken_one_is_not() {
        let f = parse(r#"{"lucia_legs":0.15,"jason_waist":2.5,"fade_days":0,"lucia_arms":-1,"lucia_back":"x"}"#).unwrap();
        assert_eq!(f, Feed { on: true, fade_days: 0.0, totals: [five([0.15, 0.0, 0.0, 0.0, 0.0]), five([0.0, 0.0, 0.0, 0.0, 2.5])], cardio: [0.0; 2] });
        let f = parse(r#"{"lucia_legs":0.15,"lucia_thighs":0.2,"lucia_neck":0.01,"lucia_back":0.3,"jason_cardio":0.1}"#).unwrap();
        assert_eq!(f.totals[0], [0.2, 0.15, 0.15, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3, 0.01, 0.0, 0.0]);
        assert_eq!(f.cardio, [0.0, 0.1]);
        assert!(!parse(r#"{"on":false}"#).unwrap().on);
        assert_eq!(parse("{}").unwrap().fade_days, DEFAULT_FADE_DAYS);
        for text in ["", "{\"on\":tr", "[]", "3"] {
            assert_eq!(parse(text), None);
        }
    }

    fn trained(s: &WorkoutSave) -> PerMuscle {
        s.now.groups.unwrap().trained
    }

    #[test]
    fn up_to_the_games_best_every_workout_goes_mostly_to_what_was_trained() {
        let mut s = WorkoutSave { now: WorkoutProgress { muscle: 0.1, ..Default::default() }, ..Default::default() };
        let mut totals = [5.0, 0.0, 0.0, 0.0, 0.0];
        assert!(take(&mut s, true, totals, 0.2));
        near(s.now.groups.unwrap().shown, [0.1; 5]);
        near(trained(&s), [0.2; 5]);
        assert!(!take(&mut s, true, totals, 0.2), "nothing new");

        totals[0] += 0.05;
        totals[4] += 0.025;
        assert!(take(&mut s, true, totals, 0.2));
        near(trained(&s), [0.2; 5]);
        assert!(take(&mut s, true, totals, 0.24));
        near(trained(&s), [0.26, 0.22, 0.22, 0.22, 0.24]);
        // The next one has nothing to do with that exercise.
        assert!(take(&mut s, true, totals, 0.28));
        near(trained(&s), [0.30, 0.26, 0.26, 0.26, 0.28]);
        // Never past in shape, however much one group was trained.
        totals[0] += 0.05;
        take(&mut s, true, totals, 0.4);
        near(trained(&s), [0.4, 0.32, 0.32, 0.32, 0.34]);
        // A deleted file neither gives nor takes.
        assert!(!take(&mut s, true, [0.0; 5], 0.4));
    }

    #[test]
    fn past_the_games_best_each_exercise_sculpts_its_own_groups() {
        let mut s = WorkoutSave::default();
        take(&mut s, true, [0.0; 5], 0.4);
        assert!(take(&mut s, true, [0.05, 0.0, 0.0, 0.0, 0.025], 0.4));
        near(trained(&s), [0.43, 0.4, 0.4, 0.4, 0.415]);
        take(&mut s, true, [1.0, 0.0, 0.0, 0.0, 0.025], 0.4);
        near(trained(&s), [1.0, 0.4, 0.4, 0.4, 0.415]);
        take(&mut s, true, [9.0, 0.0, 0.0, 0.0, 0.025], 0.4);
        assert_eq!(trained(&s)[0], 1.0, "never more than full");
    }

    #[test]
    fn what_the_game_takes_back_goes_from_every_group_and_leaves_the_sculpted_part() {
        let mut s = WorkoutSave::default();
        take(&mut s, true, [0.0; 5], 0.4);
        s.now.groups.as_mut().unwrap().trained = five([0.8, 0.4, 0.2, 0.0, 0.5]);
        take(&mut s, true, [0.0; 5], 0.3);
        near(trained(&s), [0.7, 0.3, 0.15, 0.0, 0.4]);
        // No sculpting below the game's best.
        take(&mut s, true, [0.05, 0.0, 0.0, 0.0, 0.0], 0.3);
        near(trained(&s), [0.7, 0.3, 0.15, 0.0, 0.4]);
        take(&mut s, true, [0.05, 0.0, 0.0, 0.0, 0.0], 0.4);
        near(trained(&s), [0.7, 0.35, 0.2, 0.05, 0.4]);
        for level in [0.3, 0.2, 0.1, 0.0] {
            take(&mut s, true, [0.05, 0.0, 0.0, 0.0, 0.0], level);
        }
        near(trained(&s), [0.3, 0.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn switched_off_it_keeps_what_was_trained() {
        let mut s = WorkoutSave::default();
        assert!(!take(&mut s, false, [1.0; 5], 0.4));
        assert_eq!(s, WorkoutSave::default(), "nothing is written before it was ever used");
        take(&mut s, true, [0.0; 5], 0.2);
        take(&mut s, true, [0.1, 0.0, 0.0, 0.0, 0.0], 0.2);
        assert!(take(&mut s, false, [0.1, 0.0, 0.0, 0.0, 0.0], 0.2));
        assert!(!s.now.groups.unwrap().on);
        // What the level gained meanwhile is not given to the groups.
        take(&mut s, true, [0.1, 0.0, 0.0, 0.0, 0.0], 0.4);
        near(trained(&s), [0.2; 5]);
    }

    #[test]
    fn a_group_fades_after_its_rest_but_only_back_to_in_shape() {
        let mut s = WorkoutSave::default();
        take(&mut s, true, [0.0; 5], 0.4);
        s.now.groups.as_mut().unwrap().trained = five([1.0, 0.7, 0.4, 0.2, 0.7]);
        for _ in 0..30 {
            fade(&mut s, 60.0, 0.1);
        }
        near(trained(&s), [1.0, 0.7, 0.4, 0.2, 0.7]);
        fade(&mut s, 60.0, 10.0);
        near(trained(&s), [0.9, 0.6, 0.4, 0.1, 0.6]);
        take(&mut s, true, [0.0, 0.0, 0.0, 0.0, 0.05], 0.4);
        fade(&mut s, 60.0, 5.0);
        near(trained(&s), [0.85, 0.55, 0.4, 0.05, 0.61]);
        let before = trained(&s);
        fade(&mut s, 0.0, 50.0);
        assert_eq!(trained(&s), before, "0 days: nothing fades");
        fade(&mut s, 60.0, 500.0);
        near(trained(&s), [0.4, 0.4, 0.4, 0.0, 0.4]);
    }

    #[test]
    fn below_the_games_best_only_sculpted_muscle_fades_here() {
        let mut s = WorkoutSave::default();
        take(&mut s, true, [0.0; 5], 0.2);
        s.now.groups.as_mut().unwrap().trained = five([0.5, 0.2, 0.1, 0.0, 0.3]);
        fade(&mut s, 60.0, 500.0);
        near(trained(&s), [0.2, 0.2, 0.1, 0.0, 0.2]);
    }

    #[test]
    fn a_run_is_worth_less_than_a_lift() {
        let mut s = WorkoutSave::default();
        super::take(&mut s, true, [0.0; _], 0.2);
        let mut run = [0.0; MuscleGroup::COUNT];
        (run[0], run[2]) = (0.015, 0.025);
        super::take(&mut s, true, run, 0.24);
        let t = trained(&s);
        for (i, want) in [(0, 0.232), (1, 0.22), (2, 0.24), (3, 0.22)] {
            assert!((t[i] - want).abs() < 1e-5, "{t:?}");
        }
    }

    #[test]
    fn cardio_takes_off_only_what_came_on_past_the_games_weight() {
        let mut s = WorkoutSave::default();
        burn(&mut s, 1.0);
        assert_eq!(s, WorkoutSave::default());
        s.now.overweight = 0.12;
        super::take(&mut s, true, [0.0; _], 0.2);
        for (total, want) in [(1.0, 0.12), (1.05, 0.07), (1.05, 0.07), (0.0, 0.07), (0.05, 0.02), (0.1, 0.0)] {
            burn(&mut s, total);
            assert!((s.now.overweight - want).abs() < 1e-5, "{total}");
        }
        assert_eq!(s.now.fat, 0.0);
    }
}
