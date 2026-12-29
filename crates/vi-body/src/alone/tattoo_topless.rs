//! Clothes stay on for tattoos here.

#[derive(Clone, Copy, Debug, Default)]
#[allow(dead_code)]
pub(crate) struct Signs {
    pub inside: bool,
    pub other_camera: bool,
    pub cutscene: bool,
    pub scenario: bool,
}

pub(crate) fn by_artist() -> bool {
    false
}

pub(crate) fn wanted() -> bool {
    false
}

pub(crate) fn chosen() -> Option<[u32; 2]> {
    None
}

pub(crate) fn undressed(_: usize) -> bool {
    false
}

pub(crate) fn goes(_: u32, _: u32, _: Option<[u32; 2]>) -> bool {
    false
}

pub(crate) fn note_signs(_: Signs) {}

pub(crate) fn tick(_: Option<usize>, _: bool, _: bool, _: u64) {}
