//! No outfit menu here.

use body_core::CharacterSlot;

use super::WardrobeRowKind;
use crate::wardrobe_naked::WornPiece;

pub(super) const SHAPE: [(&str, &str, WardrobeRowKind); 0] = [];

pub(super) enum Menu {}

pub(super) fn tick_always(_: u64, _: bool) {}

pub(super) fn wears_saved(_: CharacterSlot, _: &[WornPiece]) -> bool {
    false
}

pub(super) fn can_open(_: u64, _: bool) -> bool {
    false
}

impl Menu {
    pub(super) fn open(_: bool, _: bool, _: u64) -> Result<Self, &'static str> {
        Err("Leave the wardrobe first.")
    }

    pub(super) fn is_leaving(&self) -> bool {
        match *self {}
    }

    pub(super) fn goes_to_race(&self) -> bool {
        match *self {}
    }

    pub(super) fn is_away(&self) -> bool {
        match *self {}
    }

    pub(super) fn is_finished(&self) -> bool {
        match *self {}
    }

    pub(super) fn run(&mut self, _: &str, _: &str, _: &str, _: &str, _: &mut Option<String>, _: u64) -> Option<String> {
        match *self {}
    }

    pub(super) fn close(&mut self, _: bool, _: u64) {
        match *self {}
    }

    pub(super) fn tick(&mut self, _: bool, _: bool, _: u64) -> Option<String> {
        match *self {}
    }

    pub(super) fn write_state(&self, _: &mut String) {
        match *self {}
    }

    pub(super) fn shown_ped(&self) -> usize {
        match *self {}
    }

    pub(super) fn shown_line(&self) -> String {
        match *self {}
    }
}
