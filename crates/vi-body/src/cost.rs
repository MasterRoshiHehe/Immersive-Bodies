//! What this mod costs the game: longest and mean time of its regular work, one log line a minute.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// How often a line is written.
const EVERY_MS: u64 = 60_000;

#[derive(Clone, Copy)]
pub enum Work {
    /// Everything on the script thread in one tick, without the game's own part.
    Tick,
    /// Settings files looked at for changes.
    Files,
    /// The wardrobe and both menus.
    Menus,
    /// The skin a top shapes.
    Skin,
    /// All people and what is worn, in the ticks that have a scan.
    Scan,
    /// The part of the scan that finds the bones for the pose threads.
    Bones,
    /// Bone sizes and clothing bones, for one pose of someone who has any.
    PoseBones,
    /// Springs and hands, for one pose of her.
    PoseSprings,
}

const NAMES: [&str; 8] = ["tick", "files", "menus", "skin", "scan", "bones", "pose bones", "pose springs"];

struct Sum {
    times: AtomicU64,
    ns: AtomicU64,
    most: AtomicU64,
}

static SUMS: [Sum; NAMES.len()] =
    [const { Sum { times: AtomicU64::new(0), ns: AtomicU64::new(0), most: AtomicU64::new(0) } }; NAMES.len()];
static LAST_LINE: AtomicU64 = AtomicU64::new(0);

/// Counts the time until it is dropped.
pub struct Timer(Work, Instant);

pub fn time(work: Work) -> Timer {
    Timer(work, Instant::now())
}

impl Drop for Timer {
    fn drop(&mut self) {
        add(self.0, self.1.elapsed().as_nanos() as u64);
    }
}

fn add(work: Work, ns: u64) {
    let s = &SUMS[work as usize];
    s.times.fetch_add(1, Ordering::Relaxed);
    s.ns.fetch_add(ns, Ordering::Relaxed);
    s.most.fetch_max(ns, Ordering::Relaxed);
}

/// Script thread, every tick.
pub fn tell(now: u64, people: usize) {
    let last = LAST_LINE.load(Ordering::Relaxed);
    if last != 0 && now.saturating_sub(last) < EVERY_MS {
        return;
    }
    LAST_LINE.store(now, Ordering::Relaxed);
    if last != 0 {
        tracing::info!("vi_body [cost]: last {} s, {people} people: {}", (now - last) / 1_000, line());
    }
}

/// Mean and longest in microseconds and how often, for each kind of work. Starts to count anew.
fn line() -> String {
    let parts = NAMES.iter().zip(&SUMS).filter_map(|(name, s)| {
        let [times, ns, most] = [&s.times, &s.ns, &s.most].map(|v| v.swap(0, Ordering::Relaxed));
        let us = |ns: u64| ns as f64 / 1e3;
        (times > 0).then(|| format!("{name} {:.1} us, longest {:.0}, {times} times", us(ns / times), us(most)))
    });
    parts.collect::<Vec<_>>().join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_has_mean_and_longest_and_starts_anew() {
        // `Files` is timed in the tick alone, which no test runs.
        add(Work::Files, 1_000);
        add(Work::Files, 4_000);
        assert!(line().contains("files 2.5 us, longest 4, 2 times"));
        assert!(!line().contains("files"));
    }
}
