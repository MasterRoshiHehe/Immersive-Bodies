//! The sun leaves no marks here. The tan lines to choose are the game's own.

use std::path::Path;

use body_core::CharacterSlot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DynTan {
    pub(crate) upper: Option<(u32, i32)>,
    pub(crate) lower: Option<(u32, i32)>,
    pub(crate) face: Option<(u32, i32)>,
}

pub(crate) fn dyn_for(_: CharacterSlot) -> Option<DynTan> {
    None
}

pub(crate) fn dyn_bits(_: CharacterSlot) -> u64 {
    0
}

pub(crate) fn is_outside() -> bool {
    false
}

pub(crate) fn init(_: &Path) {}

pub(crate) fn due(_: u64) -> bool {
    false
}

pub(crate) fn tick(_: u64, _: CharacterSlot, _: Option<&[u32]>) {}
