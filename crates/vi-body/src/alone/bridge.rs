//! The game's clothes stay as they are here.

use crate::wardrobe_naked::WornPiece;

pub(crate) fn tick<'a>(_: u64, _: impl Iterator<Item = (usize, &'a [WornPiece])>) {}
