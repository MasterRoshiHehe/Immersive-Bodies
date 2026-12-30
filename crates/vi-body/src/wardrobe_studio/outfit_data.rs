//! What the outfit menu reads from the game: the wardrobe's own list of clothes with its tabs and categories, the names
//! and colours, which clothes the lead owns, and the outfits in the save. Nothing here changes anything.
//!
//! Every read goes through `read_safe`, so a list that is not there or is being replaced gives less, not a crash.

use std::collections::{HashMap, HashSet};

use body_core::outfits::{self, Look, Piece};

use super::*;
use crate::hair_makeup::{item_def_slot_pub, way_to_wear};
use crate::wardrobe_naked::{self as clothes, FULL_NAKED_STRIP, WornPiece, is_mask_slot};

/// `*(this)`: the shops' lists. Roots `+0x10` (count `+0x18`), one after the other in 0x28 bytes each: hash `+0`,
/// pointers to the children `+8` (count `+0x10`). A node below has its hash `+0`, children `+0x18` (count `+0x20`) and
/// items `+0x28` (count `+0x30`, 0x18 bytes each, the item first).
const RVA_CATALOGS: usize = 0x0ABB_8E50;
/// `*(this)`: what the game knows about items. Names `+0x110`, count `+0x118`, 0x30 bytes each, sorted by item.
const RVA_ITEMS: usize = 0x0ABB_75A0;
/// `fn() -> CInventory*`, and how it starts.
const RVA_INVENTORY: usize = 0x02ED_E700;
const INVENTORY_ENTRY: [u8; 8] = [0x48, 0x8b, 0x05, 0x31, 0x87, 0xc7, 0x07, 0x48];
/// The outfits in the save: `*(this)` characters of 0x948 bytes, count `+8`.
const RVA_STORAGE: usize = 0x078A_BA10;
/// `fn(outfit) -> look`: count `+4`, pairs of item and style `+8`.
const RVA_LOOK_OF: usize = 0x0114_3140;

const LABEL_PRODUCT: u32 = 0x00DC_A6E6;
const LABEL_PRODUCT_LONG: u32 = 0x1E32_A1BB;
/// `LABEL_TYPE_LABEL`. For clothes it is the colour, for all else the name.
const LABEL_NAME: u32 = 0x7318_6832;

pub(super) const LUCIA: u32 = 0xD058_819F;
pub(super) const JASON: u32 = 0x072B_3FF4;

/// The group of the ten saved outfits. The menu lists them itself, from the save.
const NODE_SAVED: u32 = 0xC2C6_A68B;

/// The category of masks.
pub(super) const CAT_MASKS: u32 = 0x50F1_78C2;

/// The rows of saved outfits from the top, each with the wardrobe's item for it.
pub(super) const SAVED_SLOTS: [(u32, u32); 10] = [
    (0xE251_A9C6, 0x08BD_7232),
    (0xFD37_5F91, 0x1B50_1757),
    (0xFEFD_631D, 0x6989_33EC),
    (0x9C0B_9D3B, 0x5B4B_9771),
    (0x9DC7_A0B3, 0x4CD6_7A87),
    (0xB8A0_5664, 0x3EAF_DE3A),
    (0xCA63_79EA, 0xB20A_C4EE),
    (0x8802_74E1, 0xA518_AB0A),
    (0x563E_915A, 0x967E_0DD5),
    (0x6D89_BEDC, 0x4C28_756B),
];
/// The slots that the More Saved Outfits mod adds, after the ten.
const MORE_SLOTS: u32 = 0x5AFE_0000;
/// The wardrobe's rows of one outfit each: the slot, the wardrobe's item for it, and the name.
/// The group of ready-made outfits that come with the story.
pub(super) const STORY: u32 = 0x3481_0FFC;

pub(super) const ROW_SLOTS: [(u32, u32, &str); 5] = [
    (0x41E5_E6B6, 0x5A9A_00A4, "Workout Wear"),
    (0x44A7_2B72, 0x84E5_08BA, "Swimwear"),
    (0xE2C1_76D8, 0xE3C0_7CEB, "Bathrobe"),
    (0x89DB_5AEC, 0x7332_AB2E, "Underwear"),
    (0x1116_FCCB, 0x6575_0FB3, "Nightwear"),
];

/// `n` numbers or records in one read. `None` if they are not all there.
fn read_many<T: Copy>(at: usize, n: usize) -> Option<Vec<T>> {
    if n == 0 {
        return Some(Vec::new());
    }
    if !is_valid_ptr(at) || n > 0x2_0000 {
        return None;
    }
    let mut out = Vec::<T>::with_capacity(n);
    let (size, mut got) = (n * size_of::<T>(), 0usize);
    let ok = unsafe {
        ReadProcessMemory(GetCurrentProcess(), at as *const c_void, out.as_mut_ptr() as *mut c_void, size, &mut got)
    };
    if ok == 0 || got != size {
        return None;
    }
    unsafe { out.set_len(n) };
    Some(out)
}

#[derive(Debug, PartialEq)]
pub(super) struct Category {
    pub(super) node: u32,
    pub(super) tab: usize,
    pub(super) name: String,
    /// The groups in it that have clothes, each with the groups it is in: `Denim>Default`.
    pub(super) kinds: Vec<String>,
    /// It lists ready-made outfits, not clothes.
    pub(super) outfits: bool,
}

/// Between a group and the group inside it.
const INSIDE: &str = ">";

/// The wardrobe's list of clothes for one lead.
#[derive(Default)]
pub(super) struct Catalogue {
    /// The first one is always that of the outfits.
    pub(super) tabs: Vec<(u32, String)>,
    /// What the tab of the outfits lists beside its groups: ready-made outfits, and the items of [`ROW_SLOTS`].
    pub(super) front: Vec<u32>,
    pub(super) categories: Vec<Category>,
    /// Item to its category and kind (0: none), and all of them in the wardrobe's order.
    pub(super) place: HashMap<u32, (u16, u16)>,
    pub(super) order: Vec<u32>,
}

struct Node {
    hash: u32,
    children: Vec<usize>,
    items: Vec<u32>,
}

fn node(at: usize) -> Option<Node> {
    let hash = read_safe::<u32>(at)?;
    let list = |field: usize| Some((read_safe::<usize>(at + field)?, read_safe::<u16>(at + field + 8)? as usize));
    let (kids, n_kids) = list(0x18)?;
    let (items, n_items) = list(0x28)?;
    let children = read_many::<usize>(kids, n_kids)?;
    let items = read_many::<[u32; 6]>(items, n_items)?.iter().map(|r| r[0]).filter(|&i| i != 0).collect();
    Some(Node { hash, children, items })
}

/// What the wardrobe itself puts on a tab, for when its text is not loaded.
const KNOWN_NAMES: &[(u32, &str)] = &[
    (NODE_OUTFITS, "Outfits"),
    (NODE_TOPS, "Tops"),
    (0x9429_D50A, "Bottoms"),
    (NODE_ONE_PIECES, "One Pieces"),
    (0xBCBE_8C8A, "Footwear"),
    (NODE_ACCESSORIES, "Accessories"),
];

/// Where the names of tabs and groups come from.
struct Words<'a> {
    text: &'a dyn Fn(u32) -> Option<String>,
    /// What an item is called, without its colour.
    product: &'a dyn Fn(u32) -> Option<String>,
}

impl Words<'_> {
    /// A group without a text is called by the first thing in it.
    fn of(&self, n: &Node) -> String {
        (self.text)(n.hash)
            .or_else(|| KNOWN_NAMES.iter().find(|(h, _)| *h == n.hash).map(|(_, n)| (*n).to_owned()))
            .or_else(|| first_item(n, 0).and_then(self.product))
            .unwrap_or_else(|| "More".to_owned())
            .replace(INSIDE, " ")
    }
}

fn first_item(n: &Node, depth: u8) -> Option<u32> {
    let deeper = || n.children.iter().filter_map(|&c| node(c)).find_map(|c| first_item(&c, depth + 1));
    n.items.first().copied().or_else(|| if depth < 5 { deeper() } else { None })
}

/// A text of the game without its formatting.
fn plain(text: String) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for c in text.chars() {
        match c {
            '~' => inside = !inside,
            _ if !inside && !c.is_control() => out.push(c),
            _ => {}
        }
    }
    let out = if inside { text } else { out };
    let out = out.trim();
    (!out.is_empty()).then(|| out.to_owned())
}

pub(super) fn text(hash: u32) -> Option<String> {
    lookup_game_text(hash).and_then(plain)
}

impl Catalogue {
    pub(super) fn read(male: bool, names: Option<&Names>) -> Option<Self> {
        let all = read_safe::<usize>(base() + RVA_CATALOGS).filter(|&p| base() != 0 && is_valid_ptr(p))?;
        let product = |item: u32| names.and_then(|n| n.product(item, &text));
        Self::read_at(all, male, &Words { text: &text, product: &product })
    }

    /// `all`: the object with the roots.
    fn read_at(all: usize, male: bool, words: &Words) -> Option<Self> {
        let want = if male { CAT_WARDROBE_JASON } else { CAT_WARDROBE_LUCIA };
        let roots = read_many::<[u64; 5]>(read_safe::<usize>(all + 0x10)?, read_safe::<u16>(all + 0x18)? as usize)?;
        let root = roots.into_iter().find(|r| r[0] as u32 == want)?;
        let pages = read_many::<usize>(root[1] as usize, root[2] as u16 as usize)?;
        let wardrobe = pages.into_iter().find(|&c| read_safe::<u32>(c) == Some(NODE_WARDROBE)).and_then(node)?;
        let mut out = Self { tabs: vec![(NODE_OUTFITS, "Outfits".to_owned())], ..Self::default() };
        for tab in wardrobe.children.into_iter().filter_map(node) {
            // Our own tabs have no clothes.
            if tab.hash >> 16 == 0xBEBE {
                continue;
            }
            let name = words.of(&tab);
            let is_outfits = tab.hash == NODE_OUTFITS;
            let at = if is_outfits { 0 } else { out.tabs.len() };
            if is_outfits {
                out.tabs[0].1.clone_from(&name);
                out.front = tab.items;
            }
            let before = out.categories.len();
            for category in tab.children.into_iter().filter_map(node).filter(|c| c.hash >> 16 != 0xBEBE && c.hash != NODE_SAVED) {
                out.add(at, category, is_outfits, words);
            }
            if !is_outfits && out.categories.len() > before {
                out.tabs.push((tab.hash, name));
            }
        }
        (!out.order.is_empty()).then_some(out)
    }

    fn add(&mut self, tab: usize, from: Node, outfits: bool, words: &Words) {
        let at = self.categories.len() as u16;
        let mut category = Category { node: from.hash, tab, name: words.of(&from), kinds: Vec::new(), outfits };
        let before = self.order.len();
        // The groups in the wardrobe's order, each with the way to it.
        let mut open = vec![(from, String::new(), 0)];
        while let Some((n, way, depth)) = open.pop() {
            let kind = if way.is_empty() || n.items.is_empty() {
                0
            } else {
                let known = category.kinds.iter().position(|k| *k == way);
                known.unwrap_or_else(|| {
                    category.kinds.push(way.clone());
                    category.kinds.len() - 1
                }) as u16
                    + 1
            };
            for item in n.items {
                if self.place.insert(item, (at, kind)).is_none() {
                    self.order.push(item);
                }
            }
            if depth < 5 {
                let inside = |c: Node| {
                    let name = words.of(&c);
                    (c, if way.is_empty() { name } else { format!("{way}{INSIDE}{name}") }, depth + 1)
                };
                open.extend(n.children.into_iter().rev().filter_map(node).map(inside));
            }
        }
        if self.order.len() > before {
            self.categories.push(category);
        }
    }

    pub(super) fn category_of(&self, item: u32) -> Option<usize> {
        self.place.get(&item).map(|p| p.0 as usize)
    }

    pub(super) fn is_mask(&self, item: u32) -> bool {
        self.category_of(item).is_some_and(|c| self.categories[c].node == CAT_MASKS)
            || item_def_slot_pub(item).is_some_and(is_mask_slot)
    }
}

/// The names of items, in the game's table.
pub(super) struct Names {
    table: usize,
    count: usize,
}

impl Names {
    pub(super) fn open() -> Option<Self> {
        let items = read_safe::<usize>(base() + RVA_ITEMS).filter(|&p| base() != 0 && is_valid_ptr(p))?;
        Self::at(items)
    }

    fn at(items: usize) -> Option<Self> {
        let (table, count) = (read_safe::<usize>(items + 0x110)?, read_safe::<u16>(items + 0x118)? as usize);
        (is_valid_ptr(table) && count > 0).then_some(Self { table, count })
    }

    /// The texts of the product and its colour.
    fn labels(&self, item: u32) -> Option<[u32; 2]> {
        let (mut low, mut high) = (0, self.count);
        while low < high {
            let mid = (low + high) / 2;
            if read_safe::<u32>(self.table + mid * 0x30)? < item { low = mid + 1 } else { high = mid }
        }
        let entry = self.table + low * 0x30;
        if low >= self.count || read_safe::<u32>(entry)? != item {
            return None;
        }
        let n = (read_safe::<u16>(entry + 0x18)? as usize).min(16);
        let labels = read_many::<[u64; 3]>(read_safe::<usize>(entry + 0x10)?, n)?;
        let of = |kind: u32| {
            let l = labels.iter().find(|l| l[0] as u32 == kind && l[2] as u16 != 0)?;
            read_safe::<u32>(l[1] as usize).filter(|&h| h != 0)
        };
        let (product, name) = (of(LABEL_PRODUCT).or_else(|| of(LABEL_PRODUCT_LONG)), of(LABEL_NAME));
        match (product, name) {
            (Some(p), n) => Some([p, n.filter(|&n| n != p).unwrap_or(0)]),
            (None, Some(n)) => Some([n, 0]),
            _ => None,
        }
    }

    /// What it is, without its colour.
    pub(super) fn product(&self, item: u32, text: &impl Fn(u32) -> Option<String>) -> Option<String> {
        self.labels(item).and_then(|[product, _]| text(product))
    }

    pub(super) fn name(&self, item: u32, text: &impl Fn(u32) -> Option<String>) -> Option<String> {
        let [product, colour] = self.labels(item)?;
        match (text(product), text(colour)) {
            (Some(p), Some(c)) => Some(format!("{p}, {c}")),
            (one, other) => one.or(other),
        }
    }
}

/// Everything the lead owns. `None` if the game's list can't be read.
pub(super) fn owned() -> Option<HashSet<u32>> {
    let b = base();
    if b == 0 || read_safe::<[u8; 8]>(b + RVA_INVENTORY)? != INVENTORY_ENTRY {
        return None;
    }
    let inventory: extern "win64" fn() -> usize = unsafe { std::mem::transmute(b + RVA_INVENTORY) };
    owned_at(inventory())
}

fn owned_at(inventory: usize) -> Option<HashSet<u32>> {
    let list = read_safe::<usize>(inventory + 0x90)?;
    let items = read_many::<usize>(read_safe::<usize>(list + 8)?, read_safe::<u16>(list + 0x10)? as usize)?;
    let hash = |item: usize| read_safe::<u32>(read_safe::<usize>(item + 0x38)? + 8).filter(|&h| h != 0);
    Some(items.into_iter().filter_map(hash).collect())
}

/// Clothes, shoes, jewelry, bags and masks. Never the body, hair, make-up or tattoos.
pub(super) fn is_clothes(slot: u32) -> bool {
    FULL_NAKED_STRIP.contains(&slot) || is_mask_slot(slot) || more_slots().contains(&slot)
        // Put on by Immersive Showers, not by the menu, so it is never learned.
        || slot == crate::wardrobe_naked::TOWEL_SLOT
}

/// Slots that a piece the menu put on turned up in, beyond the known ones (user, 28 Dec 2026: towels preview, but do not
/// stay on). Until the game is closed.
static MORE_SLOTS_SEEN: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());

fn more_slots() -> std::sync::MutexGuard<'static, Vec<u32>> {
    MORE_SLOTS_SEEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// What was asked for is on in a slot not counted as clothing: count it, or it is taken for refused.
pub(super) fn learn_slot(slot: u32, item: u32) {
    if !is_clothes(slot) {
        more_slots().push(slot);
        tracing::info!("vi_body [outfits]: {item:08x} is worn in slot {slot:08x}, counted as clothing from now");
    }
}

pub(super) fn is_clothes_item(item: u32) -> bool {
    item_def_slot_pub(item).is_some_and(is_clothes)
}

/// The clothes of a ready-made outfit. `None` if the game has none under this name.
pub(super) fn kit_look(outfit: u32) -> Option<Look> {
    let mut out = Look::default();
    for (item, variant, _) in crate::hair_makeup::outfit_children(outfit)?.into_iter().filter(|(_, _, slot)| is_clothes(*slot)) {
        if !out.has(item) {
            out.0.push(Piece { item, variant: clothes::swatch(variant) });
        }
    }
    (!out.0.is_empty()).then_some(out)
}

/// What of the worn pieces are clothes.
pub(super) fn look_of(worn: &[WornPiece]) -> Look {
    let mut out = Look::default();
    for p in worn.iter().filter(|p| p.item != 0 && is_clothes(p.slot)) {
        if !out.has(p.item) {
            out.0.push(Piece { item: p.item, variant: clothes::swatch(p.variant) });
        }
    }
    out
}

/// An outfit in the save.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Saved {
    pub(super) slot: u32,
    pub(super) label: u32,
    pub(super) number: u32,
    /// `None`: nothing is saved here.
    pub(super) look: Option<Look>,
}

pub(super) const fn character_hash(slot: CharacterSlot) -> u32 {
    if slot.is_male() { JASON } else { LUCIA }
}

/// Every slot of the lead, as the game has them. The lists the game keeps for its own ends are in it too.
pub(super) fn saved(lead: CharacterSlot) -> Option<Vec<Saved>> {
    let b = base();
    if b == 0 {
        return None;
    }
    let table = [read_safe::<usize>(b + RVA_STORAGE)?, read_safe::<u16>(b + RVA_STORAGE + 8)? as usize];
    let look_of: extern "win64" fn(u32) -> usize = unsafe { std::mem::transmute(b + RVA_LOOK_OF) };
    let mut all = crate::live_preview::locked(b, || saved_at(table, character_hash(lead), |id| look_of(id), item_def_slot_pub))?;
    for p in all.iter_mut().filter_map(|s| s.look.as_mut()).flat_map(|l| &mut l.0) {
        p.variant = way_to_wear(p.item, p.variant);
    }
    Some(all)
}

fn saved_at(
    [table, count]: [usize; 2],
    who: u32,
    look_of: impl Fn(u32) -> usize,
    slot_of: impl Fn(u32) -> Option<u32>,
) -> Option<Vec<Saved>> {
    if count > 16 {
        return None;
    }
    let entry = (0..count).map(|i| table + i * 0x948).find(|&e| read_safe::<u32>(e) == Some(who))?;
    let cases = read_many::<[u32; 4]>(read_safe::<usize>(entry + 0x10)?, (read_safe::<u16>(entry + 0x18)? as usize).min(256))?;
    let look = |outfit: u32, label: u32| {
        if outfit as u16 == u16::MAX {
            return None;
        }
        let at = look_of(outfit);
        // With a name but without a piece it is an outfit all the same: nothing on.
        let n = read_safe::<u32>(at + 4).filter(|&n| n <= 256 && (n > 0 || label != 0))?;
        let pairs = read_many::<[u32; 2]>(read_safe::<usize>(at + 8)?, n as usize)?;
        let mut look = Look::default();
        for [item, variant] in pairs {
            if item != 0 && !look.has(item) && slot_of(item).is_some_and(is_clothes) {
                look.0.push(Piece { item, variant: clothes::swatch(variant) });
            }
        }
        Some(look)
    };
    Some(cases.into_iter().map(|[slot, outfit, label, number]| Saved { slot, label, number, look: look(outfit, label) }).collect())
}

/// The slots of saved outfits in the wardrobe's order, out of all that the lead has.
pub(super) fn outfit_rows(all: &[Saved]) -> Vec<&Saved> {
    let of = |slot: u32| all.iter().find(|s| s.slot == slot);
    let mut more: Vec<_> = all.iter().filter(|s| s.slot & 0xFFFF_0000 == MORE_SLOTS).collect();
    more.sort_by_key(|s| s.slot);
    SAVED_SLOTS.iter().filter_map(|(slot, _)| of(*slot)).chain(more).collect()
}

/// How the menu shows the name of a saved outfit.
pub(super) fn outfit_name(s: &Saved) -> String {
    let word = text(s.label).unwrap_or_else(|| "Outfit".to_owned());
    outfits::shown_name(&word, s.label, s.number)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// The game's lists, made by hand in this process.
    #[derive(Default)]
    pub(in super::super) struct Heap(Vec<Box<[u64]>>);

    impl Heap {
        pub(in super::super) fn put(&mut self, words: Vec<u64>) -> u64 {
            self.0.push(words.into_boxed_slice());
            self.0.last().unwrap().as_ptr() as u64
        }

        fn node(&mut self, hash: u32, children: Vec<u64>, items: &[u32]) -> u64 {
            let (nc, ni) = (children.len() as u64, items.len() as u64);
            let kids = self.put(children);
            let refs = self.put(items.iter().flat_map(|&i| [i as u64 | 0xD3B3_60C4 << 32, 0, 0]).collect());
            self.put(vec![hash as u64, 0, 0, kids, nc, refs, ni])
        }
    }

    pub(in super::super) const JACKETS: u32 = 0x9EC1_A181;
    const SHIRTS: u32 = 0x44FF_F8CC;

    const WORDS: Words = Words { text: &word, product: &|i| if i == 103 { word(10) } else { None } };

    pub(in super::super) fn word(h: u32) -> Option<String> {
        Some(
            match h {
                JACKETS => "Jackets",
                SHIRTS => "T-Shirts",
                CAT_MASKS => "Masks",
                STORY => "Story",
                20 => "Everyday Sets",
                1 => "Denim",
                2 => "Leather",
                10 => "Biker Jacket",
                11 => "Black",
                _ => return None,
            }
            .to_owned(),
        )
    }

    pub(in super::super) fn wardrobe(h: &mut Heap) -> Catalogue {
        let deep = h.node(77, vec![], &[103]);
        let denim = h.node(1, vec![deep], &[101, 102]);
        let leather = h.node(2, vec![], &[104]);
        let again = h.node(1, vec![], &[105]);
        let jackets = h.node(JACKETS, vec![denim, leather, again], &[100]);
        let shirts = h.node(SHIRTS, vec![], &[200, 201]);
        let empty = h.node(5, vec![], &[]);
        let tops = h.node(NODE_TOPS, vec![jackets, shirts, empty], &[]);
        let masks = h.node(CAT_MASKS, vec![], &[300]);
        let accessories = h.node(NODE_ACCESSORIES, vec![masks], &[]);
        let saved = h.node(NODE_SAVED, vec![], &[902]);
        let (sets, looks) = (h.node(20, vec![], &[911]), h.node(21, vec![], &[912, 913]));
        let story = h.node(STORY, vec![sets, looks], &[]);
        let outfits = h.node(NODE_OUTFITS, vec![saved, story], &[910, 0x84E5_08BA]);
        let ours = h.node(TXT_TAB_BODY, vec![], &[901]);
        let none = h.node(0x9429_D50A, vec![], &[]);
        let page = h.node(NODE_WARDROBE, vec![outfits, tops, none, accessories, ours], &[]);
        let pages = h.put(vec![page]);
        // Unlike the nodes below, the roots lie one after the other.
        let roots = h.put([[0x9D28_EA9C, 0, 0, 0, 0], [CAT_WARDROBE_LUCIA as u64, pages, 1 | 1 << 16, 0, 0]].concat());
        let all = h.put(vec![0, 0, roots, 2]);
        assert!(Catalogue::read_at(all as usize, true, &WORDS).is_none(), "Jason has no list here");
        Catalogue::read_at(all as usize, false, &WORDS).unwrap()
    }

    #[test]
    fn a_slot_that_the_menus_piece_turns_up_in_counts_as_clothing() {
        assert!(is_clothes(crate::wardrobe_naked::TOWEL_SLOT), "a towel she wears is listed under Wearing");
        const TOWEL_SLOT: u32 = 0x0000_7077;
        assert!(!is_clothes(TOWEL_SLOT));
        learn_slot(TOWEL_SLOT, 1);
        learn_slot(TOWEL_SLOT, 1);
        assert!(is_clothes(TOWEL_SLOT));
        assert_eq!(more_slots().iter().filter(|&&s| s == TOWEL_SLOT).count(), 1);
    }

    #[test]
    fn the_wardrobe_is_read_in_its_order() {
        let mut h = Heap::default();
        let c = wardrobe(&mut h);
        assert_eq!(c.tabs.iter().map(|t| t.1.as_str()).collect::<Vec<_>>(), ["Outfits", "Tops", "Accessories"]);
        let categories: Vec<_> = c.categories.iter().map(|c| (c.name.as_str(), c.tab, c.outfits)).collect();
        assert_eq!(categories, [("Story", 0, true), ("Jackets", 1, false), ("T-Shirts", 1, false), ("Masks", 2, false)]);
        assert_eq!(c.categories[0].kinds, ["Everyday Sets", "More"]);
        assert_eq!(c.categories[1].kinds, ["Denim", "Denim>Biker Jacket", "Leather"], "a group without a text has its first piece's");
        assert_eq!((c.front.as_slice(), c.order.as_slice()), (&[910, 0x84E5_08BA][..], &[911, 912, 913, 100, 101, 102, 103, 104, 105, 200, 201, 300][..]));
        assert_eq!((c.place[&100], c.place[&103], c.place[&104], c.place[&105]), ((1, 0), (1, 2), (1, 3), (1, 1)));
        assert_eq!((c.category_of(900), c.category_of(902)), (None, None));
        assert!(c.is_mask(300) && !c.is_mask(200));
    }

    #[test]
    fn a_list_that_is_gone_gives_nothing() {
        assert!(Catalogue::read_at(0x10, false, &WORDS).is_none());
        let mut h = Heap::default();
        let all = h.put(vec![0, 0, 0x7FFF_0000_0000, 3]);
        assert!(Catalogue::read_at(all as usize, false, &WORDS).is_none());
        assert_eq!(read_many::<u32>(0x7FFF_0000_0000, 4), None);
    }

    #[test]
    fn names_come_from_the_items_table() {
        let mut h = Heap::default();
        let (product, colour, lost) = (h.put(vec![10]), h.put(vec![11]), h.put(vec![999]));
        let both = h.put(vec![LABEL_NAME as u64, colour, 1, LABEL_PRODUCT_LONG as u64, product, 1]);
        let plain = h.put(vec![LABEL_NAME as u64, product, 1]);
        let unknown = h.put(vec![LABEL_NAME as u64, colour, 1, LABEL_PRODUCT as u64, lost, 1]);
        let entry = |item: u64, labels: u64, n: u64| vec![item, 0, labels, n, 0, 0];
        let table = h.put([entry(100, both, 2), entry(104, plain, 1), entry(200, unknown, 2)].concat());
        let mut items = vec![0; 0x24];
        (items[0x22], items[0x23]) = (table, 3);
        let items = h.put(items);
        let names = Names::at(items as usize).unwrap();
        assert_eq!(names.name(100, &word).as_deref(), Some("Biker Jacket, Black"));
        assert_eq!(names.name(104, &word).as_deref(), Some("Biker Jacket"));
        assert_eq!(names.name(200, &word).as_deref(), Some("Black"));
        assert_eq!((names.name(101, &word), names.name(999, &word)), (None, None));
    }

    #[test]
    fn owned_items_and_saved_outfits() {
        let mut h = Heap::default();
        let info = h.put(vec![0, 100]);
        let item = h.put([vec![0; 7], vec![info]].concat());
        let broken = h.put(vec![0; 8]);
        let items = h.put(vec![item, broken]);
        let list = h.put(vec![0, items, 2]);
        let inventory = h.put([vec![0; 18], vec![list]].concat());
        assert_eq!(owned_at(inventory as usize), Some(HashSet::from([100])));
        assert_eq!(owned_at(8), None);

        let pairs = h.put(vec![100 | 7 << 32, 500, 200]);
        let look = h.put(vec![3 << 32, pairs]) as usize;
        let bare = h.put(vec![0, 0]) as usize;
        let two = |a: u32, b: u32| a as u64 | (b as u64) << 32;
        let case = |slot: u32, outfit: u32, label: u32| vec![two(slot, outfit), two(label, 1)];
        let name = outfits::OUTFIT_LABEL;
        let cases = [
            case(0x5AFE_0002, u32::MAX, name),
            case(0xFD37_5F91, 9, name),
            case(0x3DB5_F65A, 9, name),
            case(0xE251_A9C6, 5, 0),
            case(0xFEFD_631D, 5, name),
        ]
        .concat();
        let cases = h.put(cases);
        let mut table = vec![0u64; 2 * 0x948 / 8];
        table[0] = JASON as u64;
        (table[0x129], table[0x129 + 2], table[0x129 + 3]) = (LUCIA as u64, cases, 5);
        let table = h.put(table) as usize;
        let slot_of = |item: u32| Some(if item == 500 { 1 } else { FULL_NAKED_STRIP[0] });
        let all = saved_at([table, 2], LUCIA, |o| if o == 9 { look } else { bare }, slot_of).unwrap();
        let rows = outfit_rows(&all);
        assert_eq!(rows.iter().map(|s| s.slot).collect::<Vec<_>>(), [0xE251_A9C6, 0xFD37_5F91, 0xFEFD_631D, 0x5AFE_0002]);
        assert_eq!((rows[0].look.clone(), rows[3].look.clone()), (None, None));
        assert_eq!(rows[2].look, Some(Look::default()), "saved with nothing on");
        let worn = rows[1].look.as_ref().unwrap();
        assert_eq!(worn.0, [Piece { item: 100, variant: 7 }, Piece { item: 200, variant: clothes::BASE_VARIANT }]);
        assert_eq!(rows[1].number, 1);
        assert!(saved_at([table, 2], 5, |_| 0, slot_of).is_none());
    }

    #[test]
    fn texts_lose_their_formatting() {
        assert_eq!(plain("~r~Red~s~ Hat ".to_owned()).as_deref(), Some("Red Hat"));
        assert_eq!(plain("5 ~ 6".to_owned()).as_deref(), Some("5 ~ 6"));
        assert_eq!(plain(" ".to_owned()), None);
    }
}
