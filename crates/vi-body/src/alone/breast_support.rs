//! Clothes have no sliders of their own here.

use std::path::Path;

use body_core::BodyPreset;

use crate::skin_room::Motion;
use crate::wardrobe_naked::WornPiece;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Fit;

impl Fit {
    pub(crate) fn sets(&self, _: &str) -> bool {
        false
    }

    pub(crate) fn shape(&self, _: &mut Option<BodyPreset>) {}

    pub(crate) fn motion(&self) -> Motion {
        Motion
    }
}

pub(crate) fn fit(_: &[WornPiece]) -> Fit {
    Fit
}

pub(crate) fn outer(_: &[WornPiece]) -> Vec<u32> {
    Vec::new()
}

pub(crate) fn tightness(_: &[WornPiece]) -> f32 {
    0.0
}

pub(crate) fn support(_: &[WornPiece]) -> f32 {
    0.0
}

pub(crate) fn size(_: Option<&BodyPreset>) -> f32 {
    0.0
}

pub(crate) fn remember_body(_: Option<&BodyPreset>) {}

pub(crate) fn is_new_for(_: usize, _: &Fit) -> bool {
    false
}

pub fn poll(_: u64, _: &Path) {}

pub(crate) fn changed_clothes() -> bool {
    false
}

pub(crate) fn shape_as_worn(_: usize, _: &mut Option<BodyPreset>) {}
