//! Lucia is topless while tattoos are chosen (the game's tattoo shop, RaceMenu's tattoo page) and gets the same
//! pieces back afterwards. User, 2026-12-28.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::wardrobe_naked::{self, Step, WornPiece};

/// Every slot that covers the upper body: bras and the game's plain top below, tops, open tops, one-pieces, swimsuits.
const UPPER: [u32; 21] = [
    0xA997_270C, 0x3459_6CE1, 0xB717_4333, 0x3F50_F104, 0x690F_FEE0, 0x1F46_FAEE, 0x1B3E_549C, 0x70D4_BE6A, 0xB82D_0DBA,
    0xAC64_1C9A, 0xE06D_30CE, 0x485E_E834, 0x96B7_9275, 0xE067_789F, 0xA292_6F9B, 0xAC82_AD6B, 0x8024_7D56, 0xA90A_E93C,
    0xBCFE_AD6C, 0xF2A8_5059, 0x1FA3_2872,
];
/// The shop's list is read again between its pages: only this long without tattoos is having left them.
const GONE_MS: u64 = 1_000;
/// The same where the page shows a figure in her place: she is not seen then, and is dressed before she is.
const GONE_FIGURE_MS: u64 = 100;
/// A change streams in; asking again at once would only repeat it.
const AGAIN_MS: u64 = 400;

/// Who works in a tattoo shop, by the way the game names them.
const ARTISTS: &str = "Tattoo Parlour ";
/// An artist this close (m) is the one by her chair.
const CLOSE: f32 = 6.0;
const LOOK_MS: u64 = 250;
/// Without the page after this long she is not being tattooed.
const LONGEST_SIT_MS: u64 = 20_000;

/// What tells that she sits down for a tattoo: the game takes her over seconds before the page with the tattoos is up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Signs {
    pub inside: bool,
    pub other_camera: bool,
    pub cutscene: bool,
    pub scenario: bool,
}

impl Signs {
    fn taken_over(self) -> bool {
        self.inside && (self.other_camera || self.cutscene || self.scenario)
    }
}

static BY_ARTIST: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(false);
static SIGNS: Mutex<Signs> = Mutex::new(Signs { inside: false, other_camera: false, cutscene: false, scenario: false });

/// Whether an artist is close to her.
pub(crate) fn by_artist() -> bool {
    BY_ARTIST.load(Ordering::Acquire)
}

/// Whether she is to be topless now: what the shop puts on goes without its top.
pub(crate) fn wanted() -> bool {
    WANTED.load(Ordering::Acquire)
}

pub(crate) fn note_signs(new: Signs) {
    let mut old = SIGNS.lock().unwrap_or_else(|e| e.into_inner());
    if *old != new {
        tracing::info!("vi_body [tattoo topless]: by an artist, {new:?}");
        *old = new;
    }
}

pub(crate) fn is_upper(slot: u32) -> bool {
    UPPER.contains(&slot)
}

fn artist_close(her: usize) -> bool {
    use crate::rva;
    let Some(at) = rva::entity_world_pos(her) else { return false };
    let mut close = false;
    rva::for_each_live_human_ped(|ped, _, pos, model, _, _| {
        close |= ped != her && at.dist(pos) < CLOSE && crate::char_people::PEOPLE.iter().any(|p| p.2 == model && p.0.starts_with(ARTISTS));
    });
    close
}

/// She sits down: from when the game takes her over until the page is up. After that the page alone says how long, so that
/// she is dressed again when she gets up.
#[derive(Default)]
struct Sit {
    since: Option<u64>,
    over: bool,
}

impl Sit {
    fn sits(&mut self, taken_over: bool, page: bool, now: u64) -> bool {
        if !taken_over {
            *self = Self { since: None, over: page };
            return false;
        }
        let since = *self.since.get_or_insert(now);
        self.over |= page || now.saturating_sub(since) > LONGEST_SIT_MS;
        !self.over
    }
}

#[derive(Default)]
struct State {
    ped: usize,
    off: Vec<WornPiece>,
    wanted_ms: u64,
    asked_ms: u64,
    /// The page shows a figure in her place.
    figure: bool,
}

impl State {
    /// The changes to ask for now, from what she wears.
    fn steps(&mut self, ped: usize, worn: &[WornPiece], want: bool, now: u64) -> Vec<Step> {
        // Another body (a load, a switch): what was kept is not hers.
        if ped != self.ped {
            (self.ped, self.off) = (ped, Vec::new());
        }
        if want {
            self.wanted_ms = now;
        }
        if worn.is_empty() || now.saturating_sub(self.asked_ms) < AGAIN_MS {
            return Vec::new();
        }
        let step = |w: &WornPiece, add| Step { item: w.item, variant: wardrobe_naked::swatch(w.variant), add };
        if want {
            let on: Vec<WornPiece> = worn.iter().filter(|w| UPPER.contains(&w.slot)).copied().collect();
            for w in &on {
                if !self.off.iter().any(|o| o.item == w.item) {
                    self.off.push(*w);
                }
            }
            on.iter().map(|w| step(w, false)).collect()
        } else if now.saturating_sub(self.wanted_ms) >= if self.figure { GONE_FIGURE_MS } else { GONE_MS } {
            // What is on again is forgotten.
            self.off.retain(|o| !worn.iter().any(|w| w.item == o.item));
            self.off.iter().map(|o| step(o, true)).collect()
        } else {
            Vec::new()
        }
    }
}

/// The figures that the shop's page shows in her place wear what she came in with, and are gone with the page.
fn lucia_figures(her: usize) -> impl Iterator<Item = usize> {
    wardrobe_naked::target_peds_for_player().into_iter().map(|p| p.0).filter(move |&p| p != her)
}

/// What to take off a figure: nothing has to come back on it.
fn bare(worn: &[WornPiece]) -> Vec<Step> {
    worn.iter().filter(|w| UPPER.contains(&w.slot)).map(|w| Step { item: w.item, variant: wardrobe_naked::swatch(w.variant), add: false }).collect()
}

fn figures(all: impl Iterator<Item = usize>, now: u64) {
    static ASKED: Mutex<Vec<(usize, u64)>> = Mutex::new(Vec::new());
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    asked.retain(|a| now.saturating_sub(a.1) < AGAIN_MS);
    for ped in all {
        if asked.iter().any(|a| a.0 == ped) {
            continue;
        }
        let steps = bare(&wardrobe_naked::complete_worn_pieces(ped));
        if !steps.is_empty() {
            asked.push((ped, now));
            let done = wardrobe_naked::apply_pieces_locked(ped, &steps);
            tracing::info!("vi_body [tattoo topless]: the figure that shows tattoos, {} pieces, {done:?}", steps.len());
        }
    }
}

/// Script thread. `lucia`: the Lucia being played, or nothing when somebody else is.
pub(crate) fn tick(lucia: Option<usize>, want: bool, now: u64) {
    static STATE: Mutex<Option<State>> = Mutex::new(None);
    static SIT: Mutex<(Sit, u64)> = Mutex::new((Sit { since: None, over: false }, 0));
    let sits = {
        let mut sit = SIT.lock().unwrap_or_else(|e| e.into_inner());
        if now.saturating_sub(sit.1) >= LOOK_MS {
            sit.1 = now;
            let close = lucia.is_some_and(artist_close);
            if BY_ARTIST.swap(close, Ordering::AcqRel) && !close {
                note_signs(Signs::default());
            }
        }
        let over = by_artist() && SIGNS.lock().unwrap_or_else(|e| e.into_inner()).taken_over();
        sit.0.sits(over && !crate::wardrobe_studio::race_menu::is_open(), want, now)
    };
    let want = want || sits;
    WANTED.store(want && lucia.is_some(), Ordering::Release);
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_default();
    let Some(ped) = lucia else { return };
    if want {
        let shown: Vec<usize> = lucia_figures(ped).collect();
        state.figure = !shown.is_empty();
        figures(shown.into_iter(), now);
    }
    if !want && state.off.is_empty() {
        return;
    }
    let worn = wardrobe_naked::complete_worn_pieces(ped);
    let steps = state.steps(ped, &worn, want, now);
    if steps.is_empty() {
        return;
    }
    state.asked_ms = now;
    let done = wardrobe_naked::apply_pieces_locked(ped, &steps);
    tracing::info!("vi_body [tattoo topless]: want={want}, {} pieces, {done:?}", steps.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_off_when_she_sits_down_and_only_the_page_keeps_it_off() {
        let mut s = Sit::default();
        assert!(!s.sits(false, false, 0));
        assert!(s.sits(true, false, 1_000) && s.sits(true, false, 6_000), "down in the chair");
        assert!(!s.sits(true, true, 6_300), "the page is up");
        assert!(!s.sits(true, false, 60_000), "gone again: she gets up, and is dressed");
        assert!(!s.sits(false, false, 63_000));
        assert!(s.sits(true, false, 70_000), "another one");
        assert!(!s.sits(true, false, 70_001 + LONGEST_SIT_MS), "that was something else");
        let at = |inside, scenario| Signs { inside, scenario, ..Default::default() }.taken_over();
        assert!(at(true, true) && !at(true, false) && !at(false, true));
        assert!(crate::char_people::PEOPLE.iter().filter(|p| p.0.starts_with(ARTISTS)).count() > 15);
    }

    #[test]
    fn the_top_comes_off_for_tattoos_and_comes_back() {
        let w = |item, slot| WornPiece { item, variant: 1, slot };
        let (bra, tee, jeans) = (w(1, 0xA997_270C), w(2, 0xB717_4333), w(3, 0x1D4C_528A));
        assert_eq!(bare(&[bra, tee, jeans]).iter().map(|s| (s.item, s.add)).collect::<Vec<_>>(), [(1, false), (2, false)], "the figure keeps her jeans");
        let mut s = State::default();
        let off = s.steps(7, &[bra, tee, jeans], true, 1_000);
        assert_eq!(off.iter().map(|s| (s.item, s.add)).collect::<Vec<_>>(), [(1, false), (2, false)]);
        assert!(s.steps(7, &[jeans], true, 2_000).is_empty(), "off already");
        assert!(s.steps(7, &[jeans], false, 2_500).is_empty(), "a moment without the list is not leaving");
        let back = s.steps(7, &[jeans], false, 3_100);
        assert_eq!(back.iter().map(|s| (s.item, s.add)).collect::<Vec<_>>(), [(1, true), (2, true)]);
        assert!(s.steps(7, &[bra, tee, jeans], false, 4_000).is_empty() && s.off.is_empty(), "back on");
        s.figure = true;
        assert!(!s.steps(7, &[tee], true, 5_000).is_empty());
        assert_eq!(s.steps(7, &[jeans], false, 5_401).len(), 1, "back at once behind a figure");
        assert!(s.steps(8, &[jeans], false, 9_000).is_empty(), "another body gets nothing of hers");
    }
}
