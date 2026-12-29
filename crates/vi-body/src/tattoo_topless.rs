//! While tattoos are chosen (the game's tattoo shop, RaceMenu's tattoo page) Lucia wears only the lower underwear that the
//! player chose for the outfit she has on, or nothing when none was chosen (user, 2026-12-29; topless since 2026-12-28).
//! Her jewellery and glasses stay. Afterwards she gets the same pieces back.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::wardrobe_naked::{self, Step, WornPiece};

/// Every slot that covers the upper body: bras and the game's plain top below, tops, open tops, one-pieces, swimsuits.
const UPPER: [u32; 21] = [
    0xA997_270C, 0x3459_6CE1, 0xB717_4333, 0x3F50_F104, 0x690F_FEE0, 0x1F46_FAEE, 0x1B3E_549C, 0x70D4_BE6A, 0xB82D_0DBA,
    0xAC64_1C9A, 0xE06D_30CE, 0x485E_E834, 0x96B7_9275, 0xE067_789F, 0xA292_6F9B, 0xAC82_AD6B, 0x8024_7D56, 0xA90A_E93C,
    0xBCFE_AD6C, 0xF2A8_5059, 0x1FA3_2872,
];
const UNDIES: u32 = 0x768B_C00A;
/// Belts, the plain bottom and the lingerie slot: they go with the clothes. Shoes and trousers are garments anyway.
const LOWER: [u32; 3] = [0xA6D1_34C6, 0x4E34_7DC1, 0xB26E_035D];
/// A piece that does not go on after so many times is not asked for for ever.
const MOST_ASKS: u32 = 40;
const MOST_ASKS_FIGURE: u32 = 5;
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

static CHOSEN: Mutex<Option<[u32; 2]>> = Mutex::new(None);
static UNDRESSED: AtomicUsize = AtomicUsize::new(0);

/// The underwear that stays on for tattoos, with its colours.
pub(crate) fn chosen() -> Option<[u32; 2]> {
    *CHOSEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether her clothes are off for tattoos, or not all back on yet: no shower, and no look of the player's.
pub(crate) fn undressed(ped: usize) -> bool {
    ped != 0 && UNDRESSED.load(Ordering::Acquire) == ped
}

/// Whether a piece goes, when `chosen` is what stays.
pub(crate) fn goes(item: u32, slot: u32, chosen: Option<[u32; 2]>) -> bool {
    if slot == UNDIES { chosen.is_none_or(|c| c[0] != item) } else { UPPER.contains(&slot) || LOWER.contains(&slot) || wardrobe_naked::is_garment_slot(slot) }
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
    /// What she came in with is known. What the shop puts on her after that is not hers.
    known: bool,
    chosen: Option<[u32; 2]>,
    asks: u32,
    wanted_ms: u64,
    asked_ms: u64,
    /// The page shows a figure in her place.
    figure: bool,
}

impl State {
    /// What she came in with, before anything goes. `choose` tells the player's underwear in it.
    fn meet(&mut self, ped: usize, worn: &[WornPiece], choose: impl Fn(&[WornPiece]) -> Option<u32>) {
        // Another body (a load, a switch): what was kept is not hers.
        if ped != self.ped {
            *self = Self { ped, ..Default::default() };
        }
        // Not all back on yet: that is still what she came in with.
        if self.known || worn.is_empty() {
            return;
        }
        self.known = true;
        self.asks = 0;
        if !self.off.is_empty() {
            return;
        }
        let picked = choose(worn).and_then(|item| worn.iter().find(|w| w.item == item && w.slot == UNDIES));
        self.chosen = picked.map(|w| [w.item, wardrobe_naked::swatch(w.variant)]);
        self.off = worn.iter().filter(|w| w.slot == UNDIES || goes(w.item, w.slot, self.chosen)).copied().collect();
    }

    /// The changes to ask for now, from what she wears.
    fn steps(&mut self, ped: usize, worn: &[WornPiece], want: bool, now: u64) -> Vec<Step> {
        if ped != self.ped {
            *self = Self { ped, ..Default::default() };
        }
        if want {
            self.wanted_ms = now;
        } else if self.known {
            (self.known, self.asks) = (false, 0);
        }
        if worn.is_empty() || now.saturating_sub(self.asked_ms) < AGAIN_MS {
            return Vec::new();
        }
        let steps = if want {
            bare(worn, self.chosen.filter(|_| self.asks < MOST_ASKS))
        } else if now.saturating_sub(self.wanted_ms) >= if self.figure { GONE_FIGURE_MS } else { GONE_MS } {
            // What is on again is forgotten.
            self.off.retain(|o| !worn.iter().any(|w| w.item == o.item));
            if self.asks >= MOST_ASKS {
                let left: Vec<u32> = self.off.drain(..).map(|o| o.item).collect();
                tracing::warn!("vi_body [tattoo topless]: these did not go on again: {left:08x?}");
            }
            self.off.iter().map(|o| Step { item: o.item, variant: wardrobe_naked::swatch(o.variant), add: true }).collect()
        } else {
            Vec::new()
        };
        self.asks += u32::from(steps.iter().any(|s| s.add));
        steps
    }
}

/// The figures that the shop's page shows in her place wear what she came in with, and are gone with the page.
fn lucia_figures(her: usize) -> impl Iterator<Item = usize> {
    wardrobe_naked::target_peds_for_player().into_iter().map(|p| p.0).filter(move |&p| p != her)
}

/// Leaves only the chosen underwear, and puts it on where it is missing.
fn bare(worn: &[WornPiece], chosen: Option<[u32; 2]>) -> Vec<Step> {
    let mut steps: Vec<Step> = worn
        .iter()
        .filter(|w| goes(w.item, w.slot, chosen))
        .map(|w| Step { item: w.item, variant: wardrobe_naked::swatch(w.variant), add: false })
        .collect();
    if let Some([item, variant]) = chosen.filter(|c| !worn.iter().any(|w| w.item == c[0])) {
        steps.push(Step { item, variant, add: true });
    }
    steps
}

fn figures(all: impl Iterator<Item = usize>, now: u64) {
    static ASKED: Mutex<Vec<(usize, u64, u32)>> = Mutex::new(Vec::new());
    let mut asked = ASKED.lock().unwrap_or_else(|e| e.into_inner());
    asked.retain(|a| now.saturating_sub(a.1) < 10 * AGAIN_MS);
    for ped in all {
        let before = asked.iter().find(|a| a.0 == ped).map_or((0, 0), |a| (a.1, a.2));
        if now.saturating_sub(before.0) < AGAIN_MS {
            continue;
        }
        let worn = wardrobe_naked::complete_worn_pieces(ped);
        if worn.is_empty() {
            continue;
        }
        let steps = bare(&worn, chosen());
        // Asking for the underwear over and over does not bring it.
        if steps.is_empty() || (before.1 >= MOST_ASKS_FIGURE && steps.iter().all(|s| s.add)) {
            continue;
        }
        asked.retain(|a| a.0 != ped);
        asked.push((ped, now, before.1 + 1));
        let done = wardrobe_naked::apply_pieces_locked(ped, &steps);
        tracing::info!("vi_body [tattoo topless]: the figure that shows tattoos, {} pieces, {done:?}", steps.len());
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
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = guard.get_or_insert_default();
    let Some(ped) = lucia else {
        WANTED.store(false, Ordering::Release);
        UNDRESSED.store(0, Ordering::Release);
        return;
    };
    let worn = if want || !state.off.is_empty() { wardrobe_naked::complete_worn_pieces(ped) } else { Vec::new() };
    if want && !(state.known && state.ped == ped) {
        state.meet(ped, &worn, |worn| crate::underwear::chosen_lower(body_core::CharacterSlot::Lucia, worn));
        if state.known {
            *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = state.chosen;
            tracing::info!("vi_body [tattoo topless]: {} pieces go, the chosen underwear is {:08x?}", state.off.len(), state.chosen);
        }
    }
    // Before it is known what she came in with, nothing goes.
    let want = want && state.known;
    WANTED.store(want, Ordering::Release);
    if want {
        let shown: Vec<usize> = lucia_figures(ped).collect();
        state.figure = !shown.is_empty();
        figures(shown.into_iter(), now);
    }
    let steps = state.steps(ped, &worn, want, now);
    UNDRESSED.store(if want || !state.off.is_empty() { ped } else { 0 }, Ordering::Release);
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

    const NOTHING_CHOSEN: fn(&[WornPiece]) -> Option<u32> = |_| None;

    fn w(item: u32, slot: u32) -> WornPiece {
        WornPiece { item, variant: 1, slot }
    }

    fn names(steps: &[Step]) -> Vec<(u32, bool)> {
        steps.iter().map(|s| (s.item, s.add)).collect()
    }

    #[test]
    fn only_the_chosen_underwear_stays_and_all_comes_back() {
        let (bra, tee, jeans, shoes) = (w(1, 0xA997_270C), w(2, 0xB717_4333), w(3, 0x1D4C_528A), w(4, 0xD7C6_BADD));
        let (thong, ring, hair) = (w(5, UNDIES), w(6, 0x7939_AA29), w(7, 0x1234));
        let all = [bra, tee, jeans, shoes, thong, ring, hair];
        let mut s = State::default();
        s.meet(7, &all, |_| Some(5));
        assert_eq!(names(&s.steps(7, &all, true, 1_000)), [(1, false), (2, false), (3, false), (4, false)]);
        assert!(s.steps(7, &[thong, ring, hair], true, 2_000).is_empty(), "off already");
        // The shop puts its own on her: that goes and is not hers afterwards.
        let shops = w(8, 0x9173_11A8);
        s.meet(7, &[shops, ring, hair], NOTHING_CHOSEN);
        assert_eq!(names(&s.steps(7, &[shops, ring, hair], true, 2_500)), [(8, false), (5, true)]);
        assert!(s.steps(7, &[thong, ring, hair], false, 3_000).is_empty(), "a moment without the list is not leaving");
        assert_eq!(names(&s.steps(7, &[thong, ring, hair], false, 3_600)), [(1, true), (2, true), (3, true), (4, true)]);
        assert!(s.steps(7, &all, false, 4_500).is_empty() && s.off.is_empty(), "back on");
        // The next visit in another outfit, none chosen: the game's own go too, and come back.
        let dressed = [w(9, 0xE067_789F), thong, hair];
        s.meet(7, &dressed, NOTHING_CHOSEN);
        assert_eq!(names(&s.steps(7, &dressed, true, 9_000)), [(9, false), (5, false)]);
        s.figure = true;
        assert_eq!(names(&s.steps(7, &[hair], false, 9_401)), [(9, true), (5, true)], "back at once behind a figure");
        assert!(s.steps(8, &[hair], false, 12_000).is_empty(), "another body gets nothing of hers");
    }

    #[test]
    fn a_piece_that_does_not_go_on_is_given_up() {
        let (tee, hair) = (w(2, 0xB717_4333), w(7, 0x1234));
        let mut s = State::default();
        s.meet(7, &[tee, hair], NOTHING_CHOSEN);
        assert_eq!(s.steps(7, &[tee, hair], true, 1_000).len(), 1);
        let asked = (0..100u64).filter(|i| !s.steps(7, &[hair], false, 3_000 + i * 500).is_empty()).count();
        assert_eq!(asked as u32, MOST_ASKS);
        assert!(s.off.is_empty());
    }

    #[test]
    fn the_figure_wears_the_chosen_underwear() {
        let (bra, shorts, plain) = (w(1, 0xA997_270C), w(3, 0x9173_11A8), w(4, UNDIES));
        assert_eq!(names(&bare(&[bra, shorts, plain], Some([5, 1]))), [(1, false), (3, false), (4, false), (5, true)]);
        assert_eq!(names(&bare(&[bra, shorts, plain], None)), [(1, false), (3, false), (4, false)]);
        assert!(bare(&[w(5, UNDIES)], Some([5, 1])).is_empty());
    }
}
