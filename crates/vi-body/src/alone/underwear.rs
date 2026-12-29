//! The game's underwear stays as it is here.

use body_core::{CharacterSlot, UnderwearConfig, UnderwearPiece};

use crate::wardrobe_naked::{Step, WornPiece};

pub(crate) fn set_config(_: UnderwearConfig) {}

pub(crate) fn is_hidden(_: CharacterSlot) -> bool {
    false
}

pub(crate) fn active(_: CharacterSlot) -> bool {
    false
}

pub(crate) fn start_over() {}

pub(crate) fn since_load(_: u64) -> Option<u64> {
    None
}

pub(crate) fn just_loaded(_: u64) -> bool {
    false
}

pub(crate) fn menu_open() {}

pub(crate) fn note_loaded() {}

pub(crate) fn bare_by_choice(_: CharacterSlot, _: &[WornPiece]) -> bool {
    false
}

pub(crate) fn is_base_layer(_: u32, _: u32) -> bool {
    false
}

pub(crate) fn is_known_forced(_: CharacterSlot, _: u32, _: &[u32]) -> bool {
    false
}

pub(crate) fn taken_off(_: CharacterSlot) -> Vec<UnderwearPiece> {
    Vec::new()
}

pub(crate) fn preview_steps(_: CharacterSlot, _: &[WornPiece], _: bool) -> Vec<Step> {
    Vec::new()
}

pub(crate) fn note_player_look(_: CharacterSlot, _: &[WornPiece]) {}

pub(crate) fn look_due(_: u64) -> bool {
    false
}

pub(crate) fn give_up(_: CharacterSlot, _: &[u32]) {}

pub(crate) fn extend_steps(_: CharacterSlot, _: usize, _: &[WornPiece], _: bool, _: u64, _: &mut Vec<Step>) {}

pub(crate) fn layer_len(_: CharacterSlot) -> usize {
    0
}

pub(crate) fn toggle(_: CharacterSlot) {}

pub(crate) fn toggle_layer(_: CharacterSlot, _: &[WornPiece]) -> usize {
    0
}
