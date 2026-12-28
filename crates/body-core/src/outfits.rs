//! Outfits put together piece by piece: which clothes go on together, what is kept about saved outfits beside the game's
//! own save (`outfits.json`), and which mask belongs to which outfit. Nothing here knows the game.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::CharacterSlot;

/// Texts of the names the player types. The game keeps a name as the number of a text.
pub const NAME_LABELS: u32 = 0xBEBE_A000;
pub const MOST_NAMES: u32 = 1024;
/// The game's own "Outfit", shown with a number.
pub const OUTFIT_LABEL: u32 = 0xCBE6_2F7C;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub item: u32,
    /// The style (`0`: whichever the piece starts with).
    #[serde(default)]
    pub variant: u32,
}

/// The clothes worn together, first below, last on top. Every piece is in it once.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Look(pub Vec<Piece>);

impl Look {
    pub fn has(&self, item: u32) -> bool {
        self.0.iter().any(|p| p.item == item)
    }

    pub fn items(&self) -> Vec<u32> {
        self.0.iter().map(|p| p.item).collect()
    }

    pub fn take_off(&mut self, item: u32) {
        self.0.retain(|p| p.item != item);
    }

    /// Puts a piece on. What `makes_way` names comes off for it.
    pub fn put_on(&mut self, piece: Piece, makes_way: impl Fn(u32) -> bool) {
        if let Some(p) = self.0.iter_mut().find(|p| p.item == piece.item) {
            p.variant = piece.variant;
        } else {
            // In the place of what it takes over, so that the list does not jump.
            let at = self.0.iter().position(|p| makes_way(p.item));
            self.0.retain(|p| !makes_way(p.item));
            self.0.insert(at.unwrap_or(self.0.len()).min(self.0.len()), piece);
        }
    }

    /// The same clothes in the same styles, in any order.
    pub fn is_same(&self, other: &Self) -> bool {
        self.missing_in(other).is_empty() && other.missing_in(self).is_empty()
    }

    /// The pieces that `other` does not have, or has in another style.
    pub fn missing_in(&self, other: &Self) -> Vec<Piece> {
        let same = |a: u32, b: u32| a == b || a == 0 || b == 0;
        let is_there = |p: &Piece| other.0.iter().any(|o| o.item == p.item && same(o.variant, p.variant));
        self.0.iter().filter(|p| !is_there(p)).copied().collect()
    }

    pub fn without(&self, gone: impl Fn(u32) -> bool) -> Self {
        Self(self.0.iter().filter(|p| !gone(p.item)).copied().collect())
    }
}

/// What is known about one of the lead's saved outfits beside what the game keeps.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedOutfit {
    /// The clothes when it was saved here, or when its mask was chosen.
    pub look: Look,
    /// Put on in place of the mask from the wheel.
    pub mask: Option<Piece>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LeadOutfits {
    /// What the player last put together in the menu.
    pub last: Option<Look>,
    /// By the number of the game's slot, in hex.
    pub saved: BTreeMap<String, SavedOutfit>,
    /// The menu's pages of outfits in the order that the player gave them, by the ids of their rows. Only the menu
    /// knows it: nothing moves in the game's slots.
    pub order: BTreeMap<String, Vec<String>>,
}

impl LeadOutfits {
    pub fn of_slot(&self, slot: u32) -> Option<&SavedOutfit> {
        self.saved.get(&key(slot))
    }

    pub fn of_slot_mut(&mut self, slot: u32) -> &mut SavedOutfit {
        self.saved.entry(key(slot)).or_default()
    }

    pub fn forget(&mut self, slot: u32) {
        self.saved.remove(&key(slot));
    }

    /// The mask for the clothes worn now. `is_loose`: what does not tell outfits apart (masks, underwear).
    pub fn mask_for(&self, worn: &Look, is_loose: impl Fn(u32) -> bool) -> Option<Piece> {
        let worn = worn.without(&is_loose).items();
        self.saved.values().find_map(|s| {
            let mask = s.mask?;
            let look = s.look.without(&is_loose).items();
            (!look.is_empty() && same_items(&look, &worn)).then_some(mask)
        })
    }

    /// The look made here that `worn` is, with nothing but `is_loose` pieces more or less. The last one goes first.
    pub fn own_look(&self, worn: &[u32], is_loose: impl Fn(u32) -> bool) -> Option<&Look> {
        let firm = |all: &[u32]| all.iter().copied().filter(|&i| !is_loose(i)).collect::<Vec<_>>();
        let worn = firm(worn);
        let looks = self.last.iter().chain(self.saved.values().map(|s| &s.look).filter(|l| !l.0.is_empty()));
        looks.into_iter().find(|l| same_items(&firm(&l.items()), &worn))
    }
}

fn key(slot: u32) -> String {
    format!("{slot:08x}")
}

fn same_items(a: &[u32], b: &[u32]) -> bool {
    a.iter().all(|i| b.contains(i)) && b.iter().all(|i| a.contains(i))
}

/// Two pieces that are worn together although the game takes `under` off for `over`, with the places on the body that they
/// count as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layered {
    pub over: u32,
    pub under: u32,
    pub over_place: u32,
    pub under_place: u32,
}

/// `outfits.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OutfitBook {
    pub lucia: LeadOutfits,
    pub jason: LeadOutfits,
    /// What is layered in these outfits.
    pub layered: Vec<Layered>,
    /// The lists show every piece of the wardrobe, not only what the lead owns.
    pub show_all: bool,
    /// The typed names, by the number that the save has for them. None is ever given a second time or taken out: an
    /// older save may still use it.
    pub names: BTreeMap<String, String>,
}

impl OutfitBook {
    /// An unreadable file is put aside, not lost.
    pub fn load(path: &Path) -> Self {
        let Ok(text) = fs::read_to_string(path) else { return Self::default() };
        serde_json::from_str(&text).unwrap_or_else(|_| {
            let _ = fs::copy(path, path.with_extension("json.broken"));
            Self::default()
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        crate::write_json_atomic(path, self)
    }

    pub fn of(&self, lead: CharacterSlot) -> &LeadOutfits {
        if lead.is_male() { &self.jason } else { &self.lucia }
    }

    pub fn of_mut(&mut self, lead: CharacterSlot) -> &mut LeadOutfits {
        if lead.is_male() { &mut self.jason } else { &mut self.lucia }
    }

    pub fn name_of(&self, label: u32) -> Option<&str> {
        self.names.get(&key(label)).map(String::as_str)
    }

    pub fn all_names(&self) -> impl Iterator<Item = (u32, &str)> {
        self.names.iter().filter_map(|(k, v)| Some((u32::from_str_radix(k, 16).ok()?, v.as_str())))
    }

    /// The label of a typed name: the one it had before, or a new one. `None` when there is no room.
    pub fn label_for(&mut self, name: &str) -> Option<u32> {
        let name = tidy_name(name);
        if name.is_empty() {
            return None;
        }
        if let Some((label, _)) = self.all_names().find(|(_, n)| *n == name) {
            return Some(label);
        }
        let next = self.all_names().map(|(l, _)| l + 1).max().unwrap_or(NAME_LABELS).max(NAME_LABELS);
        if next >= NAME_LABELS + MOST_NAMES {
            return None;
        }
        self.names.insert(key(next), name);
        Some(next)
    }
}

/// What the game's texts can show. The signs left out would be read as formatting.
pub fn tidy_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !c.is_control() && !"~<>{}\\%".contains(*c)).take(24).collect();
    kept.trim().to_owned()
}

/// The first number that no other outfit with this name has.
pub fn free_number(taken: &[(u32, u32)], label: u32) -> u32 {
    (0..).find(|n| !taken.contains(&(label, *n))).unwrap_or(0)
}

/// How the wardrobe shows a name: its own "Outfit" always with a number, others from the second one on.
pub fn shown_name(text: &str, label: u32, number: u32) -> String {
    if label == OUTFIT_LABEL || number > 0 { format!("{text} {}", number + 1) } else { text.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIRT: u32 = 1;
    const TANK: u32 = 2;
    const JACKET: u32 = 3;
    const MASK: u32 = 9;

    fn p(item: u32) -> Piece {
        Piece { item, variant: 0 }
    }
    fn look(items: &[u32]) -> Look {
        Look(items.iter().map(|&i| p(i)).collect())
    }

    #[test]
    fn pieces_are_layered_or_take_over() {
        let mut l = look(&[SHIRT, JACKET]);
        l.put_on(p(TANK), |i| i == SHIRT);
        assert_eq!(l.items(), [TANK, JACKET]);
        l.put_on(p(SHIRT), |_| false);
        assert_eq!(l.items(), [TANK, JACKET, SHIRT]);
        l.put_on(Piece { item: TANK, variant: 7 }, |i| i == TANK);
        assert_eq!((l.0.len(), l.0[0].variant), (3, 7));
        l.take_off(JACKET);
        assert_eq!(l.items(), [TANK, SHIRT]);
    }

    #[test]
    fn a_look_is_the_same_in_any_order_but_not_in_another_style() {
        assert!(look(&[1, 2]).is_same(&look(&[2, 1])));
        assert!(!look(&[1, 2]).is_same(&look(&[1])));
        let blue = Look(vec![Piece { item: 1, variant: 5 }]);
        assert!(blue.is_same(&look(&[1])), "no style named: any");
        assert_eq!(blue.missing_in(&Look(vec![Piece { item: 1, variant: 6 }])).len(), 1);
    }

    #[test]
    fn the_mask_follows_its_outfit() {
        let mut lead = LeadOutfits::default();
        *lead.of_slot_mut(0xE251_A9C6) = SavedOutfit { look: look(&[SHIRT, JACKET]), mask: Some(p(MASK)) };
        lead.of_slot_mut(1).look = look(&[TANK]);
        lead.of_slot_mut(2).mask = Some(p(8));
        let loose = |i: u32| i == MASK || i == 50;
        assert_eq!(lead.mask_for(&look(&[JACKET, SHIRT, MASK]), loose), Some(p(MASK)));
        assert_eq!(lead.mask_for(&look(&[JACKET, SHIRT, 50]), loose), Some(p(MASK)));
        assert_eq!(lead.mask_for(&look(&[SHIRT]), loose), None);
        assert_eq!(lead.mask_for(&look(&[TANK]), loose), None, "that one has no mask");
        assert_eq!(lead.mask_for(&look(&[]), loose), None, "an outfit without clothes says nothing");
    }

    #[test]
    fn own_looks_are_known_again() {
        let mut lead = LeadOutfits { last: Some(look(&[TANK, 50])), ..Default::default() };
        lead.of_slot_mut(1).look = look(&[SHIRT, JACKET]);
        let loose = |i: u32| i >= 50;
        assert_eq!(lead.own_look(&[TANK, 51], loose), Some(&look(&[TANK, 50])));
        assert_eq!(lead.own_look(&[JACKET, SHIRT], loose), Some(&look(&[SHIRT, JACKET])));
        assert_eq!(lead.own_look(&[JACKET], loose), None);
        assert_eq!(lead.own_look(&[], loose), None);
        lead.last = Some(look(&[]));
        assert_eq!(lead.own_look(&[], loose), Some(&look(&[])), "nothing on, and that is how it was wanted");
    }

    #[test]
    fn names_keep_their_labels() {
        let mut book = OutfitBook::default();
        assert_eq!(book.label_for("  Beach ~r~ Day "), Some(NAME_LABELS));
        assert_eq!(book.name_of(NAME_LABELS), Some("Beach r Day"));
        assert_eq!(book.label_for("Gwen"), Some(NAME_LABELS + 1));
        assert_eq!(book.label_for("Beach r Day"), Some(NAME_LABELS));
        assert_eq!(book.label_for(" ~ "), None);
        assert_eq!(tidy_name(&"x".repeat(60)).len(), 24);
        book.names.insert(key(NAME_LABELS + MOST_NAMES - 1), "last".to_owned());
        assert_eq!(book.label_for("one more"), None);
    }

    #[test]
    fn numbers_and_shown_names() {
        let taken = [(OUTFIT_LABEL, 0), (OUTFIT_LABEL, 2), (7, 1)];
        assert_eq!(free_number(&taken, OUTFIT_LABEL), 1);
        assert_eq!(free_number(&taken, 7), 0);
        assert_eq!(shown_name("Outfit", OUTFIT_LABEL, 0), "Outfit 1");
        assert_eq!(shown_name("Gwen", 7, 0), "Gwen");
        assert_eq!(shown_name("Gwen", 7, 1), "Gwen 2");
    }

    #[test]
    fn the_file_comes_back_and_a_broken_one_is_kept() {
        let dir = std::env::temp_dir().join(format!("outfits-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("outfits.json");
        let mut book = OutfitBook { show_all: true, ..Default::default() };
        book.layered.push(Layered { over: 0x65A5_57A0, under: 2, over_place: 3, under_place: 4 });
        book.of_mut(CharacterSlot::Jason).last = Some(look(&[]));
        book.label_for("Gwen");
        book.save(&path).unwrap();
        assert_eq!(OutfitBook::load(&path), book);
        fs::write(&path, "{ not json").unwrap();
        assert_eq!(OutfitBook::load(&path), OutfitBook::default());
        assert!(path.with_extension("json.broken").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
