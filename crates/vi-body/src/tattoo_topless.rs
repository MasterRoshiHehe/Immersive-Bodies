//! Lucia is topless while tattoos are chosen (the game's tattoo shop, RaceMenu's tattoo page) and gets the same
//! pieces back afterwards. User, 2026-12-28.

use std::sync::Mutex;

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
