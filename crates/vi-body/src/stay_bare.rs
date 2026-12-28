//! She leaves a wash as she is (user, 27 Dec 2026: "for the leave option, it currently is dress and leave, can you just
//! have her stay nude when leaving?").
//!
//! The game puts her clothes back on when she leaves a shower, a bath or another washing spot. For a short while after
//! she leaves, every garment it puts on comes off again, and her bare look afterwards counts as chosen, not as a
//! shower, so the shower guard puts nothing back. Whatever dresses her after that (wardrobe, outfit menu, a mission)
//! dresses her, and it stays.
//!
//! Leaving is read from her active outfit: the game's washing outfit slot while she washes, another one after.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::wardrobe_naked::{BASE_VARIANT, FULL_NAKED_STRIP, Step, WornPiece};

/// The game's washing outfit slot (Lucia and Jason), seen with PERSCHAR::_GET_ACTIVE_PERSCHAR_OUTFIT_HASH.
pub(crate) const WASH_OUTFIT: u32 = 0xA714_BF1A;
/// The game dresses her in steps, and the shower guard saw it put clothes on once more up to 12 s later.
const WINDOW_MS: u64 = 15_000;

static WASHING: AtomicBool = AtomicBool::new(false);
static LEFT_AT: AtomicU64 = AtomicU64::new(0);
static BARE: AtomicBool = AtomicBool::new(false);

/// From the script thread: her active outfit now.
pub(crate) fn note_outfit(outfit: u32, now: u64) {
    let washing = outfit == WASH_OUTFIT;
    let was = WASHING.swap(washing, Ordering::AcqRel);
    if was && !washing {
        LEFT_AT.store(now.max(1), Ordering::Release);
        BARE.store(true, Ordering::Release);
        tracing::info!(
            "vi_body [stay bare]: she left the wash, clothes the game puts on in the next {} s come off",
            WINDOW_MS / 1000
        );
    } else if washing && !was {
        LEFT_AT.store(0, Ordering::Release);
        BARE.store(false, Ordering::Release);
    }
}

/// Whether clothes the game puts on now come off again.
pub(crate) fn stripping(now: u64) -> bool {
    let at = LEFT_AT.load(Ordering::Acquire);
    at != 0 && now.saturating_sub(at) < WINDOW_MS
}

/// Bare because she left a wash that way: no shower, nothing to put back.
pub(crate) fn chosen_bare() -> bool {
    BARE.load(Ordering::Acquire)
}

/// What she wears now: once the window is over, a garment means something dressed her again, and that stays.
pub(crate) fn note_worn(has_garment: bool, now: u64) {
    if has_garment && BARE.load(Ordering::Acquire) && !stripping(now) {
        BARE.store(false, Ordering::Release);
        LEFT_AT.store(0, Ordering::Release);
        tracing::info!("vi_body [stay bare]: dressed again, that stays");
    }
}

/// Takes off every garment (the same slots as Make Nude); body, hair and face pieces stay.
pub(crate) fn strip_steps(worn: &[WornPiece]) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    for p in worn {
        if p.item != 0 && FULL_NAKED_STRIP.contains(&p.slot) && !steps.iter().any(|s| s.item == p.item) {
            steps.push(Step {
                item: p.item,
                variant: if p.variant != 0 { p.variant } else { BASE_VARIANT },
                add: false,
            });
        }
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(slot: u32, item: u32) -> WornPiece {
        WornPiece { item, variant: 0, slot }
    }

    #[test]
    fn leaving_a_wash_strips_for_a_while_then_dressing_stays() {
        let t = 1_000_000;
        note_outfit(0x1234_5678, t);
        assert!(!chosen_bare() && !stripping(t));
        note_outfit(WASH_OUTFIT, t + 1_000);
        assert!(!chosen_bare(), "washing itself is still the shower guard's");
        note_outfit(0x1234_5678, t + 20_000);
        assert!(chosen_bare() && stripping(t + 20_000) && stripping(t + 34_000));
        note_worn(true, t + 30_000);
        assert!(chosen_bare(), "the game's own clothes in the window do not count");
        assert!(!stripping(t + 35_001));
        note_worn(false, t + 40_000);
        assert!(chosen_bare(), "still bare after the window: still her choice");
        note_worn(true, t + 50_000);
        assert!(!chosen_bare() && !stripping(t + 50_000), "dressed later: stays dressed");
        note_outfit(WASH_OUTFIT, t + 60_000);
        note_outfit(0x1234_5678, t + 70_000);
        assert!(chosen_bare() && stripping(t + 70_000), "every wash again");
        note_outfit(WASH_OUTFIT, t + 80_000);
        assert!(!chosen_bare() && !stripping(t + 80_000), "a new wash ends the old leave");
    }

    #[test]
    fn strip_takes_garments_only() {
        let garment = FULL_NAKED_STRIP[0];
        let steps = strip_steps(&[w(garment, 7), w(garment, 7), w(0x0BAD_F00D, 9), w(garment, 0)]);
        assert_eq!(steps.len(), 1);
        assert!(steps[0].item == 7 && !steps[0].add && steps[0].variant == BASE_VARIANT);
    }
}
