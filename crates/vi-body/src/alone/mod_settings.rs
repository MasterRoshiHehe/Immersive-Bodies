//! Every setting is in the menu itself here.

pub(crate) const KB_KEY_OPTIONS: &[(&str, i32, i32)] = &[];
pub(crate) const PAD_COMBO_OPTIONS: &[(&str, u16, u16)] = &[];

pub fn register_all() {}

pub(crate) fn get_obody_kb() -> usize {
    0
}

pub(crate) fn get_obody_pad() -> usize {
    0
}

pub(crate) fn get_obody_range() -> usize {
    0
}

pub(crate) fn set_obody_kb(_: usize) {}

pub(crate) fn set_obody_pad(_: usize) {}

pub(crate) fn set_obody_range(_: usize) {}
