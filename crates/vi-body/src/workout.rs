//! A lead's body follows the training and the weight (`mods/body_studio/workout.json`, `workout_jason.json`).
//!
//! The game keeps both in the lead's physique record, the one its Fitness app shows: a strength level with the workouts
//! done towards the next one, and a weight tier. That record is part of the save game. It is only read here; the one
//! exception is the reset the player asks for with `reset_training.json` (see `game_script`).
//!
//! The body moves slowly from what it shows now to what the record says, by the game's own clock: a little while the
//! lead is awake, and most of it after sleep. The blend itself is `BodyPreset::blend_body_towards`, used by
//! `state::render_preset`.
//!
//! The place and layout of the record (game 1.0.2.1) come from Kerosene (`src/training_data.cpp`,
//! `research/training/NOTES.md`, github.com/ACDevkit/Kerosene, MIT License, Copyright (c) 2026 ACDevkit and the
//! Kerosene contributors), found there by Daniel210191 and codeApe-7.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use body_core::{CarryOver, MuscleGroups, WorkoutConfig, WorkoutProgress, WorkoutSave};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::{game_script, gym};
use crate::state::{self, WORKOUT_LEADS};
use crate::wardrobe_studio::read_safe;

const RVA_ARENA_BASE: usize = 0xABC_E178;
const RVA_ARENA_SIZE: usize = 0xABC_E1B0;
const RVA_MAP_TYPE: usize = 0xABC_4750;
const ARENA_MAX: usize = 64 << 20;

/// How the game names a lead, and how far the strength goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Lead {
    pub character: u32,
    pub index: u32,
    pub scope: u32,
    /// Lucia has one special body above the regular levels.
    most: i32,
}

pub(crate) const LUCIA: Lead = Lead { character: 0xD058_819F, index: 1, scope: 0xB363_4B85, most: 4 };
const JASON: Lead = Lead { character: 0x072B_3FF4, index: 0, scope: 0x2535_0E5C, most: 3 };
/// In the order of `WORKOUT_LEADS`.
const LEADS: [Lead; 2] = [LUCIA, JASON];

pub(crate) const TOP_LEVEL: i32 = 3;
const WORKOUTS_PER_LEVEL: i32 = 3;
const TOP_WEIGHT: i32 = 3;
/// The full presets belong to level 10. The game itself counts to level 4, which is three steps above level 1; strength
/// goes on with More Jacked, weight is counted here.
const STEPS_TO_TEN: f32 = 9.0;
const STEPS_ADDED: f32 = 6.0;

const POLL: Duration = Duration::from_secs(1);
const SAVE_EVERY_POLLS: u32 = 30;
/// Pauses between full searches (in polls) while a lead is not found, for example in the main menu.
const SEARCH_PAUSE: [u32; 5] = [2, 4, 8, 16, 30];
/// Changes smaller than this are not worth writing the body again.
const REDRAW_STEP: f32 = 0.005;
/// A longer gap between two ticks is a loading screen, not play.
const LONGEST_TICK_MS: u64 = 1_000;

const DAY: i64 = 86_400;
/// The clock never moves this far between two looks at it while the lead is just awake.
const JUMP: i64 = 600;
/// A jump this long is a night's sleep, whether in the game's own beds, a motel or a car.
const NIGHT: i64 = 3 * 3_600;
/// A mod that sets the time without the date goes back a day to reach the next morning.
const LONGEST_SAME_DAY: i64 = 14 * 3_600;
/// A longer jump is another save, not sleep.
const LONGEST_SLEEP: i64 = 3 * DAY;
/// The clock can be set back a little without an older save being loaded.
const SLACK: i64 = 600;
/// This much of a day awake shows at once, the rest after the next sleep.
const AWAKE_SHARE: f32 = 0.3;
/// Without sleep, whatever is more than this many days' growth shows anyway.
const MOST_BANKED: f32 = 1.0;
const HISTORY_EVERY: i64 = 3 * 3_600;
const HISTORY_LEN: usize = 64;
/// After a lead appears (a save loads, the leads are switched) the clock is not trusted yet.
const SETTLE_MS: u64 = 60_000;
/// A jump only counts when no save was loaded shortly after it.
const JUMP_CHECK_MS: u64 = 10_000;
/// An exercise the script heard of is in its file by then.
const REPORT_MS: u64 = 60_000;
/// The game's clock runs 30 times as fast as ours. Only used when it cannot be read.
const CLOCK_SPEED: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Arena {
    base: usize,
    size: usize,
    map_type: usize,
}

impl Arena {
    fn current(image: usize) -> Option<Self> {
        let base = read_safe::<usize>(image + RVA_ARENA_BASE)?;
        let size = read_safe::<usize>(image + RVA_ARENA_SIZE)?;
        (base != 0 && (0x1000..=ARENA_MAX).contains(&size) && base.checked_add(size).is_some())
            .then_some(Self { base, size, map_type: image + RVA_MAP_TYPE })
    }

    fn read<T: Copy>(&self, at: usize) -> Option<T> {
        let inside = at >= self.base && size_of::<T>() <= self.size && at - self.base <= self.size - size_of::<T>();
        inside.then(|| read_safe(at)).flatten()
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MapHeader {
    kind: usize,
    count: u32,
    capacity: u32,
    stride: usize,
    flags: usize,
    descriptor: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Entry {
    bucket: u64,
    key: u64,
    owner: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Skill {
    pub level: i32,
    pub points: i32,
    pub workouts: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Physique {
    character: u32,
    pub body: i32,
    pub weight: i32,
    weight_points: i32,
    weight_change: f32,
    pub strength: Skill,
}

impl Physique {
    fn is_sane(&self, lead: Lead) -> bool {
        self.character == lead.character
            && (0..=lead.most).contains(&self.strength.level)
            && (0..=WORKOUTS_PER_LEVEL).contains(&self.strength.workouts)
            && self.strength.points >= 0
            && (0..=TOP_WEIGHT).contains(&self.weight)
            && (0..=4 * lead.most + TOP_WEIGHT).contains(&self.body)
    }

    /// `jacked` is the text More Jacked saved, `None` without that mod: then the game's level 4 is the full preset.
    /// Every finished workout counts, not only every third one that raises the level.
    fn target(&self, jacked: Option<&str>, name: &str, carry_over: Option<CarryOver>) -> WorkoutProgress {
        let top = TOP_LEVEL as f32;
        let done = (self.strength.level as f32 + self.strength.workouts as f32 / WORKOUTS_PER_LEVEL as f32).min(top);
        let muscle = match jacked {
            None => done / top,
            Some(saved) if done >= top => (top + jacked_steps(saved, name)) / STEPS_TO_TEN,
            Some(_) => done / STEPS_TO_TEN,
        };
        let muscle = carry_over.filter(|_| jacked.is_some()).map_or(muscle, |c| c.apply(muscle));
        WorkoutProgress { muscle, fat: self.weight as f32 / STEPS_TO_TEN, ..Default::default() }.sanitized()
    }
}

/// An entry of the character map leads to its owner object, and that to the physique. A stray copy of the record does
/// not pass this chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    map: usize,
    slot: usize,
}

fn header(arena: &Arena, map: usize) -> Option<MapHeader> {
    arena.read::<MapHeader>(map).filter(|h| {
        h.kind == arena.map_type && h.stride == size_of::<Entry>() && h.count != 0 && h.count <= h.capacity && h.capacity <= 256
    })
}

/// The physique and its address.
pub(crate) fn resolve(arena: &Arena, lead: Lead, place: Place) -> Option<(Physique, usize)> {
    let h = header(arena, place.map)?;
    if place.slot >= h.capacity as usize {
        return None;
    }
    let e: Entry = arena.read(place.map + size_of::<MapHeader>() + place.slot * size_of::<Entry>())?;
    if e.key != u64::from(lead.character) {
        return None;
    }
    let id: [u32; 3] = arena.read(e.owner.checked_add(0x0C)?)?;
    if id != [lead.character, lead.index, lead.scope] {
        return None;
    }
    let at = arena.read::<usize>(e.owner.checked_add(0x50)?)?.checked_add(8)?;
    arena.read::<Physique>(at).filter(|p| p.is_sane(lead)).map(|p| (p, at))
}

/// Goes through the whole arena. Two different records for one lead mean it is not safe to pick one.
fn search(arena: &Arena, lead: Lead) -> Option<Place> {
    let mut found: Option<(Place, usize)> = None;
    let mut chunk = vec![0usize; 0x1_0000];
    let mut start = arena.base;
    let end = arena.base + arena.size;
    while start < end {
        let want = (end - start).min(size_of_val(chunk.as_slice()));
        let mut got = 0;
        let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), start as _, chunk.as_mut_ptr().cast(), want, &mut got) };
        if ok != 0 && got == want {
            for (i, _) in chunk[..want / 8].iter().enumerate().filter(|&(_, &w)| w == arena.map_type) {
                let map = start + i * 8;
                let slots = header(arena, map).map_or(0, |h| h.capacity as usize);
                for place in (0..slots).map(|slot| Place { map, slot }) {
                    let Some((_, at)) = resolve(arena, lead, place) else { continue };
                    if found.is_some_and(|(_, before)| before != at) {
                        return None;
                    }
                    found = Some((place, at));
                }
            }
        }
        start += want;
    }
    found.map(|(place, _)| place)
}

struct Finder {
    lead: Lead,
    arena: Option<Arena>,
    place: Option<Place>,
    misses: usize,
    wait: u32,
}

impl Finder {
    const fn new(lead: Lead) -> Self {
        Self { lead, arena: None, place: None, misses: 0, wait: 0 }
    }

    fn poll(&mut self, arena: Option<Arena>) -> Option<Physique> {
        if arena != self.arena {
            *self = Self { arena, ..Self::new(self.lead) };
        }
        let arena = arena?;
        if let Some((p, _)) = self.place.and_then(|place| resolve(&arena, self.lead, place)) {
            return Some(p);
        }
        self.place = None;
        if self.wait > 0 {
            self.wait -= 1;
            return None;
        }
        self.place = search(&arena, self.lead);
        if self.place.is_none() {
            self.wait = SEARCH_PAUSE[self.misses.min(SEARCH_PAUSE.len() - 1)];
            self.misses += 1;
        } else {
            self.misses = 0;
        }
        self.place.and_then(|place| resolve(&arena, self.lead, place)).map(|(p, _)| p)
    }
}

fn towards(now: f32, goal: f32, up: f32, down: f32) -> f32 {
    if goal > now { (now + up).min(goal) } else { (now - down).max(goal) }
}

/// Each muscle group on its way, and the average the rest of the body follows.
fn muscles(now: WorkoutProgress, goal: WorkoutProgress, up: f32, down: f32) -> (f32, Option<MuscleGroups>) {
    let (Some(mut g), Some(to)) = (now.groups.filter(|g| g.on), goal.groups) else {
        return (towards(now.muscle, goal.muscle, up, down), now.groups);
    };
    for (shown, to) in g.shown.iter_mut().zip(to.shown) {
        *shown = towards(*shown, to, up, down);
    }
    (MuscleGroups::average(&g.shown), Some(g))
}

/// `share` is the part of a full change to the muscular preset. Fat comes a little faster than muscle, everything goes
/// half as fast as it came.
fn grow(now: WorkoutProgress, goal: WorkoutProgress, share: f32) -> WorkoutProgress {
    let fat = share / 0.7;
    let (muscle, groups) = muscles(now, goal, share, share / 2.0);
    WorkoutProgress {
        muscle,
        fat: towards(now.fat, goal.fat, fat, fat / 2.0),
        overweight: now.overweight,
        groups,
    }
}

/// The older way (`days` 0): the same pace in every direction, by play time.
fn advance(now: WorkoutProgress, goal: WorkoutProgress, minutes: f32, dt_ms: u64) -> WorkoutProgress {
    let step = dt_ms as f32 / (minutes * 60_000.0);
    let (muscle, groups) = muscles(now, goal, step, step);
    WorkoutProgress {
        muscle,
        fat: towards(now.fat, goal.fat, step, step),
        overweight: now.overweight,
        groups,
    }
}

/// The last body that was drawn: a step is only drawn once it adds up to `REDRAW_STEP`, or arrives.
fn needs_redraw(drawn: WorkoutProgress, now: WorkoutProgress, goal: WorkoutProgress) -> bool {
    let change = largest_change(drawn, now);
    change > 0.0 && (largest_change(now, goal) == 0.0 || change >= REDRAW_STEP)
}

fn largest_change(a: WorkoutProgress, b: WorkoutProgress) -> f32 {
    let on = |p: WorkoutProgress| p.groups.filter(|g| g.on).map(|g| g.shown);
    let groups = match (on(a), on(b)) {
        (Some(a), Some(b)) => a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max),
        (None, None) => 0.0,
        // The switch itself: drawn at once.
        _ => 1.0,
    };
    (a.muscle - b.muscle).abs().max((a.fat - b.fat).abs()).max(groups)
}

/// One lead's body in time.
#[derive(Default)]
struct Growth {
    save: WorkoutSave,
    drawn: WorkoutProgress,
    /// What the game says the body should be, see `aim`. `None` while the record is not there.
    goal: Option<WorkoutProgress>,
    /// The game's weight is as high as it goes.
    heaviest: bool,
    /// Days a muscle group takes from full to nothing, see `gym`.
    fade_days: f32,
    /// Since when the strength level is higher with no exercise to go with it.
    unexplained: Option<u64>,
    /// Nothing was ever saved for this lead: the body starts where the training already is, instead of growing there.
    fresh: bool,
    /// Until then the clock is ignored, and afterwards only taken over.
    settling: Option<u64>,
    /// A long jump of the clock, and when it happened.
    jump: Option<(i64, u64)>,
}

#[derive(Debug, PartialEq)]
enum Event {
    None,
    Night { days: f32 },
    OlderSave { found: bool },
}

impl Growth {
    fn settle(&mut self, now_ms: u64) {
        self.settling = Some(now_ms + SETTLE_MS);
        self.jump = None;
    }

    /// The goal with the weight levels the game does not know.
    fn aim(&self) -> Option<WorkoutProgress> {
        let over = self.save.now.overweight;
        // With gym training the groups say where the muscles go, not the strength level.
        let groups = self.save.now.groups.map(|g| if g.on { MuscleGroups { shown: g.trained, ..g } } else { g });
        let trained = groups.filter(|g| g.on).map(|g| MuscleGroups::average(&g.trained));
        self.goal.map(|g| WorkoutProgress {
            muscle: trained.unwrap_or(g.muscle),
            fat: (g.fat + over * STEPS_ADDED / STEPS_TO_TEN).min(1.0),
            overweight: over,
            groups,
        })
    }

    /// What only counts the days: the weight past the game's own levels, and muscles nobody trains.
    fn count_days(&mut self, cfg: &WorkoutConfig, days: f32) {
        self.count_weight(cfg, days);
        gym::fade(&mut self.save.now, self.fade_days, days);
    }

    /// What was trained in the gym since the last look. Waits until the save game is known.
    fn train(&mut self, i: usize, feed: Option<gym::Feed>, now_ms: u64) -> bool {
        let Some(feed) = feed else { return gym::take(&mut self.save, false, [0.0; 5], 0.0) };
        self.fade_days = feed.fade_days;
        match self.goal {
            Some(goal) if !self.fresh && self.jump.is_none() && self.settling.is_none_or(|until| now_ms >= until) => {
                // The game can count an exercise before the script's file tells which one it was.
                let seen = self.save.gym.filter(|_| self.save.now.groups.is_some_and(|g| g.on));
                let waits = seen.filter(|s| !s.reported && s.totals == feed.totals[i] && goal.muscle > s.level);
                let level = match waits {
                    Some(s) if now_ms - *self.unexplained.get_or_insert(now_ms) < REPORT_MS => s.level,
                    _ => {
                        self.unexplained = None;
                        goal.muscle
                    }
                };
                gym::take(&mut self.save, feed.on, feed.totals[i], level)
            }
            _ => false,
        }
    }

    /// The game gives no sign of eating on once the weight is at its top, so there the days count: one level for each
    /// seventh of a full change. The added levels go the same way when the weight comes down.
    fn count_weight(&mut self, cfg: &WorkoutConfig, days: f32) {
        let full = if cfg.days > 0.0 { cfg.days } else { WorkoutConfig::default().days };
        let step = days * 7.0 / full / STEPS_ADDED;
        let over = &mut self.save.now.overweight;
        *over = towards(*over, if self.heaviest { 1.0 } else { 0.0 }, step, step);
    }

    fn set_goal(&mut self, goal: Option<WorkoutProgress>, heaviest: bool, now_ms: u64) {
        self.heaviest = heaviest;
        if self.goal.is_none() && goal.is_some() {
            self.settle(now_ms);
        }
        self.goal = goal;
    }

    /// Takes over the clock without any growth. An older save also brings back the body of that time.
    fn resync(&mut self, clock: i64) -> Event {
        let s = &mut self.save;
        let older = s.clock != 0 && clock < s.clock - SLACK;
        s.clock = clock;
        if !older {
            return Event::None;
        }
        s.banked_days = 0.0;
        let found = s.history.iter().rposition(|&(t, _)| t <= clock + SLACK);
        if let Some(&(_, body)) = found.map_or(s.history.first(), |i| s.history.get(i)) {
            s.now = body;
        }
        s.history.truncate(found.map_or(0, |i| i + 1));
        Event::OlderSave { found: found.is_some() }
    }

    fn remember(&mut self) {
        let s = &mut self.save;
        if s.history.last().is_none_or(|&(t, _)| s.clock - t >= HISTORY_EVERY) {
            s.history.push((s.clock, s.now));
            let extra = s.history.len().saturating_sub(HISTORY_LEN);
            s.history.drain(..extra);
        }
    }

    /// `clock` is the game's, `None` when it cannot be read; `dt_ms` is our own time since the last call.
    fn step(&mut self, cfg: &WorkoutConfig, clock: Option<i64>, now_ms: u64, dt_ms: u64) -> Event {
        let Some(goal) = self.aim() else { return Event::None };
        let by_days = cfg.days > 0.0;
        if !by_days {
            self.save.now = advance(self.save.now, goal, cfg.minutes, dt_ms);
        }
        let Some(clock) = clock else {
            let days = dt_ms as f32 * CLOCK_SPEED / (DAY * 1_000) as f32;
            self.count_days(cfg, days);
            if by_days {
                self.save.now = grow(self.save.now, goal, days / cfg.days);
            }
            return Event::None;
        };
        if let Some(until) = self.settling {
            if now_ms < until {
                return Event::None;
            }
            self.settling = None;
            if std::mem::take(&mut self.fresh) {
                self.save.now = goal;
            }
            let e = self.resync(clock);
            self.remember();
            return e;
        }
        if self.save.clock == 0 {
            self.save.clock = clock;
        }
        let passed = clock - self.save.clock;
        if self.jump.is_none() && !(-SLACK..JUMP).contains(&passed) {
            self.jump = Some((self.save.clock, now_ms));
        }
        if let Some((from, at)) = self.jump {
            if now_ms - at < JUMP_CHECK_MS {
                return Event::None;
            }
            self.jump = None;
            let slept = match clock - from {
                j if (-DAY..-SLACK).contains(&j) && j + DAY <= LONGEST_SAME_DAY => j + DAY,
                j => j,
            };
            if !(0..=LONGEST_SLEEP).contains(&slept) {
                return self.resync(clock);
            }
            if slept >= NIGHT {
                let days = slept as f32 / DAY as f32;
                self.count_days(cfg, days);
                let goal = self.aim().unwrap_or(goal);
                if by_days {
                    self.save.now = grow(self.save.now, goal, (self.save.banked_days + days) / cfg.days);
                }
                self.save.banked_days = 0.0;
                self.save.clock = clock;
                self.remember();
                return Event::Night { days };
            }
        }
        if passed > 0 {
            self.count_days(cfg, passed as f32 / DAY as f32);
        }
        if passed > 0 && by_days {
            let days = passed as f32 / DAY as f32;
            let banked = self.save.banked_days + days * (1.0 - AWAKE_SHARE);
            self.save.banked_days = banked.min(MOST_BANKED);
            let shows = days * AWAKE_SHARE + (banked - MOST_BANKED).max(0.0);
            self.save.now = grow(self.save.now, goal, shows / cfg.days);
        }
        self.save.clock = clock;
        self.remember();
        Event::None
    }
}

static GROWTH: Mutex<Option<[Growth; 2]>> = Mutex::new(None);
static LAST_TICK_MS: AtomicU64 = AtomicU64::new(0);
/// Shown by the next tick: a message can only be posted from the game's own thread.
static TOAST: Mutex<Option<String>> = Mutex::new(None);

fn with_growth<T>(f: impl FnOnce(&mut [Growth; 2]) -> T) -> T {
    let mut all = GROWTH.lock().unwrap_or_else(|e| e.into_inner());
    f(all.get_or_insert_with(|| {
        WORKOUT_LEADS.map(|slot| {
            let save = state::load_workout_save(slot);
            Growth { drawn: save.now, fresh: save == WorkoutSave::default(), save, ..Growth::default() }
        })
    }))
}

/// The player has a new body in the world: a save was loaded, or the leads were switched.
pub(crate) fn on_player_changed(now_ms: u64) {
    with_growth(|all| all.iter_mut().for_each(|g| g.settle(now_ms)));
}

/// Called on the game's script tick, so the body only changes while the game runs.
pub(crate) fn tick(now_ms: u64) {
    let last = LAST_TICK_MS.load(Ordering::Relaxed);
    let dt = now_ms.saturating_sub(last);
    if last != 0 && dt < 100 {
        return;
    }
    LAST_TICK_MS.store(now_ms, Ordering::Relaxed);
    if last == 0 {
        return;
    }
    if let Some(text) = TOAST.lock().unwrap_or_else(|e| e.into_inner()).take() {
        unsafe { crate::rva::post_feed_toast("VI Body", &text, 6.0) };
    }
    let clock = game_script::clock();
    for (i, slot) in WORKOUT_LEADS.into_iter().enumerate() {
        let cfg = state::workout(slot);
        if !cfg.enabled {
            continue;
        }
        let changed = with_growth(|all| {
            let g = &mut all[i];
            let before = g.save.now;
            let event = g.step(&cfg, clock, now_ms, dt.min(LONGEST_TICK_MS));
            if event != Event::None {
                tracing::info!("vi_body [workout]: {}: {event:?}: {before:?} -> {:?}", slot.display_name(), g.save.now);
            }
            if g.save.now == before {
                return None;
            }
            let redraw = event != Event::None || needs_redraw(g.drawn, g.save.now, g.aim().unwrap_or(g.save.now));
            if redraw {
                g.drawn = g.save.now;
            }
            Some((g.save.now, redraw))
        });
        if let Some((now, redraw)) = changed {
            state::set_workout_progress(slot, now, redraw);
        }
    }
}

/// How many levels More Jacked (github.com/1FalseMemory/More-Jacked) takes a lead past the game's own strength, from the
/// values it saves. Its levels go from 4, the game's own maximum, to 10.
fn jacked_steps(saved: &str, name: &str) -> f32 {
    const WORKOUTS: [f32; 6] = [3.0, 3.0, 4.0, 4.0, 5.0, 5.0];
    let Ok(v) = serde_json::from_str::<serde_json::Value>(saved) else { return 0.0 };
    let number = |key: &str| v.get(format!("{key}_{name}")).and_then(serde_json::Value::as_f64).map(|n| n.floor() as f32);
    let level = |key: &str| number(key).unwrap_or(4.0).clamp(4.0, 10.0);
    let (picked, earned) = (level("level"), level("earned"));
    let free = v.get("free").and_then(serde_json::Value::as_bool) == Some(true);
    let mut at = if free { picked } else { picked.min(earned) };
    // Workouts towards the next level only belong to the highest one.
    if !free && at == earned && at < 10.0 {
        at += (number("workouts").unwrap_or(0.0) / WORKOUTS[at as usize - 4]).clamp(0.0, 1.0);
    }
    at - 4.0
}

fn now_ms() -> u64 {
    crate::now_ms()
}

/// `reset_training.json` in the settings folder asks for Lucia's strength to go back to nothing, once. The file is
/// renamed before anything is written, so it can never happen twice.
fn take_reset_request(root: &std::path::Path) -> bool {
    let file = root.join("reset_training.json");
    let wanted = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .is_some_and(|v| v.get("lucia").and_then(serde_json::Value::as_bool) == Some(true));
    wanted && std::fs::rename(&file, root.join("reset_training.used.json")).is_ok()
}

fn after_reset(root: &std::path::Path, result: &Result<String, String>) {
    match result {
        Ok(what) => {
            tracing::info!("vi_body [workout]: reset: {what}");
            with_growth(|all| {
                let g = &mut all[0];
                g.save.now = WorkoutProgress::default();
                g.save.banked_days = 0.0;
                g.save.gym = None;
                g.drawn = g.save.now;
                state::store_workout_save(WORKOUT_LEADS[0], &g.save);
            });
            state::set_workout_progress(WORKOUT_LEADS[0], WorkoutProgress::default(), true);
        }
        Err(why) => tracing::warn!("vi_body [workout]: reset not done: {why}"),
    }
    let text = match result {
        Ok(_) => "Lucia's strength is back to zero. Save your game to keep it.".to_owned(),
        Err(_) => "Lucia's strength could not be reset. Nothing was changed.".to_owned(),
    };
    *TOAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(text);
    let (Ok(note) | Err(note)) = result;
    if let Err(e) = std::fs::write(root.join("reset_training.result.txt"), note) {
        tracing::warn!("vi_body [workout]: result of the reset not written: {e}");
    }
}

/// Reading and saving stay off the game's own threads: a search goes through up to 64 MiB.
pub(crate) fn start(image: usize) {
    game_script::start();
    let run = move || {
        let mut finders = LEADS.map(Finder::new);
        let mut seen: [Option<Physique>; 2] = [None; 2];
        let mut saved = with_growth(|all| [all[0].save.clone(), all[1].save.clone()]);
        let mut logged = [(); 2].map(|()| (WorkoutConfig::default(), String::new(), WorkoutProgress::default()));
        let mut polls = 0u32;
        let mut resetting = false;
        let Some(root) = state::body_root() else { return };
        // Both folders lie in the game folder: mods\body_studio and scripts\.data.
        let gym_files = root.ancestors().nth(2).map(|p| (p.join("scripts/gym_training.luau"), p.join("scripts/.data/gym_training.json")));
        let mut feed = None;
        let jacked_file = root.ancestors().nth(2).map(|p| p.join("scripts/.data/jacked.json"));
        loop {
            std::thread::sleep(POLL);
            polls = polls.wrapping_add(1);
            if let Some(game) = root.ancestors().nth(2) {
                crate::hair_growth::poll(game);
            }
            // More Jacked's file stays behind when the mod is taken out, so only its running plugin counts.
            let jacked = jacked_file.as_ref().filter(|_| game_script::is_loaded(b"jacked.asi\0"));
            let jacked = jacked.map(|p| std::fs::read_to_string(p).unwrap_or_default());
            // The script's file stays behind when the mod is taken out, so only a script that is there counts. A file that
            // is being written keeps the last answer.
            feed = match &gym_files {
                Some((script, data)) if script.exists() => std::fs::read_to_string(data).ok().and_then(|t| gym::parse(&t)).or(feed),
                _ => None,
            };
            let wants_reset = !resetting && root.join("reset_training.json").exists();
            for (i, slot) in WORKOUT_LEADS.into_iter().enumerate() {
                let name = slot.display_name();
                let cfg = state::workout(slot);
                let (mut goal, mut heaviest) = (None, false);
                if cfg.enabled || (i == 0 && wants_reset) {
                    let finder = &mut finders[i];
                    let arena = Arena::current(image);
                    if let Some(p) = finder.poll(arena) {
                        let g = p.target(jacked.as_deref(), if slot.is_male() { "jason" } else { "lucia" }, cfg.carry_over);
                        goal = Some(g);
                        heaviest = p.weight == TOP_WEIGHT;
                        if seen[i] != Some(p) {
                            tracing::info!("vi_body [workout]: {name}'s record: {p:?} -> {g:?}");
                            seen[i] = Some(p);
                        }
                    } else if finder.misses == 1 && finder.wait == SEARCH_PAUSE[0] {
                        tracing::info!("vi_body [workout]: {name}'s record is not there yet, the body stays as it is");
                    }
                }
                let (settled, goal) = with_growth(|all| {
                    all[i].set_goal(goal, heaviest, now_ms());
                    if cfg.enabled && all[i].train(i, feed, now_ms()) {
                        tracing::info!("vi_body [gym]: {name}: {:?}", all[i].save.now.groups);
                    }
                    let settled = all[i].settling.is_none_or(|until| now_ms() + SETTLE_MS >= until + 10_000);
                    (settled, all[i].aim())
                });
                if i == 0 && wants_reset && goal.is_some() && settled && crate::rva::local_player_ped().is_some() {
                    if let (Some(arena), Some(place)) = (finders[0].arena, finders[0].place) {
                        if take_reset_request(&root) {
                            resetting = true;
                            game_script::request_reset(arena, place);
                        }
                    }
                }
                let save = with_growth(|all| all[i].save.clone());
                // One line for each change of the settings or the default preset, and for each tenth of the way.
                let own = state::saved_slug_for_target(Some(slot), 0);
                let log = &mut logged[i];
                if largest_change(save.now, log.2) >= 0.1 || (&cfg, &own) != (&log.0, &log.1) {
                    tracing::info!("vi_body [workout]: {name}'s body: {}", state::workout_summary(slot));
                    *log = (cfg, own, save.now);
                }
                let big = largest_change(save.now, saved[i].now) >= 0.02 || goal == Some(save.now) && save.now != saved[i].now;
                if save != saved[i] && (big || polls % SAVE_EVERY_POLLS == 0) {
                    state::store_workout_save(slot, &save);
                    saved[i] = save;
                }
            }
            if resetting && let Some(result) = game_script::reset_result() {
                resetting = false;
                after_reset(&root, &result);
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("vi_body workout".into()).spawn(run) {
        tracing::warn!("vi_body [workout]: not started: {e}");
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const MAP: usize = 0x2_0000 / 8;
    const OWNER: usize = 0x9_0000 / 8;
    pub(crate) const RECORD: usize = 0xA_0000 / 8;

    /// A made-up arena, larger than one search chunk, with her record behind the map.
    pub(crate) struct Fake {
        pub words: Vec<usize>,
        map_type: usize,
    }

    impl Fake {
        pub fn new() -> Self {
            let mut f = Self { words: vec![0; 0x20_0000 / 8], map_type: 0x1234_5678_9ABC };
            f.map(MAP, 5, OWNER);
            f.owner(OWNER, RECORD);
            f.record(RECORD, 1, 0, 0);
            f
        }

        fn at(&self, word: usize) -> usize {
            self.words.as_ptr() as usize + word * 8
        }

        /// Her record's place.
        pub fn place(&self) -> Place {
            search(&self.arena(), LUCIA).unwrap()
        }

        pub fn arena(&self) -> Arena {
            Arena { base: self.at(0), size: self.words.len() * 8, map_type: self.map_type }
        }

        fn map(&mut self, w: usize, slot: usize, owner: usize) {
            let owner = self.at(owner);
            self.words[w] = self.map_type;
            self.words[w + 1] = 2 | 8 << 32;
            self.words[w + 2] = 24;
            self.words[w + 5 + slot * 3 + 1] = LUCIA.character as usize;
            self.words[w + 5 + slot * 3 + 2] = owner;
        }

        fn owner(&mut self, w: usize, record: usize) {
            let record = self.at(record);
            self.words[w + 1] = (LUCIA.character as usize) << 32;
            self.words[w + 2] = LUCIA.index as usize | (LUCIA.scope as usize) << 32;
            self.words[w + 10] = record;
        }

        /// The fields start after an 8-byte header: character, body, weight, two more, then strength.
        pub fn record(&mut self, w: usize, level: usize, workouts: usize, weight: usize) {
            self.words[w + 1] = LUCIA.character as usize | (4 * level + weight) << 32;
            self.words[w + 2] = weight;
            self.words[w + 3] = level << 32;
            self.words[w + 4] = workouts << 32;
        }
    }

    #[test]
    fn finds_her_record_and_follows_it() {
        let mut f = Fake::new();
        let mut finder = Finder::new(LUCIA);
        let p = finder.poll(Some(f.arena())).unwrap();
        assert_eq!((p.strength.level, p.strength.workouts, p.weight), (1, 0, 0));
        f.record(RECORD, 2, 1, 3);
        let p = finder.poll(Some(f.arena())).unwrap();
        assert_eq!((p.strength.level, p.strength.workouts, p.weight, p.body), (2, 1, 3, 11));
        assert_eq!(finder.poll(None), None);
    }

    #[test]
    fn a_broken_or_doubtful_chain_is_never_used() {
        let mut f = Fake::new();
        f.words[OWNER + 2] = LUCIA.index as usize;
        assert_eq!(search(&f.arena(), LUCIA), None, "wrong scope");

        let mut f = Fake::new();
        f.record(RECORD, 9, 0, 0);
        assert_eq!(search(&f.arena(), LUCIA), None, "impossible level");

        let mut f = Fake::new();
        f.words[OWNER + 10] = f.at(0) + f.words.len() * 8 - 16;
        assert_eq!(search(&f.arena(), LUCIA), None, "record runs out of the arena");

        let mut f = Fake::new();
        let (owner, record) = (OWNER + 0x100, RECORD + 0x100);
        f.map(MAP + 0x100, 2, owner);
        f.owner(owner, record);
        f.record(record, 3, 0, 0);
        assert_eq!(search(&f.arena(), LUCIA), None, "two records");
    }

    #[test]
    fn searches_again_only_after_a_pause() {
        let mut f = Fake::new();
        f.record(RECORD, 9, 0, 0);
        let mut finder = Finder::new(LUCIA);
        assert_eq!(finder.poll(Some(f.arena())), None);
        f.record(RECORD, 1, 0, 0);
        assert_eq!(finder.poll(Some(f.arena())), None);
        assert_eq!(finder.poll(Some(f.arena())), None);
        assert!(finder.poll(Some(f.arena())).is_some());
    }

    fn target(level: i32, workouts: i32, weight: i32) -> WorkoutProgress {
        Physique {
            character: LUCIA.character,
            body: 0,
            weight,
            weight_points: 0,
            weight_change: 0.0,
            strength: Skill { level, points: 0, workouts },
        }
        .target(None, "lucia", None)
    }

    #[test]
    fn each_workout_moves_the_goal() {
        assert_eq!(target(0, 0, 0), WorkoutProgress::default());
        assert!((target(0, 1, 0).muscle - 1.0 / 9.0).abs() < 1e-6);
        let steps: Vec<f32> = (0..3).flat_map(|l| (0..3).map(move |w| target(l, w, 0).muscle)).collect();
        assert!(steps.windows(2).all(|p| p[1] > p[0]), "{steps:?}");
        assert_eq!((target(3, 0, 3).muscle, target(3, 2, 3).muscle, target(4, 0, 3).muscle), (1.0, 1.0, 1.0));
        assert!((target(3, 0, 3).fat - 1.0 / 3.0).abs() < 1e-6);
    }

    #[test]
    fn the_body_takes_the_chosen_time_both_ways() {
        let goal = WorkoutProgress { muscle: 1.0, ..Default::default() };
        let mut now = WorkoutProgress { fat: 1.0, ..Default::default() };
        let mut drawn = now;
        let (mut ticks, mut redraws) = (0, 0);
        while now != goal {
            now = advance(now, goal, 10.0, 100);
            if needs_redraw(drawn, now, goal) {
                drawn = now;
                redraws += 1;
            }
            ticks += 1;
            assert!(ticks < 7_000);
        }
        assert!((5_990..=6_010).contains(&ticks), "{ticks} ticks of 100 ms for 10 minutes");
        assert!((150..=201).contains(&redraws), "{redraws}");
        assert_eq!(drawn, goal);
        assert_eq!(advance(now, goal, 10.0, 1_000), goal);
    }

    #[test]
    fn jasons_record_is_his_own() {
        let mut f = Fake::new();
        assert_eq!(search(&f.arena(), JASON), None);
        let (map, owner, record) = (MAP + 0x100, OWNER + 0x100, RECORD + 0x100);
        f.map(map, 3, owner);
        f.owner(owner, record);
        f.record(record, 3, 0, 2);
        f.words[map + 5 + 3 * 3 + 1] = JASON.character as usize;
        f.words[owner + 1] = (JASON.character as usize) << 32;
        f.words[owner + 2] = JASON.index as usize | (JASON.scope as usize) << 32;
        f.words[record + 1] = JASON.character as usize | 14 << 32;
        let his = Finder::new(JASON).poll(Some(f.arena())).unwrap();
        assert_eq!((his.strength.level, his.weight), (3, 2));
        assert_eq!(Finder::new(LUCIA).poll(Some(f.arena())).unwrap().strength.level, 1);
        f.record(record, 4, 0, 0);
        f.words[record + 1] = JASON.character as usize | 16 << 32;
        assert_eq!(search(&f.arena(), JASON), None, "he has no special level");
    }

    const START: i64 = 2_000_000_000;

    /// A lead at `START`, past the first minute, on the way to `goal`.
    fn settled(now: WorkoutProgress, goal: WorkoutProgress) -> Growth {
        let mut g = Growth { save: WorkoutSave { now, ..Default::default() }, ..Default::default() };
        g.set_goal(Some(goal), false, 0);
        assert_eq!(g.step(&WorkoutConfig::default(), Some(START), SETTLE_MS, 100), Event::None);
        assert_eq!((g.save.clock, g.save.now), (START, now));
        g
    }

    /// Lets the clock run awake for `hours`, a minute at a time, then sleeps for `sleep` hours.
    fn live(g: &mut Growth, ms: &mut u64, hours: i64, sleep: i64) {
        let cfg = WorkoutConfig::default();
        for _ in 0..hours * 60 {
            *ms += 2_000;
            assert_eq!(g.step(&cfg, Some(g.save.clock + 60), *ms, 100), Event::None);
        }
        if sleep > 0 {
            let clock = g.save.clock + sleep * 3_600;
            assert_eq!(g.step(&cfg, Some(clock), *ms, 100), Event::None, "waits for a save being loaded");
            *ms += JUMP_CHECK_MS;
            assert!(matches!(g.step(&cfg, Some(clock), *ms, 100), Event::Night { .. }));
        }
    }

    #[test]
    fn a_full_change_takes_the_chosen_days_and_shows_after_sleep() {
        let full = WorkoutProgress { muscle: 1.0, fat: 1.0, ..Default::default() };
        let mut g = settled(WorkoutProgress::default(), full);
        let mut ms = SETTLE_MS;
        live(&mut g, &mut ms, 16, 0);
        let evening = g.save.now.muscle;
        live(&mut g, &mut ms, 0, 8);
        let morning = g.save.now.muscle;
        assert!(morning - evening > 3.0 * evening, "{evening} {morning}");
        assert!((morning - 1.0 / 14.0).abs() < 1e-3);
        assert!((g.save.now.fat - 1.0 / 9.8).abs() < 1e-3);
        for _ in 1..13 {
            live(&mut g, &mut ms, 16, 8);
        }
        assert!(g.save.now.muscle < 1.0 && g.save.now.fat == 1.0);
        live(&mut g, &mut ms, 16, 9);
        assert_eq!(g.save.now.muscle, 1.0);

        // Goes half as fast as it came.
        g.goal = Some(WorkoutProgress::default());
        live(&mut g, &mut ms, 16, 8);
        assert!((g.save.now.muscle - (1.0 - 0.5 / 14.0)).abs() < 1e-3);

        // Without any sleep nothing is lost for good.
        let mut g = settled(WorkoutProgress::default(), full);
        live(&mut g, &mut ms, 24 * 10, 0);
        assert!((g.save.now.muscle - 9.0 / 14.0).abs() < 0.01, "{}", g.save.now.muscle);
    }

    #[test]
    fn a_loaded_save_is_not_a_night() {
        let cfg = WorkoutConfig::default();
        let goal = WorkoutProgress { muscle: 1.0, ..Default::default() };
        let mut g = settled(WorkoutProgress { muscle: 0.2, ..Default::default() }, goal);
        let mut ms = SETTLE_MS;
        for _ in 0..4 {
            live(&mut g, &mut ms, 16, 8);
        }
        let late = g.save.clone();

        // The clock jumps ahead, and a moment later there is a new player: a newer save.
        g.step(&cfg, Some(late.clock + 20 * 3_600), ms, 100);
        ms += 2_000;
        g.settle(ms);
        ms += 30_000;
        assert_eq!(g.step(&cfg, Some(late.clock + 20 * 3_600), ms, 100), Event::None);
        ms += SETTLE_MS;
        assert_eq!(g.step(&cfg, Some(late.clock + 20 * 3_600), ms, 100), Event::None);
        assert_eq!((g.save.now, g.save.clock), (late.now, late.clock + 20 * 3_600));

        // An older save brings back the body of that time.
        let two_days = START + 2 * DAY;
        let then = late.history.iter().rfind(|h| h.0 <= two_days + SLACK).unwrap().1;
        g.settle(ms);
        ms += SETTLE_MS;
        assert_eq!(g.step(&cfg, Some(two_days), ms, 100), Event::OlderSave { found: true });
        assert_eq!((g.save.now, g.save.banked_days), (then, 0.0));
        assert!(then.muscle > 0.2 && then.muscle < late.now.muscle);
        // The same without a new player being seen.
        assert_eq!(g.step(&cfg, Some(START - 9 * DAY), ms, 100), Event::None);
        ms += JUMP_CHECK_MS;
        assert_eq!(g.step(&cfg, Some(START - 9 * DAY), ms, 100), Event::OlderSave { found: false });
        assert!((g.save.now.muscle - 0.2).abs() < 1e-6, "the oldest body known");
        assert_eq!(g.step(&cfg, Some(START + 90 * DAY), ms, 100), Event::None);
        ms += JUMP_CHECK_MS;
        assert_eq!(g.step(&cfg, Some(START + 90 * DAY), ms, 100), Event::None);
        assert!((g.save.now.muscle - 0.2).abs() < 1e-6, "months ahead is another save");
        assert!(g.save.history.len() <= HISTORY_LEN);
    }

    #[test]
    fn every_way_to_sleep_counts() {
        let cfg = WorkoutConfig::default();
        let goal = WorkoutProgress { muscle: 1.0, ..Default::default() };
        // The date moves on in one go, only the time is set, and time runs fast for a few seconds.
        for (steps, each) in [(1, 7 * 3_600), (1, 7 * 3_600 - DAY), (14, 1_800)] {
            let mut g = settled(WorkoutProgress::default(), goal);
            let mut ms = SETTLE_MS;
            live(&mut g, &mut ms, 16, 0);
            let (evening, mut clock) = (g.save.now.muscle, g.save.clock);
            for _ in 0..steps {
                clock += each;
                ms += 500;
                assert_eq!(g.step(&cfg, Some(clock), ms, 100), Event::None);
            }
            ms += JUMP_CHECK_MS;
            assert!(matches!(g.step(&cfg, Some(clock), ms, 100), Event::Night { .. }), "{steps} {each}");
            assert!(g.save.now.muscle > 3.0 * evening && g.save.banked_days == 0.0);
        }
        // Two hours on a bench are not a night.
        let mut g = settled(WorkoutProgress::default(), goal);
        let mut ms = SETTLE_MS;
        for wait in [0, JUMP_CHECK_MS] {
            ms += wait;
            assert_eq!(g.step(&cfg, Some(START + 7_200), ms, 100), Event::None);
        }
        assert!(g.save.banked_days > 0.0 && g.save.now.muscle > 0.0);
    }

    #[test]
    fn grows_by_play_time_without_a_clock_or_when_asked() {
        let goal = WorkoutProgress { muscle: 1.0, ..Default::default() };
        let mut g = settled(WorkoutProgress::default(), goal);
        for _ in 0..48 * 60 {
            g.step(&WorkoutConfig::default(), None, 0, 1_000);
        }
        assert!((g.save.now.muscle - 1.0 / 14.0).abs() < 1e-3, "a day is 48 minutes");
        let by_minutes = WorkoutConfig { days: 0.0, minutes: 10.0, ..Default::default() };
        let mut g = settled(WorkoutProgress::default(), goal);
        for _ in 0..300 {
            g.step(&by_minutes, None, 0, 1_000);
        }
        assert!((g.save.now.muscle - 0.5).abs() < 1e-3);
    }

    fn feed(legs: f32) -> Option<gym::Feed> {
        Some(gym::Feed { on: true, fade_days: 60.0, totals: [[legs, 0.0, 0.0, 0.0, 0.0], [0.0; 5]] })
    }

    #[test]
    fn a_trained_group_grows_alone_and_an_older_save_takes_it_back() {
        let cfg = WorkoutConfig::default();
        let level = WorkoutProgress { muscle: 0.2, ..Default::default() };
        let mut g = settled(level, level);
        let mut ms = SETTLE_MS;
        assert!(!g.train(0, None, ms));
        assert!(g.train(0, feed(0.0), ms));
        live(&mut g, &mut ms, 16, 8);
        let before = g.save.clone();
        assert!((before.now.muscle - 0.2).abs() < 1e-3);

        assert!(g.train(0, feed(0.05), ms));
        assert!(g.train(0, feed(0.1), ms));
        assert_eq!(g.aim().unwrap().groups.unwrap().shown[0], g.save.now.groups.unwrap().trained[0]);
        live(&mut g, &mut ms, 16, 8);
        let shown = g.save.now.groups.unwrap().shown;
        assert!((shown[0] - (0.2 + 1.0 / 14.0)).abs() < 1e-3, "as slowly as everything grows: {shown:?}");
        assert!(shown[1..].iter().all(|v| (v - 0.2).abs() < 1e-3), "{shown:?}");
        assert!((g.save.now.muscle - MuscleGroups::average(&shown)).abs() < 1e-6);
        live(&mut g, &mut ms, 16, 8);
        assert!((g.save.now.groups.unwrap().shown[0] - 0.3).abs() < 0.02);

        // Back to the save before that training: it is gone, and the running totals do not give it again.
        g.settle(ms);
        assert!(!g.train(0, feed(0.1), ms), "the save is not known yet");
        ms += SETTLE_MS;
        assert_eq!(g.step(&cfg, Some(before.clock), ms, 100), Event::OlderSave { found: true });
        assert!(!g.train(0, feed(0.1), ms));
        assert!((g.save.now.groups.unwrap().trained[0] - 0.2).abs() < 1e-3, "{:?}", g.save.now);
    }

    #[test]
    fn a_workout_nobody_reported_trains_everything_after_a_while() {
        let at = |muscle| WorkoutProgress { muscle, ..Default::default() };
        let mut g = settled(at(0.2), at(0.2));
        let ms = SETTLE_MS;
        g.train(0, feed(0.0), ms);
        let trained = |g: &Growth| g.save.now.groups.unwrap().trained.map(|v| (v * 100.0).round() / 100.0);
        g.goal = Some(at(0.24));
        assert!(!g.train(0, feed(0.0), ms + 1_000));
        // The report comes late: only the legs get it.
        assert!(g.train(0, feed(0.05), ms + 5_000));
        assert_eq!(trained(&g), [0.25, 0.2, 0.2, 0.2, 0.2]);
        g.goal = Some(at(0.28));
        assert!(!g.train(0, feed(0.05), ms + 10_000));
        assert!(!g.train(0, feed(0.05), ms + 10_000 + REPORT_MS - 1));
        assert!(g.train(0, feed(0.05), ms + 10_000 + REPORT_MS));
        assert_eq!(trained(&g), [0.29, 0.24, 0.24, 0.24, 0.24]);
    }

    #[test]
    fn untrained_groups_fade_and_the_shape_follows() {
        let level = WorkoutProgress { muscle: 0.5, ..Default::default() };
        let mut g = settled(level, level);
        let mut ms = SETTLE_MS;
        g.train(0, feed(0.0), ms);
        g.fade_days = 60.0;
        let mut legs = 0.0;
        for _ in 0..15 {
            legs += 0.02;
            g.train(0, feed(legs), ms);
            live(&mut g, &mut ms, 16, 8);
        }
        let now = g.save.now.groups.unwrap();
        assert!((now.trained[1] - (0.5 - 12.0 / 60.0)).abs() < 1e-3 && now.trained[0] > 0.79, "{now:?}");
        assert!((now.shown[1] - now.trained[1]).abs() < 0.02 && now.shown[0] > 0.75, "{now:?}");
        // Without the mod the body goes back to following the level.
        assert!(g.train(0, None, ms));
        for _ in 0..30 {
            live(&mut g, &mut ms, 16, 8);
        }
        assert_eq!(g.save.now.muscle, 0.5);
        // The file of such a save can be read back.
        let text = serde_json::to_string(&g.save).unwrap();
        assert_eq!(serde_json::from_str::<WorkoutSave>(&text).unwrap().sanitized(), g.save);
        assert!(!serde_json::to_string(&WorkoutSave::default()).unwrap().contains("gr"), "nothing new without gym training");
    }

    #[test]
    fn strength_goes_to_level_ten_with_more_jacked() {
        assert_eq!(jacked_steps("", "lucia"), 0.0);
        assert_eq!(jacked_steps("[]", "lucia"), 0.0);
        let text = r#"{"earned_lucia":6,"level_lucia":6,"workouts_lucia":2,"earned_jason":10,"level_jason":7}"#;
        assert!((jacked_steps(text, "lucia") - 2.5).abs() < 1e-6);
        assert_eq!(jacked_steps(text, "jason"), 3.0);
        assert_eq!(jacked_steps(r#"{"free":true,"level_lucia":10,"earned_lucia":4}"#, "lucia"), 6.0);

        let muscle = |level, workouts, jacked: &str| {
            let strength = Skill { level, points: 0, workouts };
            Physique { character: 0, body: 0, weight: 0, weight_points: 0, weight_change: 0.0, strength }
                .target(Some(jacked), "lucia", None)
                .muscle
        };
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-6, "{a} {b}");
        near(muscle(0, 0, text), 0.0);
        near(muscle(2, 1, text), (2.0 + 1.0 / 3.0) / 9.0);
        near(muscle(3, 0, ""), 3.0 / 9.0);
        near(muscle(3, 0, text), 5.5 / 9.0);
        near(muscle(4, 0, r#"{"level_lucia":10,"earned_lucia":10}"#), 1.0);
    }

    #[test]
    fn a_lead_followed_for_the_first_time_starts_at_the_level_already_trained() {
        // Level 3 of the game's 4 is level 3 of 10.
        let goal = WorkoutProgress { muscle: 2.0 / 9.0, ..Default::default() };
        let mut g = Growth { fresh: true, ..Default::default() };
        g.set_goal(Some(goal), false, 0);
        let cfg = WorkoutConfig::default();
        g.step(&cfg, Some(START), SETTLE_MS - 1, 100);
        assert_eq!(g.save.now, WorkoutProgress::default(), "the record is not trusted yet");
        g.step(&cfg, Some(START), SETTLE_MS, 100);
        assert_eq!(g.save.now, goal);
        // Only once: from then on the body grows.
        g.set_goal(Some(WorkoutProgress { muscle: 1.0, ..Default::default() }), false, SETTLE_MS);
        g.settle(SETTLE_MS);
        g.step(&cfg, Some(START), 2 * SETTLE_MS, 100);
        assert_eq!(g.save.now, goal);
    }

    #[test]
    fn strength_from_before_the_ten_levels_carries_over() {
        let carry = CarryOver { level: 10.0 / 3.0, muscle: 2.8 / 9.0 };
        let at = |level, workouts, jacked: Option<&str>| {
            let strength = Skill { level, points: 0, workouts };
            Physique { character: 0, body: 0, weight: 0, weight_points: 0, weight_change: 0.0, strength }
                .target(jacked, "lucia", Some(carry))
        };
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-6, "{a} {b}");
        near(at(2, 1, Some("")).muscle, 2.8 / 9.0);
        assert_eq!(at(2, 1, Some("")).fat, 0.0);
        near(at(2, 1, None).muscle, 7.0 / 9.0);
        near(at(0, 0, Some("")).muscle, 0.0);
        let top = |n| format!(r#"{{"level_lucia":{n},"earned_lucia":{n}}}"#);
        let mut all: Vec<f32> = (0..9).map(|n| at(n / 3, n % 3, Some("")).muscle).collect();
        all.extend((4..=10).map(|n| at(3, 0, Some(&top(n))).muscle));
        assert!(all.windows(2).all(|p| p[1] > p[0]), "{all:?}");
        near(all[15], 1.0);
        // She keeps the look she has: nothing fades while the record stays the same.
        let goal = at(2, 1, Some(""));
        let mut g = settled(goal, goal);
        let mut ms = SETTLE_MS;
        for _ in 0..5 {
            live(&mut g, &mut ms, 16, 8);
        }
        assert_eq!(g.save.now, goal);
    }

    #[test]
    fn weight_goes_to_level_ten_at_the_games_heaviest() {
        let third = WorkoutProgress { fat: 1.0 / 3.0, ..Default::default() };
        let mut g = settled(third, third);
        let mut ms = SETTLE_MS;
        live(&mut g, &mut ms, 48, 0);
        assert_eq!(g.save.now, third, "not at the heaviest");
        g.heaviest = true;
        for _ in 0..2 {
            live(&mut g, &mut ms, 16, 8);
        }
        assert!((g.save.now.overweight - 1.0 / 6.0).abs() < 1e-3, "level 5 after two days");
        assert!(g.save.now.fat > third.fat && g.save.now.fat <= 4.0 / 9.0 + 1e-3);
        for _ in 0..12 {
            live(&mut g, &mut ms, 16, 8);
        }
        assert_eq!((g.save.now.overweight, g.save.now.fat), (1.0, 1.0));
        // Losing weight takes the added levels first with it.
        g.heaviest = false;
        g.goal = Some(WorkoutProgress { fat: 2.0 / 9.0, ..Default::default() });
        for _ in 0..30 {
            live(&mut g, &mut ms, 16, 8);
        }
        assert_eq!(g.save.now.overweight, 0.0);
        assert!((g.save.now.fat - 2.0 / 9.0).abs() < 1e-3, "{:?}", g.save.now);
    }

    #[test]
    fn a_reset_is_asked_for_only_once() {
        let root = std::env::temp_dir().join(format!("vi-reset-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        assert!(!take_reset_request(&root));
        std::fs::write(root.join("reset_training.json"), r#"{"lucia":false}"#).unwrap();
        assert!(!take_reset_request(&root));
        std::fs::write(root.join("reset_training.json"), r#"{"lucia":true}"#).unwrap();
        assert!(take_reset_request(&root));
        assert!(!take_reset_request(&root));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
