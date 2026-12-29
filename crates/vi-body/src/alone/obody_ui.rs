//! No bodies for other people here.

use crate::obody_target::TargetedPed;

pub fn install(_: usize) {}

pub fn tick(_: u64) {}

pub fn is_open() -> bool {
    false
}

pub fn on_presets_hot_reloaded() {}

pub(crate) fn on_gdl_push_event(_: [u32; 6]) -> bool {
    false
}

pub(crate) fn hold_still(_: usize) {}

pub(crate) fn commit_target_preset(_: &TargetedPed, _: Option<String>) -> Result<(), String> {
    Err("not in this version".to_owned())
}
