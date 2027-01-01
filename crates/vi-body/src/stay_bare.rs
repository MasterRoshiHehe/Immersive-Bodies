//! She leaves a wash as she is with the plain "Leave" (user, 27 Dec 2026: "for the leave option, it currently is dress
//! and leave, can you just have her stay nude when leaving?"; 20:21 UTC: "it should only be for the leave, not the
//! leave and dress").
//!
//! Leaving is read from her active outfit slot: the game's washing slot while she washes; plain Leave puts the
//! bathrobe slot on, Leave and dress another one. Only after plain Leave, while she still wears the bathrobe slot,
//! garments that show up come off (Better Shower fills the bathrobe slot with her washing look, so normally there
//! is nothing to take off). Her bare look afterwards counts as chosen, not as a shower, so the shower guard puts
//! nothing back. As soon as another slot is worn (wardrobe, outfit menu, a mission), nothing is taken off any more,
//! and the first garment ends the chosen bare look.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::wardrobe_naked::{BASE_VARIANT, FULL_NAKED_STRIP, Step, WornPiece};

/// The game's washing outfit slot (Lucia and Jason), seen with PERSCHAR::_GET_ACTIVE_PERSCHAR_OUTFIT_HASH.
pub(crate) const WASH_OUTFIT: u32 = 0xA714_BF1A;
/// The wardrobe's Bathrobe row slot (catalog_shop_sp): what plain Leave puts on.
pub(crate) const ROBE_OUTFIT: u32 = 0xE2C1_76D8;

static ACTIVE: AtomicU32 = AtomicU32::new(0);
static STRIP: AtomicBool = AtomicBool::new(false);
static BARE: AtomicBool = AtomicBool::new(false);

/// From the script thread: her active outfit slot now.
pub(crate) fn note_outfit(outfit: u32, _now: u64) {
    let was = ACTIVE.swap(outfit, Ordering::AcqRel);
    if was == outfit || outfit == 0 {
        return;
    }
    if was == WASH_OUTFIT && outfit == ROBE_OUTFIT {
        STRIP.store(true, Ordering::Release);
        BARE.store(true, Ordering::Release);
        tracing::info!("vi_body [stay bare]: plain Leave, she stays as she is");
    } else if was == WASH_OUTFIT {
        STRIP.store(false, Ordering::Release);
        BARE.store(false, Ordering::Release);
        tracing::info!("vi_body [stay bare]: Leave and dress (slot {outfit:#010x}), dressed as the game does");
    } else if outfit == WASH_OUTFIT {
        STRIP.store(false, Ordering::Release);
        BARE.store(false, Ordering::Release);
    } else if STRIP.swap(false, Ordering::AcqRel) {
        tracing::info!("vi_body [stay bare]: another outfit slot (slot {outfit:#010x}), she may be dressed");
    }
}

/// She wears the game's washing slot: without clothes now is a wash, however soon after a load.
pub(crate) fn washing() -> bool {
    ACTIVE.load(Ordering::Acquire) == WASH_OUTFIT
}

/// The outfit slot is read this often at most, so a wash can show that much later than the clothes come off.
const SLOT_KNOWN_MS: u64 = 1_000;
static OFF_SINCE: AtomicU64 = AtomicU64::new(0);

/// Whether the clothes have been `off` long enough that a wash would have shown in the outfit slot.
pub(crate) fn off_without_wash(off: bool, now: u64) -> bool {
    if !off || washing() {
        OFF_SINCE.store(0, Ordering::Release);
        return false;
    }
    let since = OFF_SINCE.load(Ordering::Acquire);
    if since == 0 {
        OFF_SINCE.store(now.max(1), Ordering::Release);
        return false;
    }
    now.saturating_sub(since) >= SLOT_KNOWN_MS
}

/// Whether garments that show up now come off again: after plain Leave, while the bathrobe slot is worn.
pub(crate) fn stripping(_now: u64) -> bool {
    STRIP.load(Ordering::Acquire)
}

/// Bare because she left a wash that way: no shower, nothing to put back.
pub(crate) fn chosen_bare() -> bool {
    BARE.load(Ordering::Acquire)
}

/// For a mod that takes clothes off piece by piece: bare is what was chosen, no shower. The first garment ends it.
#[unsafe(no_mangle)]
pub extern "C" fn vi_body_chosen_bare() {
    BARE.store(true, Ordering::Release);
}

/// What she wears now: once nothing is taken off any more, a garment means something dressed her, and that stays.
pub(crate) fn note_worn(has_garment: bool, now: u64) {
    if has_garment && BARE.load(Ordering::Acquire) && !stripping(now) {
        BARE.store(false, Ordering::Release);
        tracing::info!("vi_body [stay bare]: dressed again, that stays");
    }
}

static LUCIA_WEARS: Mutex<Option<Vec<u32>>> = Mutex::new(None);

/// From the script thread: the items Lucia wears, while she is played. Unknown right after a start.
pub(crate) fn note_lucia_wears(items: Vec<u32>) {
    *LUCIA_WEARS.lock().unwrap_or_else(|e| e.into_inner()) = Some(items);
}

pub(crate) fn lucia_wears() -> Option<Vec<u32>> {
    LUCIA_WEARS.lock().unwrap_or_else(|e| e.into_inner()).clone()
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
    fn only_plain_leave_keeps_her_bare_until_another_slot() {
        const OWN: u32 = 0x1234_5678;
        const OTHER: u32 = 0x2222_2222;
        let t = 0;
        note_outfit(OWN, t);
        assert!(!chosen_bare() && !stripping(t));
        assert!(!washing());
        // After a load: the clothes go, and only a moment later the slot says why.
        assert!(!off_without_wash(true, 5_000));
        note_outfit(WASH_OUTFIT, t);
        assert!(washing() && !off_without_wash(true, 9_000), "a wash right after a load");
        assert!(!chosen_bare(), "washing itself is still the shower guard's");
        note_outfit(OWN, t);
        assert!(!chosen_bare() && !stripping(t), "Leave and dress: dressed as the game does");
        assert!(!off_without_wash(true, 10_000) && !off_without_wash(true, 10_900) && off_without_wash(true, 11_000));
        assert!(!off_without_wash(false, 11_100) && !off_without_wash(true, 11_200), "counted from the start again");
        note_outfit(WASH_OUTFIT, t);
        note_outfit(ROBE_OUTFIT, t);
        assert!(chosen_bare() && stripping(t), "plain Leave");
        note_worn(true, t);
        assert!(chosen_bare(), "the bathrobe slot's clothes do not count");
        note_outfit(0, t);
        assert!(stripping(t), "an unreadable slot changes nothing");
        note_outfit(OTHER, t);
        assert!(chosen_bare() && !stripping(t), "another slot: nothing comes off any more");
        note_worn(false, t);
        assert!(chosen_bare());
        note_worn(true, t);
        assert!(!chosen_bare(), "dressed: stays dressed");
        note_outfit(ROBE_OUTFIT, t);
        assert!(!stripping(t), "the bathrobe chosen in the wardrobe is no Leave");
        note_outfit(WASH_OUTFIT, t);
        note_outfit(ROBE_OUTFIT, t);
        note_outfit(WASH_OUTFIT, t);
        assert!(!chosen_bare() && !stripping(t), "a new wash ends the old leave");
    }

    #[test]
    fn strip_takes_garments_only() {
        let garment = FULL_NAKED_STRIP[0];
        let steps = strip_steps(&[w(garment, 7), w(garment, 7), w(0x0BAD_F00D, 9), w(garment, 0)]);
        assert_eq!(steps.len(), 1);
        assert!(steps[0].item == 7 && !steps[0].add && steps[0].variant == BASE_VARIANT);
    }
}
