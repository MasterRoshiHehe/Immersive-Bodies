//! The body keeps its size below clothes here.

use body_core::{BodyPreset, GarmentRefitConfig};

use crate::top_press::Press;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Room {
    pub layered: bool,
    pub support: f32,
    pub motion: Motion,
    pub press: Press,
}

impl Room {
    pub fn sag(&self, _: f32) -> (f32, f32) {
        (0.0, 0.0)
    }

    pub fn keep_size(&mut self, _: i32, _: &[u32]) {}
}

pub fn for_clothes(_: &[u32], _: Option<&BodyPreset>, _: &GarmentRefitConfig) -> Room {
    Room::default()
}

pub fn open_over_bra(_: &[(u32, u32)], _: Option<&BodyPreset>, _: &GarmentRefitConfig) -> bool {
    false
}
