//! Clothes do not press on the body here.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Press;

pub(crate) fn is_reading() -> bool {
    false
}

pub(crate) fn tick(_: usize, _: u64, _: f32, _: f32, _: f32, _: &[usize], _: bool) -> Press {
    Press
}

pub(crate) fn wears_over(_: Vec<u32>) {}

pub(crate) mod skin {
    pub fn tick(_: u64) {}

    pub fn own_model(_: u64) -> Option<u64> {
        None
    }
}
