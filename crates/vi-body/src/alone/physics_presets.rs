//! No body physics here, so nothing has a preset of them.

use body_core::BodyPhysicsConfig;

pub(crate) type Values = ();
pub(crate) const BODY: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {}

impl Part {
    pub(crate) fn name(self) -> &'static str {
        match self {}
    }

    pub(crate) fn of(self, _: BodyPhysicsConfig) -> Values {
        match self {}
    }

    pub(crate) fn put(self, _: &Values, _: BodyPhysicsConfig) -> BodyPhysicsConfig {
        match self {}
    }
}

pub(crate) fn names(part: Part) -> Vec<String> {
    match part {}
}

pub(crate) fn values(part: Part, _: &str) -> Option<Values> {
    match part {}
}

pub(crate) fn preset_of(part: Part, _: u32, _: &Values) -> Option<(String, bool)> {
    match part {}
}

pub(crate) fn chosen(part: Part, _: u32, _: &str) {
    match part {}
}

pub(crate) fn shown(_: &Option<(String, bool)>) -> String {
    String::new()
}

pub(crate) fn save(part: Part, _: u32, _: &str, _: &Values, _: bool) -> Result<(), &'static str> {
    match part {}
}

pub(crate) fn rename(part: Part, _: &str, _: Option<&str>) -> Result<(), &'static str> {
    match part {}
}
