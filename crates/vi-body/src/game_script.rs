//! A small script of our own, run by ViceHook on the game's script thread: native functions only work there.
//!
//! It reads the game's clock, and it does the one reset of Lucia's strength the player can ask for (see `workout`).
//! What a reset has to change besides the record comes from Kerosene (`src/training_data.cpp`, MIT License, Copyright
//! (c) 2026 ACDevkit and the Kerosene contributors): the level in the statistics, the muscle look, and the health a
//! level gave.

use std::ffi::c_void;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::workout::{Arena, LUCIA, Physique, Place, Skill, TOP_LEVEL, resolve};

const CLOCK_SECONDS: u64 = 0xED1B_C94D_8702_7417;
const PLAYER_INDEX: u64 = 0x26A8_372B_B81C_7A4F;
const PLAYER_CHARACTER: u64 = 0x6BB6_83FC_651C_CE47;
const PLAYER_PED: u64 = 0x6471_F11F_F69D_8A77;
const CHARACTER_ID: u64 = 0x0CDE_8ACB_5D22_736D;
const GET_CHARACTER_RANK: u64 = 0x5BEA_2E0B_9957_1F5A;
const SET_CHARACTER_RANK: u64 = 0xC944_1974_E6FA_0BD7;
const GET_PED_RANK: u64 = 0xD6FB_F21F_5B37_1DC1;
const SET_PED_RANK: u64 = 0xA2B8_2B1A_A25E_D1FD;
const STAT_IS_VALID: u64 = 0xE368_BC00_3B70_1E68;
const STAT_GET_INT: u64 = 0x37FD_10C1_8980_43D5;
const STAT_SET_INT: u64 = 0x6A19_A111_5B22_0A20;

const MUSCLE: u64 = 29;
const MAX_HEALTH: u64 = 30;
const WEAKEST_LOOK: i32 = 40;
const HEALTH_PER_LEVEL: i32 = 10;
const HIGHEST_RANK: i32 = 1_000;

// Sun on her skin, for the dynamic tan (`tan.rs`). Names and argument counts from Kerosene's natives.h.
const GET_CLOCK_HOURS: u64 = 0x3D4E_6E66_37D3_0DF7;
const GET_CLOCK_MINUTES: u64 = 0x47DC_2440_B1E9_DDCE;
const GET_INTERIOR_FROM_ENTITY: u64 = 0xA89B_909E_4BE8_9767;
const IS_PED_IN_ANY_VEHICLE: u64 = 0xE2DA_35F4_6685_4298;
const IS_PED_ON_ANY_BIKE: u64 = 0x94C7_4948_338D_2A83;
const GET_RAIN_LEVEL: u64 = 0x3ECF_DDB4_6CE4_A0B3;
const ACTIVE_OUTFIT: u64 = 0x191B_F9A5_3177_25A0; // PERSCHAR::_GET_ACTIVE_PERSCHAR_OUTFIT_HASH
const IS_GAMEPLAY_CAM_RENDERING: u64 = 0xB7CB_1BED_799F_158E;
const IS_CINEMATIC_IDLE_CAM_RENDERING: u64 = 0x7A1B_32DF_74B5_2D9A;
const IS_CUTSCENE_PLAYING: u64 = 0x5729_0336_25ED_A6F2;
const IS_PED_USING_ANY_SCENARIO: u64 = 0x7F07_AEBC_A854_B5CF;
/// Read every this many loops (the loop waits WAIT_MS).
const SUN_EVERY: u32 = 2;

const WAIT_MS: u32 = 500;
/// The wait while she stands by a tattoo artist: she is to be topless before she sits.
const WAIT_BY_ARTIST_MS: u32 = 50;

struct ViceHook {
    register: unsafe extern "C" fn(*mut c_void, extern "C" fn()),
    wait: unsafe extern "C" fn(u32),
    init: unsafe extern "C" fn(u64),
    push: unsafe extern "C" fn(u64),
    call: unsafe extern "C" fn() -> *const u64,
    exists: unsafe extern "C" fn(u64) -> bool,
}

static VICEHOOK: OnceLock<ViceHook> = OnceLock::new();
static CLOCK: AtomicI64 = AtomicI64::new(0);
static RESET: Mutex<Option<(Arena, Place)>> = Mutex::new(None);
static RESULT: Mutex<Option<Result<String, String>>> = Mutex::new(None);

/// The game's clock in seconds since 1970, `None` while it cannot be read.
pub(crate) fn clock() -> Option<i64> {
    Some(CLOCK.load(Ordering::Relaxed)).filter(|&t| t > 0)
}

/// `name` ends with a zero.
pub(crate) fn is_loaded(name: &[u8]) -> bool {
    debug_assert_eq!(name.last(), Some(&0));
    !unsafe { GetModuleHandleA(name.as_ptr()) }.is_null()
}

pub(crate) fn request_reset(arena: Arena, place: Place) {
    if VICEHOOK.get().is_none() {
        *RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err("no script of ours is running".to_owned()));
        return;
    }
    *RESET.lock().unwrap_or_else(|e| e.into_inner()) = Some((arena, place));
}

pub(crate) fn reset_result() -> Option<Result<String, String>> {
    RESULT.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn load() -> Option<(ViceHook, *mut c_void)> {
    unsafe {
        let host = GetModuleHandleA(b"ViceHook.dll\0".as_ptr());
        if host.is_null() {
            return None;
        }
        let get = |name: &[u8]| GetProcAddress(host, name.as_ptr());
        let hook = ViceHook {
            register: std::mem::transmute(get(b"scriptRegister\0")?),
            wait: std::mem::transmute(get(b"scriptWait\0")?),
            init: std::mem::transmute(get(b"nativeInit\0")?),
            push: std::mem::transmute(get(b"nativePush64\0")?),
            call: std::mem::transmute(get(b"nativeCall\0")?),
            exists: std::mem::transmute(get(b"nativeExists\0")?),
        };
        Some((hook, crate::vise_host::own_module()?))
    }
}

pub(crate) fn start() {
    let Some((hook, module)) = load() else {
        tracing::warn!("vi_body [script]: ViceHook's scripts are not there: the body follows play time, not the game's clock");
        return;
    };
    let register = hook.register;
    if VICEHOOK.set(hook).is_ok() {
        unsafe { register(module, script) };
    }
}

extern "C" fn script() {
    let Some(vh) = VICEHOOK.get() else { return };
    let mut said = false;
    let mut said_sun = false;
    let mut n: u32 = 0;
    loop {
        n = n.wrapping_add(1);
        if n % SUN_EVERY == 0 && crate::tan::wants_sample() {
            if let Some(s) = vh.sun_sample() {
                if !said_sun {
                    said_sun = true;
                    tracing::info!("vi_body [tan]: the sun can be read ({s:?})");
                }
                crate::tan::set_sample(s);
            }
        }
        if unsafe { (vh.exists)(CLOCK_SECONDS) } {
            // An int: only the lower half of the result counts.
            let t = i64::from(vh.int(CLOCK_SECONDS, &[]));
            CLOCK.store(t, Ordering::Relaxed);
            if !said && t > 0 {
                said = true;
                tracing::info!("vi_body [script]: the game's clock can be read ({t})");
            }
        }
        if let Some(outfit) = vh.active_outfit() {
            crate::stay_bare::note_outfit(outfit, crate::now_ms());
        }
        let wanted = RESET.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some((arena, place)) = wanted {
            let result = vh.reset_strength(&arena, place);
            *RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
        }
        for _ in 0..WAIT_MS / WAIT_BY_ARTIST_MS {
            if !crate::tattoo_topless::by_artist() {
                unsafe { (vh.wait)(WAIT_MS) };
                break;
            }
            crate::tattoo_topless::note_signs(vh.signs());
            unsafe { (vh.wait)(WAIT_BY_ARTIST_MS) };
        }
    }
}

/// The new strength and body type for a record, everything else in it stays.
fn weakest(p: &Physique) -> (Skill, i32) {
    (Skill { level: 0, points: 0, workouts: 0 }, p.weight)
}

/// Replaces a value, if it still is what it was.
fn replace<T: Copy + PartialEq>(at: usize, old: T, new: T) -> bool {
    let mut done = 0;
    crate::wardrobe_studio::read_safe::<T>(at) == Some(old)
        && unsafe {
            WriteProcessMemory(GetCurrentProcess(), at as _, (&raw const new).cast(), size_of::<T>(), &mut done) != 0
        }
        && done == size_of::<T>()
}

impl ViceHook {
    fn invoke(&self, id: u64, args: &[u64]) -> [u64; 2] {
        unsafe {
            (self.init)(id);
            for &a in args {
                (self.push)(a);
            }
            let r = (self.call)();
            if r.is_null() { [0; 2] } else { r.cast::<[u64; 2]>().read_unaligned() }
        }
    }

    fn int(&self, id: u64, args: &[u64]) -> i32 {
        self.invoke(id, args)[0] as i32
    }

    /// The played character's active outfit slot (the washing one while she washes). `None` when a function is missing.
    fn active_outfit(&self) -> Option<u32> {
        if [PLAYER_INDEX, PLAYER_CHARACTER, ACTIVE_OUTFIT].iter().any(|&id| !unsafe { (self.exists)(id) }) {
            return None;
        }
        let player = self.int(PLAYER_INDEX, &[]);
        let who = self.int(PLAYER_CHARACTER, &[player as u64]) as u32;
        Some(self.int(ACTIVE_OUTFIT, &[u64::from(who), 0]) as u32)
    }

    /// What tells that the game has taken her over. Nothing while a function is missing.
    fn signs(&self) -> crate::tattoo_topless::Signs {
        let needed = [PLAYER_PED, GET_INTERIOR_FROM_ENTITY, IS_PED_IN_ANY_VEHICLE, IS_GAMEPLAY_CAM_RENDERING,
            IS_CINEMATIC_IDLE_CAM_RENDERING, IS_CUTSCENE_PLAYING, IS_PED_USING_ANY_SCENARIO];
        let ped = if needed.iter().all(|&id| unsafe { (self.exists)(id) }) { self.invoke(PLAYER_PED, &[]) } else { [0; 2] };
        if ped == [0; 2] {
            return Default::default();
        }
        let yes = |id: u64, args: &[u64]| self.int(id, args) as u8 != 0;
        crate::tattoo_topless::Signs {
            inside: self.int(GET_INTERIOR_FROM_ENTITY, &ped) != 0 && !yes(IS_PED_IN_ANY_VEHICLE, &[ped[0], ped[1], 0, 0, 0]),
            other_camera: !yes(IS_GAMEPLAY_CAM_RENDERING, &[]) && !yes(IS_CINEMATIC_IDLE_CAM_RENDERING, &[]),
            cutscene: yes(IS_CUTSCENE_PLAYING, &[]),
            scenario: yes(IS_PED_USING_ANY_SCENARIO, &[ped[0], ped[1], 0]),
        }
    }

    /// Where the played character is now, for the dynamic tan. `None` when a function is missing.
    fn sun_sample(&self) -> Option<crate::sun_exposure::SunSample> {
        let needed = [CLOCK_SECONDS, GET_CLOCK_HOURS, GET_CLOCK_MINUTES, PLAYER_PED, GET_INTERIOR_FROM_ENTITY,
            IS_PED_IN_ANY_VEHICLE, IS_PED_ON_ANY_BIKE, GET_RAIN_LEVEL];
        if needed.iter().any(|&id| !unsafe { (self.exists)(id) }) {
            return None;
        }
        let ped = self.invoke(PLAYER_PED, &[]);
        if ped == [0; 2] {
            return None;
        }
        let clock = i64::from(self.int(CLOCK_SECONDS, &[]));
        let hours = self.int(GET_CLOCK_HOURS, &[]);
        let minutes = self.int(GET_CLOCK_MINUTES, &[]);
        if clock <= 0 || !(0..24).contains(&hours) || !(0..60).contains(&minutes) {
            return None;
        }
        let interior = self.int(GET_INTERIOR_FROM_ENTITY, &[ped[0], ped[1]]);
        let in_vehicle = self.int(IS_PED_IN_ANY_VEHICLE, &[ped[0], ped[1], 0, 0, 0]) as u8 != 0;
        let on_bike = in_vehicle && self.int(IS_PED_ON_ANY_BIKE, &[ped[0], ped[1]]) as u8 != 0;
        let rain = f32::from_bits(self.invoke(GET_RAIN_LEVEL, &[])[0] as u32);
        Some(crate::sun_exposure::SunSample {
            clock,
            hour: hours as f32 + minutes as f32 / 60.0,
            outside: interior == 0,
            in_vehicle,
            on_bike,
            rain: if rain.is_finite() { rain.clamp(0.0, 1.0) } else { 0.0 },
        })
    }

    /// Runs on the script thread, where the game's scripts change the record too, and without a wait in between.
    fn reset_strength(&self, arena: &Arena, place: Place) -> Result<String, String> {
        let needed = [
            PLAYER_INDEX, PLAYER_CHARACTER, PLAYER_PED, CHARACTER_ID, GET_CHARACTER_RANK, SET_CHARACTER_RANK,
            GET_PED_RANK, SET_PED_RANK, STAT_IS_VALID, STAT_GET_INT, STAT_SET_INT,
        ];
        if let Some(id) = needed.iter().find(|&&id| !unsafe { (self.exists)(id) }) {
            return Err(format!("the game has no function {id:#x}"));
        }
        let (old, at) = resolve(arena, LUCIA, place).ok_or("her record has moved")?;
        let id = self.int(CHARACTER_ID, &[u64::from(LUCIA.character)]);
        let rank = |which| self.int(GET_CHARACTER_RANK, &[id as u64, which]);
        if id < 0 {
            return Err("the game does not know her".to_owned());
        }
        let (muscle, health) = (rank(MUSCLE), rank(MAX_HEALTH));
        if !(0..=100).contains(&muscle) || !(1..=HIGHEST_RANK).contains(&health) {
            return Err(format!("her muscle {muscle} or health {health} makes no sense"));
        }
        let (strength, body) = weakest(&old);
        let strength_at = at + std::mem::offset_of!(Physique, strength);
        if !replace(strength_at, old.strength, strength) {
            return Err("her strength could not be written".to_owned());
        }
        if !replace(at + std::mem::offset_of!(Physique, body), old.body, body) {
            replace(strength_at, strength, old.strength);
            return Err("her body type could not be written".to_owned());
        }

        // The level in the statistics.
        let mut key: [u32; 4] = [0x29BF_0DEE, 0xBA36_579A, LUCIA.scope, u32::MAX];
        let key = key.as_mut_ptr() as u64;
        let mut value = [-1i64; 2];
        let mut stat = "none".to_owned();
        if self.int(STAT_IS_VALID, &[key]) as u8 != 0 && self.int(STAT_GET_INT, &[key, value.as_mut_ptr() as u64]) as u8 != 0 {
            stat = (value[0] as i32).to_string();
            self.invoke(STAT_SET_INT, &[key, 0]);
        }

        let lost = old.strength.level.min(TOP_LEVEL) * HEALTH_PER_LEVEL;
        self.set_rank(id, MUSCLE, WEAKEST_LOOK);
        self.set_rank(id, MAX_HEALTH, (health - lost).max(1));
        let now = resolve(arena, LUCIA, place).map(|(p, _)| p);
        Ok(format!(
            "before: {old:?}, level in the statistics {stat}, muscle {muscle}, max health {health}; after: {now:?}, muscle {}, max health {}",
            rank(MUSCLE),
            rank(MAX_HEALTH)
        ))
    }

    /// Her character's value, and that of her body in the world when she is being played.
    fn set_rank(&self, id: i32, which: u64, rank: i32) {
        if self.int(GET_CHARACTER_RANK, &[id as u64, which]) != rank {
            self.invoke(SET_CHARACTER_RANK, &[id as u64, which, rank as u64]);
        }
        let player = self.int(PLAYER_INDEX, &[]);
        if self.int(PLAYER_CHARACTER, &[player as u64]) as u32 != LUCIA.character {
            return;
        }
        let ped = self.invoke(PLAYER_PED, &[]);
        if ped != [0; 2] && self.int(GET_PED_RANK, &[ped[0], ped[1], which]) != rank {
            self.invoke(SET_PED_RANK, &[ped[0], ped[1], which, rank as u64]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_only_what_it_expects() {
        let mut v = [Skill { level: 2, points: 5, workouts: 1 }, Skill { level: 1, points: 1, workouts: 1 }];
        let (old, none) = (v[0], Skill { level: 0, points: 0, workouts: 0 });
        let at = v.as_mut_ptr() as usize;
        assert!(!replace(at, none, none));
        assert!(replace(at, old, none));
        assert_eq!(unsafe { (&raw const v).read_volatile() }, [none, Skill { level: 1, points: 1, workouts: 1 }]);
        assert!(!replace(8, old, none));
    }

    /// The few natives a reset needs, with values of their own.
    #[derive(Default)]
    struct Game {
        id: u64,
        args: Vec<u64>,
        result: [u64; 2],
        missing: u64,
        playing_her: bool,
        character: [i32; 2],
        ped: [i32; 2],
        stat: i32,
    }

    static GAME: Mutex<Option<Game>> = Mutex::new(None);

    fn game<T>(f: impl FnOnce(&mut Game) -> T) -> T {
        f(GAME.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
    }

    unsafe extern "C" fn register(_: *mut c_void, _: extern "C" fn()) {}
    unsafe extern "C" fn wait(_: u32) {}
    unsafe extern "C" fn init(id: u64) {
        game(|g| (g.id, g.args) = (id, Vec::new()));
    }
    unsafe extern "C" fn push(v: u64) {
        game(|g| g.args.push(v));
    }
    unsafe extern "C" fn exists(id: u64) -> bool {
        game(|g| g.missing != id)
    }
    unsafe extern "C" fn call() -> *const u64 {
        game(|g| {
            let at = |which: u64| (which - MUSCLE) as usize;
            let a = g.args.clone();
            // The upper half of an int's result is not cleared by the game.
            let int = |v: i32| [0xDEAD_0000_0000 | u64::from(v as u32), 0];
            g.result = match g.id {
                PLAYER_INDEX => int(0),
                PLAYER_CHARACTER => int(if g.playing_her { LUCIA.character as i32 } else { 5 }),
                PLAYER_PED => [7, 8],
                CHARACTER_ID => int(if a == [u64::from(LUCIA.character)] { 77 } else { -1 }),
                GET_CHARACTER_RANK if a[0] == 77 => int(g.character[at(a[1])]),
                SET_CHARACTER_RANK if a[0] == 77 => {
                    g.character[at(a[1])] = a[2] as i32;
                    [0; 2]
                }
                GET_PED_RANK if a[..2] == [7, 8] => int(g.ped[at(a[2])]),
                SET_PED_RANK if a[..2] == [7, 8] => {
                    g.ped[at(a[2])] = a[3] as i32;
                    [0; 2]
                }
                STAT_IS_VALID => int(1),
                STAT_GET_INT => {
                    unsafe { *(a[1] as *mut i32) = g.stat };
                    int(1)
                }
                STAT_SET_INT => {
                    g.stat = a[1] as i32;
                    int(1)
                }
                _ => panic!("{:#x} {a:?}", g.id),
            };
            (&raw const g.result).cast()
        })
    }

    #[test]
    fn a_reset_takes_strength_and_its_health_and_nothing_else() {
        let vh = ViceHook { register, wait, init, push, call, exists };
        let mut fake = crate::workout::tests::Fake::new();
        fake.record(crate::workout::tests::RECORD, 2, 1, 3);
        // Cardio and what follows lie behind the strength.
        let after = crate::workout::tests::RECORD + 5;
        fake.words[after] = 0x1234_5678;
        let (arena, place) = (fake.arena(), fake.place());
        let before = fake.words.clone();
        let new_game = |g: &mut Game| {
            *g = Game { playing_her: true, character: [80, 140], ped: [80, 140], stat: 2, ..Game::default() }
        };

        game(new_game);
        game(|g| g.missing = STAT_SET_INT);
        assert!(vh.reset_strength(&arena, place).is_err());
        game(|g| (g.missing, g.character) = (0, [80, -1]));
        assert!(vh.reset_strength(&arena, place).is_err());
        assert_eq!(fake.words, before, "nothing is changed unless everything can be");

        game(new_game);
        let said = vh.reset_strength(&arena, place).unwrap();
        assert!(said.contains("max health 140") && said.contains("max health 120"), "{said}");
        let (now, _) = resolve(&arena, LUCIA, place).unwrap();
        assert_eq!((now.strength, now.body, now.weight), (Skill { level: 0, points: 0, workouts: 0 }, 3, 3));
        let changed: Vec<_> = (0..before.len()).filter(|&i| before[i] != fake.words[i]).collect();
        assert!(changed.iter().all(|&i| i > after - 5 && i < after), "{changed:?}");
        game(|g| assert_eq!((g.character, g.ped, g.stat), ([40, 120], [40, 120], 0)));

        // Jason is being played: her body is not in the world.
        fake.record(crate::workout::tests::RECORD, 1, 0, 0);
        game(new_game);
        game(|g| g.playing_her = false);
        vh.reset_strength(&arena, place).unwrap();
        game(|g| assert_eq!((g.character, g.ped), ([40, 130], [80, 140])));
    }
}
