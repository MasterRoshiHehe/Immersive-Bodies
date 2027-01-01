//! Breast sag belongs to the body physics, which are not here.

pub const FLOOR: f32 = 0.0;

#[derive(Clone, Copy)]
pub struct Hold;

pub fn hold(_: f32, _: f32) -> Hold {
    Hold
}

pub fn get(_: usize) -> (f32, f32) {
    (0.0, 0.0)
}

pub fn set(_: usize, _: Hold) -> bool {
    false
}

pub fn lowered(own: f32, _: f32, _: f32) -> f32 {
    own
}

pub fn hang(_: usize) -> f32 {
    0.0
}
