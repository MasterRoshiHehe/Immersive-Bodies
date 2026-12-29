//! Hats, glasses and bags are the game's own business here.

use crate::wardrobe_naked::{Step, WornPiece};

pub fn install(_: usize) {}

pub(crate) fn tick(_: u64) {}

pub(crate) fn note_weapon_wheel_ui() {}

pub(crate) fn note_shop_ui() {}

pub(crate) fn has_pending_post_reload_restore(_: usize, _: u64) -> bool {
    false
}

pub(crate) fn build_post_reload_restore_steps(_: usize, _: &[WornPiece], _: u64) -> Vec<Step> {
    Vec::new()
}

pub(crate) fn mark_post_reload_restore_attempted(_: u64) {}
