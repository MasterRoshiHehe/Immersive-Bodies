//! No fixes for single pieces of clothing here.

use std::path::Path;

use body_core::{BodyPreset, CharacterSlot};

pub struct ReportPiece;

pub struct FixPed<'a> {
    pub ped: usize,
    pub slot: CharacterSlot,
    pub is_player: bool,
    pub worn: &'a [(u32, u32)],
}

pub fn update_worn(_: &[FixPed<'_>]) -> bool {
    false
}

pub fn remember_stand_in(_: Option<(CharacterSlot, Vec<ReportPiece>)>) {}

pub fn remember_player(_: CharacterSlot, _: Option<&BodyPreset>, _: [f32; 6]) {}

pub fn push_for_ped(_: usize) -> [f32; 6] {
    [0.0; 6]
}

pub fn poll_fixes(_: u64, _: &Path) -> bool {
    false
}

pub fn limit_body(_: CharacterSlot, _: &mut BodyPreset) {}
