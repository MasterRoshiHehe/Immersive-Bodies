//! What is worn after a shower is the game's own business here.

use crate::wardrobe_naked::{Step, WornPiece};

pub(crate) fn stripping(_: u64) -> bool {
    false
}

pub(crate) fn washing() -> bool {
    false
}

pub(crate) fn off_without_wash(off: bool, _: u64) -> bool {
    off
}

pub(crate) fn chosen_bare() -> bool {
    false
}

pub(crate) fn strip_steps(_: &[WornPiece]) -> Vec<Step> {
    Vec::new()
}

pub(crate) fn note_worn(_: bool, _: u64) {}

pub(crate) fn note_lucia_wears(_: Vec<u32>) {}
