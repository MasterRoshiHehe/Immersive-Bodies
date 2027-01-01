//! The outfit menu: takes the place of the wardrobe's own page. Clothes are layered freely, kind by kind, and saved into
//! the game's own outfit slots.
//!
//! `racemenu.luau` draws it like the race menu, over the same lines of text ([`super::race_menu`]). The game's page stays
//! open below: its stand-in shows the clothes, its camera frames them, and the trunk is reached through it
//! ([`super::outfit_trunk`]). `outfit_menu.luau` opens the menu and calls the game's functions that write into the save;
//! it is asked with a `job` line in the state and answers with `done`.
//!
//! What the player wants to wear is one list, [`Menu::want`]. Stand-in and player are dressed until they wear it. A piece
//! that the game does not leave on is given up, and the player is told. As in the game's wardrobe, what the player only
//! looks at ([`Menu::trial`]) is on the stand-in alone.

use crate::top_press::fit::Tune;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::PathBuf;

use body_core::outfits::{self, Look, OUTFIT_LABEL, OutfitBook, Piece};

use super::outfit_data::{self as data, CAT_MASKS, Catalogue, Names, ROW_SLOTS, SAVED_SLOTS, Saved};
use super::outfit_trunk::{self as trunk, End, Run};
use super::race_menu::{self, Slider, clean};
use super::*;
use crate::hair_makeup::{item_def_slot_pub, lookup_shop_meta_label, way_to_wear, ways_to_wear};
use crate::physics_presets::{self, BODY, Part, Values};
use crate::{breast_support, bridge, layers, underwear};
use crate::wardrobe_naked::{self as clothes, Step};

const SILENT_TICKS: u32 = 900;
const MOST_UNDO: usize = 60;
/// Browsing goes through many pieces. The player follows once it rests.
const REST_MS: u64 = 500;
/// The game works on a request for a moment, and a piece has to be loaded first.
const AGAIN_MS: u64 = 1_500;
const SOON_MS: u64 = 200;
const TRIES: u8 = 3;
const SAVE_MS: u64 = 6_000;
const JOB_MS: u64 = 4_000;
const SAVED_MS: u64 = 1_000;
const CLOSE_MS: u64 = 5_000;
const MOST_FOUND: usize = 80;
const NAMES_AHEAD: usize = 100;
const BARE_TRIES: u8 = 3;
const GONE_MS: u64 = 1_000;
/// The wardrobe's tabs come up just before or after the wardrobe counts as open.
const TABS_MS: u64 = 2_000;

/// The hood that Spider-Gwen's suit brings itself.
const OWN_HOOD: u32 = 0x65A5_57A0;
/// Add-on clothes that are made after a piece of the game and still have the name of its colour.
const NOT_THAT_COLOUR: [u32; 2] = [OWN_HOOD, 0xE578_C76E];

/// The breast sliders of a top, in the order and with the names of the body menu.
pub(super) const SHAPE: [(&str, &str, WardrobeRowKind); breast_support::SLIDERS.len()] = [
    (breast_support::SAG, "Breast Sag", WardrobeRowKind::BreastSag),
    ("gcbreasts", "Breasts", WardrobeRowKind::Morph("gcbreasts", "Breasts")),
    ("gcbreastheight", "Breast Height", WardrobeRowKind::Morph("gcbreastheight", "Breast Height")),
    ("gcbreastspacing", "Breast Space", WardrobeRowKind::Morph("gcbreastspacing", "Breast Space")),
    ("gccleavage", "Cleavage", WardrobeRowKind::Morph("gccleavage", "Cleavage")),
    ("gcplasticbreasts", "Breast Round", WardrobeRowKind::Morph("gcplasticbreasts", "Breast Round")),
    ("gcweightchest", "Chest Fullness", WardrobeRowKind::Morph("gcweightchest", "Chest Fullness")),
    ("gcmusclechest", "Chest Muscle", WardrobeRowKind::Morph("gcmusclechest", "Chest Muscle")),
    (breast_support::BONE, "Breast Bone", WardrobeRowKind::BreastBone),
    (breast_support::BOUNCE, "Breast Bounce", WardrobeRowKind::BreastBounce),
    (breast_support::SOFTNESS, "Breast Bounce Softness", WardrobeRowKind::BreastSoftness),
    (breast_support::SETTLING, "Breast Bounce Settling", WardrobeRowKind::BreastSettling),
    (breast_support::WEIGHT, "Breast Weight", WardrobeRowKind::BreastWeight),
    (breast_support::CLEAVAGE, "Cleavage Bounce", WardrobeRowKind::CleavageBounce),
    (breast_support::IN_TOP, "Bounce Inside Top", WardrobeRowKind::TopBounce),
    (breast_support::UP, "Breast Swing Up", WardrobeRowKind::BreastUp),
    (breast_support::DOWN, "Breast Swing Down", WardrobeRowKind::BreastDown),
    (breast_support::FORWARD, "Breast Swing Forward", WardrobeRowKind::BreastForward),
    (breast_support::BACK, "Breast Swing Back", WardrobeRowKind::BreastBack),
    (breast_support::LEFT_RIGHT, "Breast Swing Left/Right", WardrobeRowKind::BreastLeftRight),
];

/// The slider below a worn top that makes it smaller or bigger, by its place after those of [`SHAPE`].
const TOP_SIZE: usize = SHAPE.len();
/// After it, how a smaller size gets there (`breast_support::TUNES`).
const TUNE: usize = TOP_SIZE + 1;
const TUNE_NAMES: [&str; 4] = ["Neckline Drop", "Hem Rise", "Cup Narrowing", "Closeness"];
const LAST_SLIDER: usize = TUNE + TUNE_NAMES.len() - 1;
const BRIDGE: &str = "Straight Between Breasts";

static BOOK: Mutex<Option<OutfitBook>> = Mutex::new(None);

fn book_path() -> Option<PathBuf> {
    state::body_root().map(|r| r.join("outfits.json"))
}

fn with_book<T>(f: impl FnOnce(&mut OutfitBook) -> T) -> T {
    let mut b = BOOK.lock().unwrap_or_else(|e| e.into_inner());
    f(b.get_or_insert_default())
}

/// Writes the book, and tells the rest of the mod which looks are the player's own work.
fn keep_book() {
    let book = with_book(|b| {
        let own = |l: &outfits::LeadOutfits| l.last.iter().chain(l.saved.values().map(|s| &s.look)).flat_map(layers::pairs_in).collect::<Vec<_>>();
        let mut layered = [own(&b.lucia), own(&b.jason)].concat();
        // One that can't be looked up now, an add-on piece that is not loaded, is still layered.
        layered.extend(b.layered.iter().filter(|p| !layered.contains(p)).filter(|p| {
            let has = |l: &Look| l.has(p.over) && l.has(p.under);
            [&b.lucia, &b.jason].iter().any(|l| l.last.iter().any(has) || l.saved.values().any(|s| has(&s.look)))
        }).copied().collect::<Vec<_>>());
        layered.dedup();
        b.layered = layered;
        layers::keep(&b.layered);
        b.clone()
    });
    for lead in [CharacterSlot::Lucia, CharacterSlot::Jason] {
        underwear::set_own_looks(lead, book.of(lead).clone());
    }
    if let Some(Err(e)) = book_path().map(|p| book.save(&p)) {
        tracing::warn!("vi_body [outfits]: not saved: {e}");
    }
}

/// Script thread, every tick, with or without the menu: the typed names for the game's own lists, and the mask that
/// belongs to an outfit.
pub(super) fn tick_always(now: u64, in_wardrobe: bool) {
    static MASK: Mutex<MaskKeeper> = Mutex::new(MaskKeeper { next: 0, since: None, tries: 0 });
    let fresh = BOOK.lock().unwrap_or_else(|e| e.into_inner()).is_none();
    if fresh {
        let Some(path) = book_path() else { return };
        let book = OutfitBook::load(&path);
        for (label, name) in book.all_names() {
            set_typed_label(label, name);
        }
        for lead in [CharacterSlot::Lucia, CharacterSlot::Jason] {
            underwear::set_own_looks(lead, book.of(lead).clone());
        }
        layers::keep(&book.layered);
        tracing::info!(
            "vi_body [outfits]: {} names, {} and {} outfits known, {} layered pairs",
            book.names.len(),
            book.lucia.saved.len(),
            book.jason.saved.len(),
            book.layered.len()
        );
        *BOOK.lock().unwrap_or_else(|e| e.into_inner()) = Some(book);
    }
    let busy = in_wardrobe || active_shop_catalog() != 0 || super::race_menu::is_open() || clothes::is_naked_shown();
    if let Ok(mut m) = MASK.try_lock() {
        m.tick(busy, now);
    }
}

/// Puts an outfit's own mask on when another one comes from the wheel.
struct MaskKeeper {
    next: u64,
    /// The wrong mask and since when.
    since: Option<(u32, u64)>,
    tries: u8,
}

impl MaskKeeper {
    fn tick(&mut self, busy: bool, now: u64) {
        if busy {
            self.since = None;
            return;
        }
        if now < self.next || !state::is_enabled() {
            return;
        }
        self.next = now + 250;
        let Some(ped) = rva::local_player_ped() else { return };
        let Some(lead) = rva::identify_ped(ped).filter(|s| matches!(s, CharacterSlot::Lucia | CharacterSlot::Jason)) else { return };
        if with_book(|b| b.of(lead).saved.values().all(|s| s.mask.is_none())) {
            return;
        }
        let worn = clothes::worn_pieces(ped);
        let Some(steps) = with_book(|b| mask_steps(b.of(lead), &worn)) else {
            (self.since, self.tries) = (None, 0);
            return;
        };
        let wrong = steps[0].item;
        let (item, since) = *self.since.get_or_insert((wrong, now));
        if item != wrong {
            self.since = Some((wrong, now));
        } else if now.saturating_sub(since) >= 500 {
            // Half a second of rest first, then again after two, and after four tries it is the game's say for a while.
            self.tries += 1;
            self.next = now + if self.tries % 4 == 0 { 10_000 } else { 2_000 };
            let sent = clothes::apply_pieces_locked(ped, &steps);
            tracing::info!("vi_body [outfits]: mask {wrong:08x} becomes {:08x}, {sent:?}", steps[1].item);
        }
    }
}

/// The change from the mask worn now to the one of this outfit, if there is one and it is not on.
fn mask_steps(lead: &outfits::LeadOutfits, worn: &[clothes::WornPiece]) -> Option<[Step; 2]> {
    let on = worn.iter().find(|p| p.item != 0 && clothes::is_mask_slot(p.slot))?;
    if worn.iter().any(|p| p.item == OWN_HOOD) {
        return None;
    }
    let loose: HashSet<u32> = worn.iter().filter(|p| is_loose(p.item, p.slot)).map(|p| p.item).collect();
    let is_loose = |i: u32| loose.contains(&i) || item_def_slot_pub(i).is_some_and(|s| is_loose(i, s));
    let mask = lead.mask_for(&data::look_of(worn), is_loose)?;
    (mask.item != on.item).then_some([
        Step { item: on.item, variant: on.variant, add: false },
        Step { item: mask.item, variant: clothes::swatch(mask.variant), add: true },
    ])
}

/// What does not tell two outfits apart: masks, and what the game puts below clothes by itself.
fn is_loose(item: u32, slot: u32) -> bool {
    clothes::is_mask_slot(slot) || underwear::is_base_layer(item, slot)
}

fn is_games_own(item: u32) -> bool {
    item_def_slot_pub(item).is_some_and(|s| underwear::is_base_layer(item, s))
}

/// Whether someone who has `worn` on is dressed as wanted. Underwear that the game adds does not count.
fn is_dressed(worn: &Look, want: &Look, games_own: &impl Fn(u32) -> bool) -> bool {
    want.missing_in(worn).is_empty() && worn.0.iter().all(|p| want.has(p.item) || games_own(p.item))
}

/// Whether what is worn is this outfit, whatever hat or glasses go with it.
fn is_outfit(worn: &[clothes::WornPiece], want: &Look) -> bool {
    let all_on = want.0.iter().all(|p| worn.iter().any(|w| w.item == p.item));
    let is_other = |w: &clothes::WornPiece| clothes::is_garment_slot(w.slot) && !want.has(w.item) && !is_games_own(w.item);
    all_on && clothes::has_any_garment_piece(worn) && !want.0.is_empty() && !worn.iter().any(is_other)
}

/// Whether the lead wears one of the saved outfits: from the trunk, the wheel or the wardrobe.
pub(super) fn wears_saved(lead: CharacterSlot, worn: &[clothes::WornPiece]) -> bool {
    let all = data::saved(lead).unwrap_or_default();
    let of_rows = all.iter().filter(|s| ROW_SLOTS.iter().any(|(r, ..)| *r == s.slot));
    data::outfit_rows(&all).into_iter().chain(of_rows).filter_map(|s| s.look.as_ref()).any(|l| is_outfit(worn, l))
}

/// `stays`: what may be worn beside the wanted look.
fn dress_steps(worn: &Look, want: &Look, stays: &impl Fn(u32) -> bool) -> Vec<Step> {
    let off = worn.0.iter().filter(|p| !want.has(p.item) && !stays(p.item)).map(|p| Step { item: p.item, variant: p.variant, add: false });
    let on = want.missing_in(worn).into_iter().map(|p| Step { item: p.item, variant: clothes::swatch(p.variant), add: true });
    off.chain(on).collect()
}

/// One ped on its way to the wanted look.
#[derive(Default)]
struct Dresser {
    ped: usize,
    sent: u64,
    tries: u8,
    /// The same for underwear that has to go although the rest is right.
    bare_tries: u8,
    dressed: bool,
    given_up: bool,
}

impl Dresser {
    fn start_over(&mut self) {
        (self.tries, self.bare_tries, self.dressed, self.given_up) = (0, 0, false, false);
    }

    /// `Some` with what is on, once the game has shown that it will not be as wanted.
    /// `goes`: underwear that has to go when it is not wanted. The game may insist on it, which is no failure.
    fn tick(&mut self, ped: usize, want: &Look, goes: &impl Fn(u32) -> bool, now: u64) -> Option<Look> {
        if self.ped != ped {
            *self = Self { ped, ..Default::default() };
        }
        let worn = clothes::worn_pieces(ped);
        if worn.is_empty() {
            return None;
        }
        for p in worn.iter().filter(|p| p.item != 0 && want.has(p.item)) {
            data::learn_slot(p.slot, p.item);
        }
        let raw = worn;
        let worn = data::look_of(&raw);
        let stays = |i: u32| is_games_own(i) && !goes(i);
        if is_dressed(&worn, want, &is_games_own) {
            self.tries = 0;
            let steps = dress_steps(&worn, want, &stays);
            self.dressed = steps.is_empty() || self.bare_tries >= BARE_TRIES;
            let wait = if self.bare_tries == 0 { SOON_MS } else { AGAIN_MS };
            if !self.dressed && now.saturating_sub(self.sent) >= wait {
                (self.sent, self.bare_tries) = (now, self.bare_tries + 1);
                let sent = clothes::apply_pieces_locked(ped, &steps);
                let list: Vec<_> = steps.iter().map(|s| format!("{:08x}", s.item)).collect();
                tracing::info!("vi_body [outfits]: underwear off ped={ped:#x} [{}] {sent:?}", list.join(", "));
            }
            return None;
        }
        self.dressed = false;
        let wait = if self.tries == 0 { SOON_MS } else { AGAIN_MS };
        if self.given_up || now.saturating_sub(self.sent) < wait {
            return None;
        }
        if self.tries >= TRIES {
            self.given_up = true;
            let all: Vec<_> = raw.iter().map(|p| format!("{:08x}:{:08x}", p.slot, p.item)).collect();
            tracing::info!("vi_body [outfits]: not all of it goes on; on the ped: [{}]", all.join(", "));
            return Some(worn);
        }
        let steps = dress_steps(&worn, want, &stays);
        let sent = clothes::apply_pieces_locked(ped, &steps);
        (self.sent, self.tries) = (now, self.tries + 1);
        if self.tries > 1 || sent.is_err() {
            let list: Vec<_> = steps.iter().map(|s| format!("{}{:08x}", if s.add { '+' } else { '-' }, s.item)).collect();
            tracing::info!("vi_body [outfits]: try {} on ped={ped:#x} [{}] {sent:?}", self.tries, list.join(", "));
        }
        None
    }
}

/// Something for `outfit_menu.luau` to do with the game's save.
#[derive(Clone, Debug, PartialEq)]
enum Job {
    /// What the player wears goes into the slot, under this name.
    Save { slot: u32, label: u32, number: u32 },
    Name { slot: u32, label: u32, number: u32 },
    Clear { slot: u32 },
    /// This saved outfit is the one that is worn.
    Active { slot: u32 },
    /// What the player wears is no saved outfit.
    Current,
    /// These go into the wardrobe for nothing; `kit` is the ready-made outfit they make, or 0.
    Own { kit: u32, items: Vec<u32> },
}

impl Job {
    fn line(&self) -> String {
        match self {
            Self::Save { slot, label, number } => format!("save {slot:08x} {label:08x} {number}"),
            Self::Name { slot, label, number } => format!("name {slot:08x} {label:08x} {number}"),
            Self::Clear { slot } => format!("clear {slot:08x}"),
            Self::Active { slot } => format!("active {slot:08x}"),
            Self::Current => "current".to_owned(),
            Self::Own { kit, items } => format!("own {kit:08x} {}", items.iter().map(|i| format!("{i:08x}")).collect::<Vec<_>>().join(",")),
        }
    }
}

/// How the menu is left.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Leaving {
    /// The game's page closes with it.
    WithPage,
    /// The player goes on in the game's page.
    ToPage,
    /// The page is gone already.
    PageGone,
}

pub(super) struct Menu {
    lead: CharacterSlot,
    ped: usize,
    handle: u32,
    tab: usize,
    search: String,
    /// The page that is open below a tab: the saved outfits, or the breast sliders of a top.
    page: Option<Row>,
    list: Catalogue,
    /// The clothes of the ready-made outfits.
    kits: HashMap<u32, Look>,
    names: Option<Names>,
    /// What the lead can choose from, by category, in the wardrobe's order. The last one is what no category has.
    stock: Vec<Vec<u32>>,
    owned: HashSet<u32>,
    /// What the search found last, and for which words. Every piece there is takes a while to go through.
    hits: RefCell<Option<(String, Vec<(usize, u32)>)>>,
    /// How many names of the stock have been looked up ahead of a search.
    named: usize,
    titles: RefCell<HashMap<u32, String>>,
    /// How many bytes of the title are the model, for a piece whose title ends in its colour.
    models: RefCell<HashMap<u32, usize>>,
    saved: Vec<Saved>,
    saved_at: u64,
    start: Look,
    want: Look,
    /// The button "Clothes off": what was worn. It goes on again with the button or when the menu closes, and is
    /// forgotten when something else is put on.
    bared: Option<Look>,
    /// What the row that the player is on would look like, and everything that was looked at like that.
    trial: Option<Look>,
    tried: HashSet<u32>,
    /// The ready-made outfit that was put on last.
    kit: Option<u32>,
    /// Everything worn since the menu opened, so that it can go on again.
    seen: Vec<Piece>,
    /// Breast sliders of the tops when they were first shown.
    shapes: RefCell<HashMap<(u32, usize), f32>>,
    /// The open list of breast presets: the top, what it had before, and the names.
    presets: Option<(u32, breast_support::Entry, Vec<String>)>,
    /// The same of the physics presets, with her body's own physics for the butt.
    physics: Option<(Part, u32, breast_support::Entry, BodyPhysicsConfig, Vec<String>)>,
    /// Hide Underwear.
    hidden: bool,
    /// Underwear in the look that the game put there. It is no part of an outfit, and goes when underwear is hidden.
    games: HashSet<u32>,
    /// What of it went last, to put back.
    under: Vec<Piece>,
    undo: Vec<(String, Look)>,
    redo: Vec<(String, Look)>,
    changed_at: u64,
    stand_in: Dresser,
    player: Dresser,
    shown_id: Cell<(usize, Option<[u64; 2]>)>,
    /// The saved outfit that the look was taken from or saved to.
    from: Option<u32>,
    save: Option<(Job, u64)>,
    job: Option<(u32, Job, u64)>,
    trunk: Option<Run>,
    glance: Option<trunk::Glance>,
    /// The game's page was asked what is in the trunk.
    glanced: bool,
    in_trunk: HashMap<u32, bool>,
    leaving: Option<(Leaving, u64)>,
    told_game: bool,
    /// The game's page is no longer below the menu, or is the player's again.
    page_left: bool,
    /// Opened from the race menu, with no wardrobe.
    away: bool,
    /// The race menu follows when this one has closed.
    to_race: bool,
    finished: bool,
    silent: u32,
}

/// The number of the last job; a later menu goes on from it.
static JOBS: AtomicU32 = AtomicU32::new(0);
/// The player went on in the game's page. It is not covered again before it has closed.
static LEFT_TO_GAME: AtomicBool = AtomicBool::new(false);

/// One stay at the wardrobe.
struct Visit {
    since: u64,
    /// Since when it looks closed. It can do so for a moment while the player goes from page to page.
    gone: Option<u64>,
}

static VISIT: Mutex<Option<Visit>> = Mutex::new(None);

/// How long the wardrobe has been open, `None` if it is not. The time in `SESSION` is that of the first visit only.
fn visit(slot: &mut Option<Visit>, now: u64, in_wardrobe: bool) -> Option<u64> {
    if in_wardrobe {
        let v = slot.get_or_insert(Visit { since: now, gone: None });
        v.gone = None;
        return Some(now.saturating_sub(v.since));
    }
    if let Some(v) = slot
        && now.saturating_sub(*v.gone.get_or_insert(now)) >= GONE_MS
    {
        *slot = None;
    }
    None
}

/// Whether the wardrobe that has been open for `ms` showed its tabs. A shop that reads the wardrobe's list has none.
fn has_tabs(now: u64, ms: u64, tabs_at: u64) -> bool {
    tabs_at != 0 && tabs_at + TABS_MS >= now.saturating_sub(ms)
}

/// The wardrobe's page has been up for a moment and shows clothes, so the menu can go over it.
pub(super) fn can_open(now: u64, in_wardrobe: bool) -> bool {
    let open_for = {
        let mut slot = VISIT.lock().unwrap_or_else(|e| e.into_inner());
        let open_for = visit(&mut slot, now, in_wardrobe);
        if slot.is_none() {
            LEFT_TO_GAME.store(false, Ordering::Release);
        }
        open_for
    };
    let Some(ms) = open_for else { return false };
    if !(400..60_000).contains(&ms) {
        return false;
    }
    let off_our_tab = SESSION.try_lock().is_ok_and(|s| !s.on_body_tab);
    let stays = LEFT_TO_GAME.load(Ordering::Acquire);
    let list = LAST_CATALOG.load(Ordering::Acquire);
    let sends = trunk::can_send();
    let page = resolve_live_shop_root(0).is_some_and(|(_, r, _)| is_valid_ptr(r));
    let tabs = has_tabs(now, ms, WARDROBE_TABS_MS.load(Ordering::Acquire));
    let can = off_our_tab && !stays && is_wardrobe_catalog(list) && sends && page && tabs;
    // Once per game, to see from a log what kept the menu away.
    static TOLD: AtomicBool = AtomicBool::new(false);
    if !can && !stays && off_our_tab && ms > 3_000 && !TOLD.swap(true, Ordering::AcqRel) {
        tracing::warn!("vi_body [outfits]: the wardrobe is open but the menu cannot go over it: list {list:08x}, sends {sends}, page {page}, tabs {tabs}");
    }
    can
}

/// The categories that hold pieces for different places: a ring does not take the place of a necklace.
/// How much of a title is the model, if a colour follows.
fn model_of(title: &str, product: &str) -> Option<usize> {
    let product = race_menu::clean(product);
    title.strip_prefix(product.as_str()).filter(|colour| colour.starts_with(", ")).map(|_| product.len())
}

fn is_mixed(list: &Catalogue, category: usize) -> bool {
    list.tabs.get(list.categories[category].tab).is_some_and(|t| t.0 == NODE_ACCESSORIES)
}

/// Whether two pieces are of the same kind, so that one goes when the other comes.
fn same_kind(list: &Catalogue, a: u32, b: u32) -> bool {
    match (list.category_of(a), list.category_of(b)) {
        (Some(x), Some(y)) if x == y => !is_mixed(list, x) || item_def_slot_pub(a) == item_def_slot_pub(b),
        (Some(_), Some(_)) => false,
        // Clothes that no wardrobe lists, an add-on suit for one, are told apart by their place on the body.
        _ => item_def_slot_pub(a).is_some_and(|s| item_def_slot_pub(b) == Some(s)),
    }
}

impl Menu {
    /// `away`: from the race menu, with no wardrobe. There is no page below and no stand-in: the player shows everything.
    pub(super) fn open(in_wardrobe: bool, away: bool, now: u64) -> Result<Self, &'static str> {
        if away && (in_wardrobe || active_shop_catalog() != 0) {
            return Err("Leave the wardrobe or shop first.");
        }
        if !away && !in_wardrobe {
            return Err("Open the wardrobe first.");
        }
        if !state::is_enabled() {
            return Err("VI Body is switched off in the mod settings.");
        }
        let ped = rva::local_player_ped().filter(|&p| !rva::is_ped_dead_or_dying(p));
        let lead = ped.and_then(rva::identify_ped).filter(|s| matches!(s, CharacterSlot::Lucia | CharacterSlot::Jason));
        let (Some(ped), Some(lead)) = (ped, lead) else {
            return Err("Only for Lucia and Jason, once the game has loaded.");
        };
        let handle = crate::obody_target::target_local_player().map_or(0, |t| t.handle);
        let worn = clothes::worn_pieces(ped);
        if worn.is_empty() {
            return Err("What is worn could not be read. Try again.");
        }
        let names = Names::open();
        let list = Catalogue::read(lead.is_male(), names.as_ref()).unwrap_or_default();
        let of_outfits = list.order.iter().filter(|i| list.category_of(**i).is_some_and(|c| list.categories[c].outfits));
        let kits: HashMap<_, _> = of_outfits.chain(&list.front).filter_map(|&i| Some((i, data::kit_look(i)?))).collect();
        let owned = data::owned();
        let saved = data::saved(lead).unwrap_or_default();
        tracing::info!(
            "vi_body [outfits]: opened{} for {}, {} clothes and outfits in {} categories, {} outfits known, {:?} owned items, {} slots, stand-in {:?}",
            if away { " away from the wardrobe" } else { "" },
            lead.display_name(),
            list.order.len(),
            list.categories.len(),
            kits.len(),
            owned.as_ref().map(HashSet::len),
            saved.len(),
            clothes::wardrobe_preview_ped(),
        );
        if !away {
            trunk::cover(true);
        }
        let look = data::look_of(&worn);
        let mut menu = Self::new(lead, ped, handle, list, kits, names, owned, saved, look, now);
        (menu.away, menu.page_left) = (away, away);
        // To see from a log whether the names are found.
        let some: Vec<_> = menu.stock.iter().flatten().step_by(97).take(12).map(|&i| format!("{i:08x} {}", menu.title(i))).collect();
        tracing::info!("vi_body [outfits]: {} to choose from, like {}", menu.stock.iter().map(Vec::len).sum::<usize>(), some.join(" | "));
        let groups: Vec<_> = menu.list.categories.iter().enumerate().map(|(c, k)| format!("{} {}", k.name, menu.stock[c].len())).collect();
        tracing::info!("vi_body [outfits]: categories: {}", groups.join(", "));
        Ok(menu)
    }

    #[allow(clippy::too_many_arguments)]
    fn new(
        lead: CharacterSlot,
        ped: usize,
        handle: u32,
        list: Catalogue,
        kits: HashMap<u32, Look>,
        names: Option<Names>,
        owned: Option<HashSet<u32>>,
        saved: Vec<Saved>,
        look: Look,
        now: u64,
    ) -> Self {
        // Without the game's list the saved outfits still tell of some of it.
        let owned = owned.unwrap_or_else(|| saved.iter().filter_map(|s| s.look.as_ref()).flat_map(Look::items).collect());
        let (hidden, look_items) = (underwear::is_hidden(lead), look.items());
        let mut menu = Self {
            lead,
            ped,
            handle,
            tab: 0,
            search: String::new(),
            page: None,
            list,
            kits,
            names,
            stock: Vec::new(),
            owned,
            hits: RefCell::default(),
            named: 0,
            titles: RefCell::default(),
            models: RefCell::default(),
            saved,
            saved_at: now,
            start: look.clone(),
            seen: look.0.clone(),
            shapes: RefCell::default(),
            presets: None,
            physics: None,
            want: look,
            trial: None,
            tried: HashSet::new(),
            kit: None,
            hidden,
            games: if hidden { HashSet::new() } else { look_items.into_iter().filter(|&i| is_games_own(i)).collect() },
            under: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            changed_at: now,
            stand_in: Dresser::default(),
            player: Dresser::default(),
            shown_id: Cell::default(),
            from: None,
            bared: None,
            save: None,
            job: None,
            trunk: None,
            glance: None,
            glanced: false,
            in_trunk: HashMap::new(),
            leaving: None,
            told_game: false,
            page_left: false,
            away: false,
            to_race: false,
            finished: false,
            silent: 0,
        };
        menu.fill_stock();
        menu
    }

    /// What there is to choose from: what the lead owns and what was worn since the menu opened, or everything.
    fn fill_stock(&mut self) {
        let all = with_book(|b| b.show_all);
        let mut have = self.owned.clone();
        have.extend(self.start.items());
        have.extend(self.seen.iter().map(|p| p.item));
        have.extend(with_book(|b| b.of(self.lead).saved.values().filter_map(|s| s.mask.map(|m| m.item)).collect::<Vec<_>>()));
        let mut stock = vec![Vec::new(); self.list.categories.len() + 1];
        for &item in self.list.order.iter().filter(|i| all || have.contains(i) || self.has_kit(**i, &have)) {
            if let Some(c) = self.list.category_of(item) {
                stock[c].push(item);
            }
        }
        let mut rest: Vec<_> =
            have.into_iter().filter(|i| self.list.category_of(*i).is_none() && data::is_clothes_item(*i)).collect();
        rest.sort_unstable();
        *stock.last_mut().expect("one more than there are categories") = rest;
        self.stock = stock;
        self.hits.take();
        self.named = 0;
    }

    /// Whether every piece of this ready-made outfit is there.
    fn has_kit(&self, outfit: u32, have: &HashSet<u32>) -> bool {
        self.kits.get(&outfit).is_some_and(|l| l.0.iter().all(|p| have.contains(&p.item)))
    }

    /// The ready-made outfit that is worn as it is, unless that same look was put on as a saved outfit.
    fn worn_kit(&self) -> Option<u32> {
        self.kit.filter(|k| self.from_worn().is_none() && self.kits.get(k).is_some_and(|l| self.wears(l)))
    }

    /// The saved outfit that was put on or saved last, if it is still worn as it is.
    fn from_worn(&self) -> Option<u32> {
        self.from.filter(|f| self.outfit(*f).and_then(|s| s.look.as_ref()).is_some_and(|l| self.wears(l)))
    }

    /// The one saved outfit that is worn. Several can hold the same clothes, and all that are bare look alike: the one
    /// that was chosen counts, and without a choice the first that has clothes.
    fn worn_slot(&self) -> Option<u32> {
        if self.from_worn().is_some() || self.worn_kit().is_some() {
            return self.from_worn();
        }
        let has_clothes = |l: &Look| l.0.iter().any(|p| !is_games_own(p.item));
        let is_it = |s: &&Saved| s.look.as_ref().is_some_and(|l| has_clothes(l) && self.wears(l));
        let rows = ROW_SLOTS.iter().filter_map(|(slot, ..)| self.outfit(*slot));
        data::outfit_rows(&self.saved).into_iter().chain(rows).find(is_it).map(|s| s.slot)
    }

    /// Whether the wanted look is this one, whatever the game puts below it.
    fn wears(&self, look: &Look) -> bool {
        is_dressed(look, &self.want, &is_games_own) && is_dressed(&self.want, look, &is_games_own)
    }

    pub(super) fn is_leaving(&self) -> bool {
        self.leaving.is_some()
    }

    pub(super) fn goes_to_race(&self) -> bool {
        self.to_race
    }

    pub(super) fn is_away(&self) -> bool {
        self.away
    }

    pub(super) fn is_finished(&self) -> bool {
        self.finished
    }

    fn who(&self) -> &'static str {
        self.lead.display_name()
    }

    fn title(&self, item: u32) -> String {
        if let Some(t) = self.titles.borrow().get(&item) {
            return t.clone();
        }
        let found = self
            .names
            .as_ref()
            .and_then(|n| if NOT_THAT_COLOUR.contains(&item) { n.product(item, &data::text) } else { n.name(item, &data::text) })
            .or_else(|| lookup_shop_meta_label(item))
            .or_else(|| data::text(item));
        let title = found.unwrap_or_else(|| {
            let kind = self.list.category_of(item);
            let place = kind.and_then(|c| self.stock[c].iter().position(|&i| i == item));
            match (kind, place) {
                (Some(c), Some(n)) => format!("{} {}", self.list.categories[c].name, n + 1),
                _ => format!("Piece {:04X}", item >> 16),
            }
        });
        let product = self.names.as_ref().and_then(|n| n.product(item, &data::text));
        if let Some(n) = product.and_then(|p| model_of(&title, &p)) {
            self.models.borrow_mut().insert(item, n);
        }
        self.titles.borrow_mut().insert(item, title.clone());
        title
    }

    fn outfit(&self, slot: u32) -> Option<&Saved> {
        self.saved.iter().find(|s| s.slot == slot)
    }

    fn outfit_title(&self, slot: u32) -> String {
        if let Some((.., name)) = ROW_SLOTS.iter().find(|(s, ..)| *s == slot) {
            return (*name).to_owned();
        }
        self.outfit(slot).map_or_else(|| "Outfit".to_owned(), data::outfit_name)
    }

    /// Looks up a few names every tick, so that a search through everything does not make the game wait.
    fn name_ahead(&mut self) {
        let next: Vec<_> = self.stock.iter().flatten().copied().skip(self.named).take(NAMES_AHEAD).collect();
        self.named += next.len();
        for item in next {
            let _ = self.title(item);
        }
    }

    /// Changes the look so that it can be undone.
    fn change(&mut self, name: String, now: u64, f: impl FnOnce(&mut Look)) {
        let before = self.want.clone();
        f(&mut self.want);
        if self.want == before {
            return;
        }
        // Put on while undressed: undo goes back to the clothes, not to none.
        let before = self.bared.clone().unwrap_or(before);
        self.can_undo(name, before);
        self.changed(now);
    }

    fn can_undo(&mut self, name: String, before: Look) {
        if self.undo.len() >= MOST_UNDO {
            self.undo.remove(0);
        }
        self.undo.push((name, before));
        self.redo.clear();
    }

    /// Clothes off or on again, to see her body. No step to undo: the same button does that.
    fn undress(&mut self, now: u64) {
        let put_on = self.bared.take();
        if put_on.is_none() && !self.has_clothes() {
            return;
        }
        let worn = std::mem::replace(&mut self.want, put_on.clone().unwrap_or_default());
        self.changed(now);
        self.bared = put_on.is_none().then_some(worn);
    }

    fn has_clothes(&self) -> bool {
        self.want.0.iter().any(|p| !is_games_own(p.item))
    }

    fn changed(&mut self, now: u64) {
        self.bared = self.bared.take().filter(|_| !self.has_clothes());
        if self.hidden {
            self.want.0.retain(|p| !self.games.contains(&p.item));
        }
        let mut is_new = false;
        for p in &self.want.0 {
            match self.seen.iter_mut().find(|s| s.item == p.item) {
                Some(s) => *s = *p,
                None => {
                    self.seen.push(*p);
                    is_new |= !self.stock.iter().any(|s| s.contains(&p.item));
                }
            }
        }
        // A saved outfit can hold what is not owned. While it is worn it has its place in the lists.
        if is_new {
            self.fill_stock();
        }
        layers::learn(&self.want);
        self.changed_at = now;
        self.trial = None;
        self.stand_in.start_over();
        self.player.start_over();
        self.tell_underwear(self.own_part());
    }

    /// Until it is saved or the menu closes: what is shown now is the player's own work.
    fn tell_underwear(&self, look: Look) {
        let mut looks = with_book(|b| b.of(self.lead).clone());
        looks.last = Some(look);
        underwear::set_own_looks(self.lead, looks);
    }

    /// Shows a look on the stand-in, or again what is worn.
    fn try_on(&mut self, look: Option<Look>) {
        let look = look.filter(|l| *l != self.want);
        if look == self.trial {
            return;
        }
        self.tried.extend(look.iter().flat_map(Look::items));
        self.tell_underwear(look.clone().unwrap_or_else(|| self.own_part()));
        self.trial = look;
        self.stand_in.start_over();
        if self.away {
            self.player.start_over();
        }
    }

    /// What the row, or the line `n` of its list, looks like when it is worn.
    fn look_of_row(&self, row: Row, n: usize) -> Option<Look> {
        let outfit = |look: &Look, own: Option<&Look>| {
            let games = if self.hidden { self.games_in(look, own) } else { HashSet::new() };
            look.without(|i| games.contains(&i))
        };
        match row {
            Row::Category(c) => {
                let item = *self.stock.get(c)?.get(n.checked_sub(1)?)?;
                self.look_of_row(if self.is_outfits(c) { Row::Kit(item) } else { Row::Wear(item) }, 0)
            }
            Row::Wear(item) => Some(self.look_with(item, false)),
            Row::Kit(kit) => Some(outfit(self.kits.get(&kit)?, None)),
            Row::Outfit(slot) => {
                let own = with_book(|b| b.of(self.lead).of_slot(slot).map(|s| s.look.clone()));
                Some(outfit(self.outfit(slot)?.look.as_ref()?, own.as_ref()))
            }
            _ => None,
        }
    }

    fn is_outfits(&self, category: usize) -> bool {
        self.list.categories.get(category).is_some_and(|c| c.outfits)
    }

    /// The look without the game's underwear.
    fn own_part(&self) -> Look {
        self.want.without(|i| self.games.contains(&i))
    }

    /// The switch was turned: the game's underwear leaves the look, or comes back to it.
    fn hide_underwear(&mut self, hidden: bool, now: u64) {
        self.hidden = hidden;
        if hidden {
            self.under = self.want.0.iter().filter(|p| self.games.contains(&p.item)).copied().collect();
        } else {
            let mut back = std::mem::take(&mut self.under);
            if back.is_empty() {
                back = underwear::taken_off(self.lead).iter().map(|p| Piece { item: p.item, variant: p.variant }).collect();
            }
            for p in back {
                let slot = item_def_slot_pub(p.item);
                if !self.want.0.iter().any(|w| w.item == p.item || (slot.is_some() && item_def_slot_pub(w.item) == slot)) {
                    self.games.insert(p.item);
                    self.want.0.insert(0, p);
                }
            }
        }
        self.changed(now);
    }

    /// The game's own underwear in an outfit. `own`: the player's part of it, if that is known.
    fn games_in(&self, look: &Look, own: Option<&Look>) -> HashSet<u32> {
        let all = look.items();
        let is_games = |item: u32| match own.filter(|l| !l.0.is_empty()) {
            Some(l) => !l.has(item),
            None => !self.hidden || underwear::is_known_forced(self.lead, item, &all),
        };
        all.iter().copied().filter(|&i| is_games_own(i) && is_games(i)).collect()
    }

    fn wear_outfit(&mut self, name: String, mut look: Look, own: Option<&Look>, now: u64) {
        look.0.iter_mut().for_each(|p| p.variant = way_to_wear(p.item, p.variant));
        let games = self.games_in(&look, own);
        self.games.retain(|i| !look.has(*i));
        self.games.extend(games);
        self.change(name, now, |w| *w = look);
    }

    fn wear_kit(&mut self, kit: u32, now: u64) -> Option<()> {
        let look = self.kits.get(&kit)?.clone();
        self.wear_outfit(self.title(kit), look, None, now);
        (self.kit, self.from) = (Some(kit), None);
        Some(())
    }

    /// The wanted look with this piece, in the place of what is of its kind and of what the game takes off for it. As a
    /// layer it takes nothing's place.
    fn look_with(&self, item: u32, as_layer: bool) -> Look {
        let known = self.seen.iter().find(|p| p.item == item).map(|p| way_to_wear(item, p.variant));
        let variant = known.or_else(|| ways_to_wear(item).first().copied()).unwrap_or(clothes::BASE_VARIANT);
        let new = Piece { item, variant };
        let mut look = self.want.clone();
        let goes: Vec<u32> = match as_layer {
            true => Vec::new(),
            false => look.0.iter().filter(|p| same_kind(&self.list, p.item, item) || layers::takes_off(new, **p)).map(|p| p.item).collect(),
        };
        look.put_on(new, |i| goes.contains(&i));
        look
    }

    fn put_on(&mut self, item: u32, as_layer: bool, now: u64) {
        let look = self.look_with(item, as_layer);
        let goes: Vec<_> = self.want.0.iter().filter(|p| !look.has(p.item)).map(|p| format!("{:08x}", p.item)).collect();
        if as_layer || !goes.is_empty() {
            let how = if as_layer { " as a layer" } else { "" };
            tracing::info!("vi_body [outfits]: {item:08x} goes on{how}, off for it [{}]", goes.join(", "));
        }
        self.games.remove(&item);
        self.change(self.title(item), now, |w| *w = look);
    }

    /// A piece that is on comes off, and the other way round.
    fn turn(&mut self, item: u32, now: u64) {
        if self.want.has(item) {
            self.change(self.title(item), now, |w| w.take_off(item));
        } else {
            self.put_on(item, false, now);
        }
    }

    /// The pieces of a category that are worn, the last one put on first.
    fn worn_of(&self, category: usize) -> Vec<u32> {
        if self.is_outfits(category) {
            return self.worn_kit().filter(|&k| self.list.category_of(k) == Some(category)).into_iter().collect();
        }
        let of = |i: u32| self.list.category_of(i).unwrap_or(self.list.categories.len());
        self.want.0.iter().rev().map(|p| p.item).filter(|&i| of(i) == category).collect()
    }

    fn take_off_all(&mut self, category: usize, now: u64) {
        let gone = self.worn_of(category);
        self.change(self.category_name(category), now, |w| gone.iter().for_each(|&i| w.take_off(i)));
    }

    /// Wears the line `n` of a category's list, or takes that piece off.
    fn wear_line(&mut self, category: usize, n: usize, now: u64) -> Option<()> {
        let item = *self.stock.get(category)?.get(n.checked_sub(1)?)?;
        if self.is_outfits(category) {
            return self.wear_kit(item, now);
        }
        self.turn(item, now);
        Some(())
    }

    fn category_name(&self, category: usize) -> String {
        self.list.categories.get(category).map_or_else(|| "Other Clothes".to_owned(), |c| c.name.clone())
    }

    /// The wardrobe's own tabs, in its order, and after them what it does not have.
    fn tabs(&self) -> Vec<String> {
        let mut all: Vec<_> = self.list.tabs.iter().map(|t| t.1.clone()).collect();
        if all.is_empty() {
            all.push("Outfits".to_owned());
        }
        if self.stock.last().is_some_and(|s| !s.is_empty()) {
            all.push("Other".to_owned());
        }
        all.push("Wearing".to_owned());
        all
    }

    /// The tab of a category; the one after the last is for what the wardrobe has nowhere.
    fn tab_of(&self, category: usize) -> usize {
        self.list.categories.get(category).map_or(self.list.tabs.len().max(1), |c| c.tab)
    }

    /// The masks to choose from for an outfit.
    fn masks(&self) -> Vec<u32> {
        self.stock.iter().flatten().copied().filter(|&i| self.list.is_mask(i)).collect()
    }

    /// Runs one command. The answer is a line for the player.
    pub(super) fn run(&mut self, verb: &str, a: &str, b: &str, c: &str, list: &mut Option<String>, now: u64) -> Option<String> {
        match verb {
            "active" => {
                let slot = u32::from_str_radix(a, 16).ok()?;
                let is_it = self.outfit(slot).and_then(|s| s.look.as_ref()).is_some_and(|l| is_dressed(l, &self.start, &is_games_own));
                if self.from.is_none() && is_it {
                    self.from = Some(slot);
                }
                return None;
            }
            "done" => return self.job_done(a, b, now),
            "racemenu" if !self.is_leaving() => {
                tracing::info!("vi_body [outfits]: on to the race menu");
                self.to_race = true;
                self.leave(Leaving::WithPage, now);
                return None;
            }
            _ if self.is_leaving() => return None,
            _ => {}
        }
        let row = Row::from_id(a);
        match (verb, row) {
            ("tab", _) => {
                self.tab = a.parse::<usize>().unwrap_or(0).min(self.tabs().len() - 1);
                self.search.clear();
                self.page = None;
                self.try_on(None);
            }
            ("page", Some(Row::Saved | Row::Trunk | Row::Bought | Row::Games)) => {
                self.try_on(None);
                (self.tab, self.page) = (0, row);
                self.search.clear();
                if matches!(row, Some(Row::Saved | Row::Trunk)) {
                    self.look_into_trunk(now);
                }
            }
            ("page", Some(Row::Shape(item))) if self.shaped(item).is_some() => {
                self.try_on(None);
                (self.tab, self.page) = (self.tabs().len() - 1, row);
                self.search.clear();
            }
            ("move", Some(row)) => self.move_row(row, b.parse().ok()?)?,
            ("try", row) => self.try_on(row.and_then(|r| self.look_of_row(r, b.parse().unwrap_or(0)))),
            ("find", _) => {
                self.search = a.trim().to_lowercase();
                self.try_on(None);
            }
            ("undo", _) => {
                let (name, look) = self.undo.pop()?;
                self.redo.push((name.clone(), std::mem::replace(&mut self.want, look)));
                self.changed(now);
                return Some(format!("Undone: {name}"));
            }
            ("redo", _) => {
                let (name, look) = self.redo.pop()?;
                self.undo.push((name.clone(), std::mem::replace(&mut self.want, look)));
                self.changed(now);
                return Some(format!("Done again: {name}"));
            }
            ("list", Some(row)) => {
                if let Row::Preset(item) = row {
                    self.presets = Some((item, breast_support::entry_of(&self.shaped(item)?), breast_support::presets()));
                }
                if let Row::Physics(part, item) = row {
                    self.physics_of(part, item)?;
                    let before = self.shaped(item).map(|p| breast_support::entry_of(&p)).unwrap_or_default();
                    self.physics = Some((part, item, before, jiggle::config(), physics_presets::names(part)));
                }
                *list = Some(self.write_list(row));
            }
            // The first line is what the top had when the list was opened, the one after the presets her body's own sliders.
            ("pick", Some(Row::Preset(item))) => {
                let (_, before, names) = self.presets.as_ref().filter(|p| p.0 == item && self.shaped(item).is_some())?;
                match b.parse::<usize>().ok()?.checked_sub(1) {
                    None => breast_support::put_back(item, before.clone()),
                    Some(n) if n == names.len() => breast_support::clear(item),
                    Some(n) => breast_support::wear_preset(item, names.get(n)?),
                }
            }
            ("pick", Some(Row::Physics(part, item))) => {
                let (_, _, before, body, names) = self.physics.as_ref().filter(|p| (p.0, p.1) == (part, item))?;
                self.physics_of(part, item)?;
                match (b.parse::<usize>().ok()?.checked_sub(1), part) {
                    (None, Part::Breasts) => breast_support::put_back(item, before.clone()),
                    (None, Part::Butt) => state::set_body_physics(part.put(&part.of(*body), jiggle::config())),
                    (Some(n), _) => {
                        let name = names.get(n)?;
                        let values = physics_presets::values(part, name)?;
                        match part {
                            Part::Breasts => breast_support::set_all(&self.shaped(item)?, &values),
                            Part::Butt => state::set_body_physics(part.put(&values, jiggle::config())),
                        }
                        physics_presets::chosen(part, item, name);
                    }
                }
            }
            ("act", Some(Row::Physics(part, item))) => {
                let names = &self.physics.as_ref().filter(|p| (p.0, p.1) == (part, item))?.4;
                return changed_name(b, names, |old, new| physics_presets::rename(part, old, new), "What has it stays as it is.");
            }
            ("act", Some(Row::SavePhysics(part, item))) => {
                let name = outfits::tidy_name(b);
                return Some(match physics_presets::save(part, item, &name, &self.physics_of(part, item)?, false) {
                    Ok(()) => format!("Saved: {name}. RaceMenu has it too."),
                    Err(why) => why.to_owned(),
                });
            }
            ("act", Some(Row::PhysicsOver(part, item))) => {
                let now = self.physics_of(part, item)?;
                let (name, _) = physics_presets::preset_of(part, item, &now)?;
                let done = physics_presets::save(part, item, &name, &now, true);
                return Some(done.map_or_else(str::to_owned, |()| format!("Saved: {name}. What has it already stays as it is.")));
            }
            ("act", Some(Row::Preset(item))) => return self.change_preset(item, b),
            ("act", Some(Row::SavePreset(item))) => {
                let name = outfits::tidy_name(b);
                if name.is_empty() {
                    return Some("Nothing saved: it needs a name.".to_owned());
                }
                return Some(match breast_support::save_preset(&self.shaped(item)?, &name, false) {
                    Ok(()) => format!("Saved: {name}. Every top has it under {PRESET}."),
                    Err(why) => why.to_owned(),
                });
            }
            ("act", Some(Row::SaveOver(item))) => {
                let piece = self.shaped(item)?;
                let (name, _) = breast_support::preset_of(&piece)?;
                let done = breast_support::save_preset(&piece, &name, true);
                return Some(done.map_or_else(str::to_owned, |()| format!("Saved: {name}. Tops that have it already stay as they are.")));
            }
            ("wear", Some(Row::Category(c))) => self.wear_line(c, b.parse().ok()?, now)?,
            ("act", Some(Row::Kit(kit))) => self.wear_kit(kit, now)?,
            ("own", Some(row @ (Row::Wear(_) | Row::Kit(_)))) => {
                if self.job.is_some() {
                    return Some("One moment, the last one is not done yet.".to_owned());
                }
                let (kit, items) = match row {
                    Row::Wear(item) => (0, vec![item]),
                    Row::Kit(kit) => (kit, self.kits.get(&kit)?.items()),
                    _ => return None,
                };
                self.start_job(Job::Own { kit, items }, now);
                return None;
            }
            ("pick", Some(Row::Mask(slot))) => return self.choose_mask(slot, b.parse().ok()?),
            ("reset", Some(Row::Category(c))) => self.take_off_all(c, now),
            ("step" | "act", Some(Row::Wear(item))) => self.turn(item, now),
            ("reset", Some(Row::Wear(item))) => self.change(self.title(item), now, |w| w.take_off(item)),
            ("step", Some(Row::Style(item))) => {
                let styles = ways_to_wear(item);
                let is = self.want.0.iter().find(|p| p.item == item)?.variant;
                let at = styles.iter().position(|v| clothes::swatch(*v) == clothes::swatch(is)).unwrap_or(0);
                let to = (at + if b.starts_with('-') { styles.len() - 1 } else { 1 }) % styles.len().max(1);
                let variant = *styles.get(to)?;
                self.change(format!("Style of {}", self.title(item)), now, |w| w.put_on(Piece { item, variant }, |_| false));
            }
            ("step", Some(Row::Slider(item, k))) => {
                let (piece, s) = (self.shaped(item)?, self.slider(item, k)?);
                let step = s.steps[c.parse().unwrap_or(1).min(2)];
                let dir = if b.starts_with('-') { -1.0 } else { 1.0 };
                self.shape(&piece, k, ((s.value + dir * step) / step).round() * step);
            }
            ("set", Some(Row::Slider(item, k))) => {
                let to: f32 = b.parse().ok().filter(|v: &f32| v.is_finite())?;
                self.shape(&self.shaped(item)?, k, to);
            }
            ("reset", Some(Row::Slider(item, TOP_SIZE))) => breast_support::set_top_size(&self.shaped(item)?, None),
            ("reset", Some(Row::Slider(item, k))) if k >= TUNE => breast_support::set_tune(&self.shaped(item)?, k - TUNE, None),
            ("reset", Some(Row::Slider(item, k))) => breast_support::set(&self.shaped(item)?, SHAPE[k].0, None),
            ("step", Some(Row::Bridge(item))) => {
                let (piece, is) = (self.shaped(item)?, bridged(item)?);
                breast_support::set_bridge(&piece, Some(!is));
            }
            ("reset", Some(Row::Bridge(item))) => breast_support::set_bridge(&self.shaped(item)?, None),
            ("act", Some(Row::HerOwn(item))) => breast_support::clear(item),
            ("layer", Some(Row::Wear(item))) if !self.want.has(item) && !self.list.category_of(item).is_some_and(|c| self.is_outfits(c)) => {
                self.put_on(item, true, now);
                return Some(format!("{} is on as a layer.", self.title(item)));
            }
            ("step", Some(Row::Act(Act::ShowAll))) => {
                let all = with_book(|b| {
                    b.show_all = !b.show_all;
                    b.show_all
                });
                keep_book();
                // A piece without a name is called by its place in the list.
                self.titles.take();
                self.models.take();
                self.fill_stock();
                self.tab = self.tab.min(self.tabs().len() - 1);
                tracing::info!("vi_body [outfits]: all clothing {all}, {} to choose from", self.stock.iter().map(Vec::len).sum::<usize>());
            }
            ("step", Some(Row::Act(Act::HideUnderwear))) => {
                underwear::toggle(self.lead);
                self.hide_underwear(!self.hidden, now);
            }
            ("act", Some(Row::Act(act))) => return self.act(act, b.trim(), now),
            ("act", Some(Row::Outfit(slot))) => return self.act_on(slot, b.trim(), now),
            _ => {}
        }
        None
    }

    /// `<line of the list> <delete or name:New Name>`
    fn change_preset(&mut self, item: u32, what: &str) -> Option<String> {
        let (_, _, names) = self.presets.as_ref().filter(|p| p.0 == item)?;
        changed_name(what, names, breast_support::rename_preset, "Tops that have it stay as they are.")
    }

    fn act(&mut self, act: Act, name: &str, now: u64) -> Option<String> {
        match act {
            Act::New => {
                if self.is_busy() {
                    return Some("One moment, the last one is not done yet.".to_owned());
                }
                let free = data::outfit_rows(&self.saved).into_iter().find(|s| s.look.is_none()).map(|s| s.slot);
                let Some(slot) = free else {
                    return Some("Every slot is full. Save over an outfit, or delete one.".to_owned());
                };
                let label = self.label_for(name)?;
                let number = self.free_number(label, slot);
                self.save = Some((Job::Save { slot, label, number }, now));
                None
            }
            Act::Undress => {
                self.undress(now);
                None
            }
            Act::Bare => {
                let name = "Take Everything Off".to_owned();
                if let Some(worn) = self.bared.take() {
                    self.can_undo(name, worn); // they are off already, now for good
                } else {
                    self.change(name, now, |w| w.0.clear());
                }
                None
            }
            Act::Back => {
                let start = self.start.clone();
                self.change("Back to How It Was".to_owned(), now, |w| *w = start);
                None
            }
            Act::Game if self.away => Some("There is no wardrobe here.".to_owned()),
            Act::Game => {
                self.leave(Leaving::ToPage, now);
                None
            }
            Act::ShowAll | Act::HideUnderwear => None,
        }
    }

    /// The label of a name. Without one it is the game's own "Outfit" with a number.
    fn label_for(&self, name: &str) -> Option<u32> {
        if outfits::tidy_name(name).is_empty() {
            return Some(OUTFIT_LABEL);
        }
        let label = with_book(|b| b.label_for(name)).unwrap_or(OUTFIT_LABEL);
        if let Some(text) = with_book(|b| b.name_of(label).map(str::to_owned)) {
            set_typed_label(label, &text);
        }
        keep_book();
        Some(label)
    }

    fn free_number(&self, label: u32, slot: u32) -> u32 {
        let taken: Vec<_> =
            self.saved.iter().filter(|s| s.slot != slot && s.look.is_some()).map(|s| (s.label, s.number)).collect();
        outfits::free_number(&taken, label)
    }

    /// The game's page is in use, and its stand-in with it.
    fn is_at_page(&self) -> bool {
        self.trunk.is_some() || self.glance.is_some()
    }

    fn is_busy(&self) -> bool {
        self.save.is_some() || self.job.is_some() || self.trunk.is_some()
    }

    fn act_on(&mut self, slot: u32, what: &str, now: u64) -> Option<String> {
        let one = self.outfit(slot)?.clone();
        let is_row = ROW_SLOTS.iter().any(|(s, ..)| *s == slot);
        let title = self.outfit_title(slot);
        if what == "wear" {
            let look = one.look?;
            let own = with_book(|b| b.of(self.lead).of_slot(slot).map(|s| s.look.clone()));
            self.wear_outfit(title, look, own.as_ref(), now);
            self.from = Some(slot);
            return None;
        }
        // To save or to rename does not need the page, so that need not wait for the look into the trunk.
        if self.is_busy() || (what == "trunk" && self.is_at_page()) {
            return Some("One moment, the last one is not done yet.".to_owned());
        }
        if what == "save" {
            self.save = Some((Job::Save { slot, label: one.label, number: one.number }, now));
        } else if let Some(name) = what.strip_prefix("new:").filter(|_| !is_row) {
            let label = self.label_for(name)?;
            let number = self.free_number(label, slot);
            self.save = Some((Job::Save { slot, label, number }, now));
        } else if is_row {
            return None;
        } else if let Some(name) = what.strip_prefix("name:") {
            let label = self.label_for(name)?;
            let number = self.free_number(label, slot);
            self.start_job(Job::Name { slot, label, number }, now);
        } else if what == "delete" {
            self.start_job(Job::Clear { slot }, now);
        } else if what == "trunk" && self.away {
            return Some("The trunk can only be filled at a wardrobe.".to_owned());
        } else if what == "trunk" {
            let look = one.look?;
            self.try_on(None);
            self.trunk = Some(Run::new(slot, look, self.page_outfits(), now));
        }
        None
    }

    fn choose_mask(&mut self, slot: u32, to: usize) -> Option<String> {
        let look = self.outfit(slot)?.look.clone()?;
        let mask = if to == 0 { None } else { Some(*self.masks().get(to - 1)?) };
        let title = self.outfit_title(slot);
        let lead = self.lead;
        let all = look.items();
        let look = look.without(|i| is_games_own(i) && underwear::is_known_forced(lead, i, &all));
        with_book(|b| {
            let s = b.of_mut(lead).of_slot_mut(slot);
            if s.look.0.is_empty() || !is_dressed(&look, &s.look, &is_games_own) {
                s.look = look;
            }
            s.mask = mask.map(|item| Piece { item, variant: ways_to_wear(item).first().copied().unwrap_or(0) });
        });
        keep_book();
        Some(match mask {
            Some(m) => format!("{title} goes with {}. Put any mask on, and it is this one.", self.title(m)),
            None => format!("{title} goes with whichever mask you put on."),
        })
    }

    fn start_job(&mut self, job: Job, now: u64) {
        let id = JOBS.fetch_add(1, Ordering::AcqRel) + 1;
        tracing::info!("vi_body [outfits]: job {id}: {}", job.line());
        self.job = Some((id, job, now));
    }

    /// The script's answer: `<id>` and `1` or `0 why`.
    fn job_done(&mut self, id: &str, answer: &str, now: u64) -> Option<String> {
        let (_, job, _) = self.job.take_if(|(n, ..)| id.parse() == Ok(*n))?;
        tracing::info!("vi_body [outfits]: {} answered {answer}", job.line());
        self.saved_at = 0;
        let lead = self.lead;
        if !answer.starts_with('1') {
            let why = answer.trim_start_matches('0').trim();
            return (!self.is_leaving()).then(|| format!("That did not work: {}", if why.is_empty() { "the game refused" } else { why }));
        }
        match job {
            Job::Own { kit, items } => {
                self.owned.extend(items.into_iter().chain((kit != 0).then_some(kit)));
                self.fill_stock();
                Some("Added to her wardrobe.".to_owned())
            }
            Job::Save { slot, label, number } => {
                let (look, own) = (self.want.clone(), self.own_part());
                with_book(|b| b.of_mut(lead).of_slot_mut(slot).look = own);
                keep_book();
                self.from = Some(slot);
                self.told_game = true;
                self.start = look.clone();
                if let Some(s) = self.saved.iter_mut().find(|s| s.slot == slot) {
                    (s.label, s.number, s.look) = (label, number, Some(look));
                }
                Some(format!("Saved: {}.", self.outfit_title(slot)))
            }
            Job::Name { slot, label, number } => {
                if let Some(s) = self.saved.iter_mut().find(|s| s.slot == slot) {
                    (s.label, s.number) = (label, number);
                }
                Some(format!("It is {} now.", self.outfit_title(slot)))
            }
            Job::Clear { slot } => {
                let title = self.outfit_title(slot);
                with_book(|b| b.of_mut(lead).forget(slot));
                keep_book();
                if let Some(s) = self.saved.iter_mut().find(|s| s.slot == slot) {
                    s.look = None;
                }
                self.in_trunk.remove(&slot);
                self.from = self.from.filter(|f| *f != slot);
                Some(format!("Deleted: {title}."))
            }
            Job::Active { .. } | Job::Current => {
                let _ = now;
                self.told_game = true;
                None
            }
        }
    }

    fn leave(&mut self, how: Leaving, now: u64) {
        if self.leaving.is_none() {
            self.try_on(None);
            if self.bared.is_some() {
                self.undress(now);
            }
            tracing::info!("vi_body [outfits]: leaving {how:?}, wearing {:08x?}", self.want.items());
            self.leaving = Some((how, now));
            if how == Leaving::ToPage {
                LEFT_TO_GAME.store(true, Ordering::Release);
            }
        }
    }

    /// The player closes the menu. `discard`: with what was worn before.
    pub(super) fn close(&mut self, discard: bool, now: u64) {
        self.to_race = false;
        if discard && !self.is_leaving() {
            self.save = None;
            self.want = self.start.clone();
            self.bared = None;
            self.changed(now);
        }
        self.leave(Leaving::WithPage, now);
    }

    /// Every tick. The answer is something to tell the player.
    pub(super) fn tick(&mut self, in_wardrobe: bool, heard: bool, now: u64) -> Option<String> {
        self.silent = if heard { 0 } else { self.silent + 1 };
        if !self.page_left {
            trunk::cover(true);
        }
        let gone = rva::local_player_ped() != Some(self.ped) || !rva::is_ped_handle_live(self.ped, self.handle);
        if gone || rva::is_ped_dead_or_dying(self.ped) {
            tracing::info!("vi_body [outfits]: closed, the character changed or is down");
            self.finish();
            return None;
        }
        if self.leaving.is_none() {
            let is_over = if self.away {
                in_wardrobe || active_shop_catalog() != 0 || self.silent > SILENT_TICKS
            } else {
                !in_wardrobe
            };
            if is_over {
                self.leave(Leaving::PageGone, now);
            } else if self.silent > SILENT_TICKS {
                self.leave(Leaving::ToPage, now);
            }
        }
        if now.saturating_sub(self.saved_at) >= SAVED_MS && self.job.is_none() {
            self.saved_at = now;
            if let Some(s) = data::saved(self.lead) {
                self.saved = s;
            }
        }
        self.name_ahead();
        let mut said = self.tick_trunk(now);
        said = self.tick_glance(now).or(said);
        said = self.tick_dress(now).or(said);
        said = self.tick_save(now).or(said);
        self.tick_leave(in_wardrobe, now);
        said
    }

    /// The saved outfits as the game's page lists them: slot, the wardrobe's item, name.
    fn page_outfits(&self) -> Vec<trunk::Wanted> {
        let item = |slot: u32| SAVED_SLOTS.iter().find(|(s, _)| *s == slot).map(|(_, i)| *i);
        let rows = data::outfit_rows(&self.saved).into_iter().filter(|s| s.look.is_some());
        rows.map(|s| (s.slot, item(s.slot), s.label)).collect()
    }

    /// Asks the game's page, once, which saved outfits are in the trunk. If that fails, the next time a page is opened again.
    fn look_into_trunk(&mut self, now: u64) {
        if self.glanced || self.away || self.is_busy() || self.is_at_page() || self.is_leaving() {
            return;
        }
        let wanted = self.page_outfits();
        if !wanted.is_empty() {
            (self.glanced, self.glance) = (true, Some(trunk::Glance::new(wanted, now)));
        }
    }

    fn tick_glance(&mut self, now: u64) -> Option<String> {
        let mut glance = self.glance.take()?;
        let Some(known) = glance.tick(&trunk::Live(|_: &Look| false), now) else {
            self.glance = Some(glance);
            return None;
        };
        self.stand_in.start_over();
        self.glanced = known.is_some();
        match known {
            Some(known) => self.in_trunk.extend(known),
            None => return Some("The wardrobe did not say what is in the trunk.".to_owned()),
        }
        None
    }

    fn tick_trunk(&mut self, now: u64) -> Option<String> {
        let mut run = self.trunk.take()?;
        let stand_in = clothes::wardrobe_preview_ped();
        let page = trunk::Live(|look: &Look| {
            stand_in.is_some_and(|p| is_dressed(&data::look_of(&clothes::worn_pieces(p)), look, &is_games_own))
        });
        let Some(end) = run.tick(&page, now) else {
            self.trunk = Some(run);
            return None;
        };
        tracing::info!("vi_body [trunk]: {:08x} ended: {end:?}", run.slot);
        self.stand_in.start_over();
        let title = self.outfit_title(run.slot);
        Some(match end {
            End::Done(Some(is_in)) => {
                self.in_trunk.insert(run.slot, is_in);
                if is_in { format!("{title} is in the trunk.") } else { format!("{title} is no longer in the trunk.") }
            }
            End::Done(None) => {
                self.glanced = false; // the list may be old now
                format!("The game did not say whether {title} went in or out. Open In the Trunk to see.")
            }
            End::Full => format!("The trunk is full, it holds {} outfits. Take one out first: Outfits, In the Trunk.", trunk::ROOM),
            End::Failed(why) => format!("Nothing changed in the trunk: {why}."),
        })
    }

    fn tick_dress(&mut self, now: u64) -> Option<String> {
        let hurry = self.save.is_some() || self.is_leaving();
        if self.away && hurry {
            self.try_on(None); // what is only looked at is on the player
        }
        let mut refused = None;
        let (hidden, seen, tried) = (self.hidden, &self.seen, &self.tried);
        let goes = |i: u32| hidden || tried.contains(&i) || seen.iter().any(|p| p.item == i);
        if self.away {
            let is_trial = self.trial.is_some();
            let look = self.trial.as_ref().unwrap_or(&self.want);
            refused = self.player.tick(self.ped, look, &goes, now).filter(|_| !is_trial);
            return self.accept(&refused?, now);
        }
        // The page dresses its stand-in itself while the trunk is filled.
        let stand_in = clothes::wardrobe_preview_ped();
        if let Some(ped) = stand_in.filter(|_| !self.is_at_page()) {
            let look = self.trial.as_ref().unwrap_or(&self.want);
            // What cannot be shown on trial is no news: the player hears of it when it is chosen.
            refused = self.stand_in.tick(ped, look, &goes, now).filter(|_| self.trial.is_none());
        }
        if hurry || now.saturating_sub(self.changed_at) >= REST_MS {
            let worn = self.player.tick(self.ped, &self.want, &goes, now);
            if stand_in.is_none() || self.is_leaving() {
                refused = refused.or(worn);
            }
        }
        self.accept(&refused?, now)
    }

    /// Takes the game's word for what goes together.
    fn accept(&mut self, worn: &Look, now: u64) -> Option<String> {
        let lost = self.want.missing_in(worn);
        let kept: Vec<_> = worn.0.iter().filter(|p| !self.want.has(p.item) && !is_games_own(p.item)).copied().collect();
        let names = |list: &[Piece]| list.iter().map(|p| self.title(p.item)).collect::<Vec<_>>().join(", ");
        let mut said = Vec::new();
        let wrong_style: Vec<_> = lost.iter().filter(|p| worn.has(p.item)).copied().collect();
        let off: Vec<_> = lost.iter().filter(|p| !worn.has(p.item)).copied().collect();
        if !off.is_empty() {
        let (unknown, off): (Vec<Piece>, Vec<Piece>) = off.into_iter().partition(|p| clothes::was_refused(p.item));
            if !unknown.is_empty() {
                said.push(format!("The game did not load {} this time. Restart the game to wear it.", names(&unknown)));
            }
            if !off.is_empty() {
                said.push(format!("The game does not put {} on with the rest.", names(&off)));
            }
        }
        if !wrong_style.is_empty() {
            said.push(format!("This style of {} does not show.", names(&wrong_style)));
        }
        if !kept.is_empty() {
            said.push(format!("The game keeps {} on.", names(&kept)));
        }
        tracing::warn!("vi_body [outfits]: the game wears {:08x?} for {:08x?}", worn.items(), self.want.items());
        for p in &lost {
            match worn.0.iter().find(|w| w.item == p.item) {
                Some(w) => self.want.put_on(*w, |_| false),
                None => self.want.take_off(p.item),
            }
        }
        self.want.0.extend(kept);
        self.changed(now);
        (!said.is_empty()).then(|| said.join(" "))
    }

    fn tick_save(&mut self, now: u64) -> Option<String> {
        if let Some((_, _, since)) = self.job
            && now.saturating_sub(since) > JOB_MS
        {
            self.job = None;
            return (!self.is_leaving()).then(|| "The game was not asked: is outfit_menu.luau in the scripts folder?".to_owned());
        }
        let (_, since) = self.save.as_ref()?;
        if self.player.dressed {
            let (job, _) = self.save.take()?;
            self.start_job(job, now);
        } else if now.saturating_sub(*since) > SAVE_MS {
            self.save = None;
            return Some("Not saved: the game did not put everything on.".to_owned());
        }
        None
    }

    fn tick_leave(&mut self, in_wardrobe: bool, now: u64) {
        let Some((how, since)) = self.leaving else { return };
        let late = now.saturating_sub(since) > CLOSE_MS + SAVE_MS;
        if !late && (self.is_at_page() || self.save.is_some() || self.job.is_some()) {
            return;
        }
        if how == Leaving::WithPage && in_wardrobe && !self.away {
            trunk::close_page(now);
        }
        self.page_left = true;
        trunk::cover(false);
        if !late && !self.player.dressed && !self.player.given_up {
            return;
        }
        let is_changed = !self.want.is_same(&self.start);
        if is_changed && !late && !self.told_game {
            self.told_game = true;
            let (lead, look) = (self.lead, self.own_part());
            let off: Vec<_> = self.seen.iter().map(|p| p.item).filter(|i| !self.want.has(*i) && !self.games.contains(i)).collect();
            underwear::give_up(lead, &off);
            with_book(|b| b.of_mut(lead).last = Some(look));
            keep_book();
            let is_it = |s: &&Saved| s.look.as_ref().is_some_and(|l| is_dressed(l, &self.want, &is_games_own));
            let from = self.from.and_then(|f| self.outfit(f)).filter(is_it);
            let slot = from.or_else(|| data::outfit_rows(&self.saved).into_iter().find(is_it)).map(|s| s.slot);
            self.start_job(slot.map_or(Job::Current, |slot| Job::Active { slot }), now);
            return;
        }
        self.finish();
    }

    fn finish(&mut self) {
        trunk::cover(false);
        self.finished = true;
        // Only what went into the book stays the player's own look.
        underwear::set_own_looks(self.lead, with_book(|b| b.of(self.lead).clone()));
    }

    fn write_list(&self, row: Row) -> String {
        let mut out = String::new();
        let is_clothes = matches!(row, Row::Category(c) if !self.is_outfits(c));
        let mut put = |at: usize, key: String, kinds: &[String], first: Option<&str>, items: &[u32], kind: &dyn Fn(u32) -> u16| {
            let _ = writeln!(out, "{}\t{at}\t{key}\t{}", row.id(), kinds.iter().map(|k| clean(k).replace('|', " ")).collect::<Vec<_>>().join("|"));
            if let Some(first) = first {
                let _ = writeln!(out, "0\t{first}");
            }
            for (n, &item) in items.iter().enumerate() {
                let title = clean(&self.title(item));
                let _ = write!(out, "{}\t{title}\t{}\t{item:08x}", n + 1, kind(item));
                // The menu can sort clothes by model.
                if is_clothes {
                    let _ = write!(out, "\t{}", self.models.borrow().get(&item).copied().unwrap_or(title.len()));
                }
                out.push('\n');
            }
        };
        match row {
            Row::Category(c) => {
                let Some(items) = self.stock.get(c) else { return String::new() };
                let at = self.worn_of(c).first().and_then(|w| items.iter().position(|i| i == w)).map_or(0, |i| i + 1);
                let of = self.list.categories.get(c);
                let kinds = of.map_or(&[][..], |c| &c.kinds);
                let key = format!("{}.Clothes{:08X}", self.who(), of.map_or(0, |c| c.node));
                put(at, key, kinds, None, items, &|i| self.list.place.get(&i).map_or(0, |p| p.1));
            }
            Row::Mask(slot) => {
                let masks = self.masks();
                let is = with_book(|b| b.of(self.lead).of_slot(slot).and_then(|s| s.mask));
                let at = is.and_then(|m| masks.iter().position(|i| *i == m.item)).map_or(0, |i| i + 1);
                put(at, format!("{}.Clothes{:08X}", self.who(), CAT_MASKS), &[], Some("Whichever I Put On"), &masks, &|_| 0);
            }
            Row::Physics(part, item) => {
                let (Some((.., names)), Some(now)) = (&self.physics, self.physics_of(part, item)) else { return String::new() };
                return race_menu::physics_list(&row.id(), part, item, &now, names);
            }
            Row::Preset(item) => {
                let Some((_, _, names)) = &self.presets else { return String::new() };
                let piece = self.shaped(item);
                let is = piece.as_ref().and_then(breast_support::preset_of).filter(|(_, is_same)| *is_same);
                let body = names.len() + 1;
                let at = match is.and_then(|(name, _)| names.iter().position(|n| *n == name)) {
                    Some(i) => i + 1,
                    None if piece.is_some_and(|p| breast_support::is_her_body(&p)) => body,
                    None => 0,
                };
                let _ = writeln!(out, "{}\t{at}\tLucia.BreastPresets\t\n0\tAs It Is Now\n{body}\t{AS_BODY}", row.id());
                for (n, name) in names.iter().enumerate() {
                    let _ = writeln!(out, "{}\t{}", n + 1, clean(name));
                }
            }
            _ => {}
        }
        out
    }

    /// The lines of the state after `open` and `notice`.
    pub(super) fn write_state(&self, out: &mut String) {
        let mut put = |key: &str, value: &str| {
            let _ = writeln!(out, "{key}\t{}", clean(value));
        };
        put("mode", "outfit");
        if let Some((id, job, _)) = &self.job {
            put("job", &format!("{id} {}", job.line()));
        }
        // On the way to the race menu the pages stay on the screen.
        if self.is_leaving() && !self.to_race {
            return;
        }
        put("lead", self.who());
        put("away", if self.away { "1" } else { "" });
        put("undo", self.undo.last().map_or("", |(n, _)| n));
        put("redo", self.redo.last().map_or("", |(n, _)| n));
        put("tabs", &self.tabs().iter().map(|t| t.replace('|', " ")).collect::<Vec<_>>().join("|"));
        put("tab", &self.tab.to_string());
        put("find", &self.search);
        put("page", match self.open_page() {
            Some(Row::Saved) => SAVED_OUTFITS,
            Some(Row::Trunk) => TRUNK_OUTFITS,
            Some(Row::Bought) => BOUGHT_OUTFITS,
            Some(Row::Games) => GAMES_OUTFITS,
            Some(_) => BREAST_SHAPE,
            None => "",
        });
        put("order", if matches!(self.open_page(), Some(Row::Saved | Row::Bought | Row::Games)) { "1" } else { "" });
        let worn = self.want.0.iter().map(|p| p.item).chain(self.worn_kit());
        put("worn", &worn.map(|i| format!("{i:08x}")).collect::<Vec<_>>().join(" "));
        let styled = self.want.0.iter().filter(|p| ways_to_wear(p.item).len() > 1);
        put("styled", &styled.map(|p| format!("{:08x}", p.item)).collect::<Vec<_>>().join(" "));
        put("all", if with_book(|b| b.show_all) { "1" } else { "0" });
        let shaped = self.want.0.iter().filter(|p| self.shaped(p.item).is_some());
        put("shaped", &shaped.map(|p| format!("{:08x}", p.item)).collect::<Vec<_>>().join(" "));
        put("hidden", if self.hidden { "1" } else { "0" });
        put("changed", if self.want.is_same(&self.start) { "0" } else { "1" });
        let busy = if self.trunk.is_some() {
            "Asking the wardrobe about the trunk"
        } else if self.save.is_some() || self.job.is_some() {
            "Saving"
        } else if self.glance.is_some() {
            "Looking into the trunk"
        } else {
            ""
        };
        put("busy", busy);
        // As RaceMenu has it: empty where the button has nothing to do.
        put("bare", if self.bared.is_some() { "ON" } else if self.has_clothes() { "OFF" } else { "" });
        for r in self.rows() {
            let _ = write!(
                out,
                "r\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                r.row.id(),
                r.tab,
                clean(&r.heading),
                clean(&r.name),
                clean(&r.value),
                r.kind,
                r.flags
            );
            if let Some(n) = r.number {
                n.iter().for_each(|v| _ = write!(out, "\t{v:.5}"));
                if !r.ends.is_empty() {
                    let _ = write!(out, "\t{}", r.ends);
                }
            }
            out.push('\n');
        }
    }

    fn rows(&self) -> Vec<Line> {
        let mut out = Vec::new();
        if !self.search.is_empty() {
            self.found(&mut out);
            return out;
        }
        match self.open_page() {
            Some(Row::Shape(item)) => {
                self.shape_rows(&mut out, item);
                return out;
            }
            Some(page) => {
                match page {
                    Row::Bought => self.bought_rows(&mut out),
                    Row::Games => self.games_rows(&mut out),
                    // No order of its own: outfits come and go here.
                    Row::Trunk => {
                        self.trunk_rows(&mut out);
                        return out;
                    }
                    _ => self.saved_rows(&mut out),
                }
                self.put_in_order(page, &mut out);
                return out;
            }
            None => {}
        }
        let tabs = self.tabs();
        match self.tab {
            0 => self.outfit_rows(&mut out, &tabs[0]),
            t if t + 1 == tabs.len() => self.worn_rows(&mut out, t),
            t => out.extend((0..self.stock.len()).filter(|&c| self.tab_of(c) == t).filter_map(|c| self.category_row(c, &tabs[t]))),
        }
        out
    }

    /// `None` if there is nothing in it to choose from: the wardrobe leaves such a row out too.
    fn category_row(&self, c: usize, heading: &str) -> Option<Line> {
        if self.stock[c].is_empty() {
            return None;
        }
        let worn = self.worn_of(c);
        let value = match worn.as_slice() {
            [] => String::new(),
            [one] => self.title(*one),
            [one, more @ ..] => format!("{} and {} more", self.title(*one), more.len()),
        };
        let was: Vec<_> = self.start.items().into_iter().filter(|i| self.list.category_of(*i).unwrap_or(self.list.categories.len()) == c).collect();
        let changed = !self.is_outfits(c) && (worn.len() != was.len() || worn.iter().any(|i| !was.contains(i)));
        Some(Line::new(Row::Category(c), self.tab_of(c), heading, self.category_name(c), value, 'o', if changed { "c" } else { "" }))
    }

    fn wear_row(&self, item: u32, tab: usize, heading: &str) -> Line {
        let on = self.want.has(item);
        let flags = if on != self.start.has(item) { "c" } else { "" };
        Line::new(Row::Wear(item), tab, heading, self.title(item), if on { "ON" } else { "OFF" }.to_owned(), 't', flags)
    }

    fn open_page(&self) -> Option<Row> {
        self.page.filter(|_| self.search.is_empty()).filter(|p| match p {
            Row::Shape(item) => self.tab + 1 == self.tabs().len() && self.shaped(*item).is_some(),
            _ => self.tab == 0,
        })
    }

    /// A worn piece over the chest, which can have breast sliders of its own. Not for Jason.
    fn shaped(&self, item: u32) -> Option<clothes::WornPiece> {
        let p = self.want.0.iter().find(|p| p.item == item && !self.lead.is_male())?;
        let piece = clothes::WornPiece { item, variant: p.variant, slot: item_def_slot_pub(item).unwrap_or(0) };
        breast_support::support_of(&piece).map(|_| piece)
    }

    /// The slider of a top as it is now, and with `her`, as her body has it.
    fn slider_or(&self, item: u32, k: usize, her: bool) -> Option<Slider> {
        let piece = self.shaped(item)?;
        if k == TOP_SIZE {
            let (min, max) = breast_support::TOP_SIZE_RANGE;
            let value = if her { 1.0 } else { breast_support::top_size_of(&piece) };
            return Some(Slider { value, min, max, steps: [0.01, 0.05, 0.1], ends: "Small|Loose" });
        }
        if k >= TUNE {
            let value = if her { 1.0 } else { breast_support::tune_part_of(&piece, k - TUNE) };
            return Some(Slider { value, min: 0.0, max: Tune::MOST, steps: [0.05, 0.1, 0.25], ends: "None|Double" });
        }
        let (key, _, kind) = SHAPE[k];
        let mut s = race_menu::slider(kind, &mut breast_support::body())?;
        if key == breast_support::SAG && !her {
            s.value = breast_support::held_sag(s.value, breast_support::support_of(&piece)?);
        }
        if !her && let Some(own) = breast_support::slider_of(&piece, key) {
            s.value = own;
        }
        Some(s)
    }

    /// The physics as they are: of the breasts in a top, or of her butt.
    fn physics_of(&self, part: Part, item: u32) -> Option<Values> {
        match part {
            Part::Butt => (item == BODY && !self.lead.is_male()).then(|| part.of(jiggle::config())),
            Part::Breasts => part.keys().map(|key| {
                let k = SHAPE.iter().position(|s| s.0 == key)?;
                Some((key, self.slider(item, k)?.value))
            }).collect(),
        }
    }

    /// The list of the presets, and the buttons that save one.
    fn physics_rows(&self, out: &mut Vec<Line>, part: Part, item: u32, tab: usize) {
        let Some(now) = self.physics_of(part, item) else { return };
        let is = physics_presets::preset_of(part, item, &now);
        let heading = if part == Part::Butt { "Butt Physics" } else { "Breast Physics Presets" };
        out.push(Line::new(Row::Physics(part, item), tab, heading, format!("{} Physics Preset", part.name()), physics_presets::shown(&is), 'o', ""));
        out.push(Line::new(Row::SavePhysics(part, item), tab, heading, format!("Save as New {} Physics Preset", part.name()), String::new(), 'a', "g"));
        if let Some((name, false)) = is {
            out.push(Line::new(Row::PhysicsOver(part, item), tab, heading, format!("Save Over {name}"), String::new(), 'a', "q"));
        }
    }

    fn slider(&self, item: u32, k: usize) -> Option<Slider> {
        self.slider_or(item, k, false)
    }

    fn shape(&self, piece: &clothes::WornPiece, k: usize, to: f32) {
        if let Some(s) = self.slider(piece.item, k) {
            let to = (to.clamp(s.min, s.max) * 1_000.0).round() / 1_000.0;
            // No minus zero.
            match SHAPE.get(k) {
                Some((key, ..)) => breast_support::set(piece, key, Some(to + 0.0)),
                None if k >= TUNE => breast_support::set_tune(piece, k - TUNE, Some(to + 0.0).filter(|x| *x != 1.0)),
                None => breast_support::set_top_size(piece, Some(to).filter(|x| *x != 1.0)),
            }
        }
    }

    /// The page with the breast sliders of a top.
    fn shape_rows(&self, out: &mut Vec<Line>, item: u32) {
        let (tab, title) = (self.tab, self.title(item));
        let Some(piece) = self.shaped(item) else { return };
        let preset = breast_support::preset_of(&piece);
        let value = match &preset {
            Some((name, true)) => name.clone(),
            Some((name, false)) => format!("{name}, changed"),
            None if breast_support::set_in(&piece) == 0 => "None".to_owned(),
            None => "Not saved".to_owned(),
        };
        out.push(Line::new(Row::Preset(item), tab, PRESETS, PRESET, value, 'o', ""));
        out.push(Line::new(Row::SavePreset(item), tab, PRESETS, "Save as a New Preset", String::new(), 'a', "g"));
        if let Some((name, false)) = preset {
            out.push(Line::new(Row::SaveOver(item), tab, PRESETS, format!("Save Over {name}"), String::new(), 'a', "q"));
        }
        let is_hers = breast_support::is_her_body(&piece);
        // Undo does not bring the settings of a top back, so it asks first.
        let (value, flags) = if is_hers { ("As her body is", "") } else { ("", "q") };
        out.push(Line::new(Row::HerOwn(item), tab, PRESETS, RESET_SHAPE, value.to_owned(), 'a', flags));
        self.physics_rows(out, Part::Breasts, item, tab);
        out.extend((0..SHAPE.len()).filter_map(|k| self.slider_row(item, k, tab, &title)));
    }

    fn slider_row(&self, item: u32, k: usize, tab: usize, heading: &str) -> Option<Line> {
        let (s, her) = (self.slider(item, k)?, self.slider_or(item, k, true)?);
        let was = *self.shapes.borrow_mut().entry((item, k)).or_insert(s.value);
        let percent = s.value * 100.0 + 0.0;
        let other = k.checked_sub(TUNE).map_or("Top Size", |t| TUNE_NAMES[t]);
        let (name, is_morph) = SHAPE.get(k).map_or((other, false), |(_, name, kind)| (*name, matches!(kind, WardrobeRowKind::Morph(..))));
        let value = if is_morph { format!("{percent:+.0}%") } else { format!("{percent:.0}%") };
        let flags = if (was - s.value).abs() > 1e-5 { "c" } else { "" };
        let mut line = Line::new(Row::Slider(item, k), tab, heading, name, value, 'n', flags);
        line.number = Some([s.value, s.min, s.max, her.value, was]);
        line.ends = s.ends;
        Some(line)
    }

    /// Only what is on. A piece that comes off leaves the list; undo and the clothes' own tabs bring it back.
    fn worn_rows(&self, out: &mut Vec<Line>, tab: usize) {
        // In the wardrobe's order, so that a row does not move while it is switched.
        let order: HashMap<u32, usize> = self.stock.iter().flatten().copied().zip(0..).collect();
        let mut all = self.want.items();
        all.sort_by_key(|i| (order.get(i).copied().unwrap_or(usize::MAX), *i));
        for item in all {
            out.push(self.wear_row(item, tab, "Pieces"));
            if let Some(p) = self.want.0.iter().find(|p| p.item == item) {
                let styles = ways_to_wear(item);
                if styles.len() > 1 {
                    let at = styles.iter().position(|v| clothes::swatch(*v) == clothes::swatch(p.variant)).unwrap_or(0);
                    let value = format!("{} of {}", at + 1, styles.len());
                    out.push(Line::new(Row::Style(item), tab, "Pieces", format!("Style of {}", self.title(item)), value, 's', ""));
                }
            }
            if let Some(piece) = self.shaped(item) {
                out.extend(self.slider_row(item, TOP_SIZE, tab, "Pieces"));
                // Only a smaller top has a way to set.
                if breast_support::top_size_of(&piece) < 1.0 {
                    out.extend((TUNE..=LAST_SLIDER).filter_map(|k| self.slider_row(item, k, tab, "Pieces")));
                }
                if let Some(is) = bridged(item) {
                    let value = if is { "ON" } else { "OFF" };
                    out.push(Line::new(Row::Bridge(item), tab, "Pieces", BRIDGE, value.to_owned(), 't', ""));
                }
                let value = match (breast_support::preset_of(&piece), breast_support::set_in(&piece)) {
                    (Some((name, true)), _) => name,
                    (_, 0) => "Her body".to_owned(),
                    (_, n) => format!("{n} set"),
                };
                out.push(Line::new(Row::Shape(item), tab, "Pieces", BREAST_SHAPE, value, 'p', ""));
            }
        }
        self.physics_rows(out, Part::Butt, BODY, tab);
        out.push(Line::new(Row::Act(Act::Bare), tab, "All of It", "Take Everything Off", String::new(), 'a', ""));
        out.push(Line::new(Row::Act(Act::Back), tab, "All of It", "Back to How It Was", String::new(), 'a', ""));
        let all = if with_book(|b| b.show_all) { "ON" } else { "OFF" };
        out.push(Line::new(Row::Act(Act::ShowAll), tab, "Clothes", "Show All Clothing", all.to_owned(), 't', ""));
        let hidden = if self.hidden { "ON" } else { "OFF" };
        out.push(Line::new(Row::Act(Act::HideUnderwear), tab, "Clothes", "Hide Underwear", hidden.to_owned(), 't', ""));
        if !self.away {
            out.push(Line::new(Row::Act(Act::Game), tab, "The Game's Wardrobe", "Open the Game's Wardrobe", String::new(), 'a', ""));
        }
    }

    fn outfit_row(&self, s: &Saved, heading: &str) -> Line {
        let mut value = Vec::new();
        let mut flags = String::new();
        let is_row = ROW_SLOTS.iter().any(|(r, ..)| *r == s.slot);
        match &s.look {
            // As in the wardrobe: an empty place offers to save what is worn.
            None => value.push(if is_row { "Empty" } else { "Save Current Outfit" }.to_owned()),
            Some(l) => {
                if self.worn_slot() == Some(s.slot) {
                    flags.push('w');
                    value.push("Worn".to_owned());
                } else {
                    value.push(match l.0.len() {
                        1 => "1 piece".to_owned(),
                        n => format!("{n} pieces"),
                    });
                }
            }
        }
        if self.in_trunk.get(&s.slot) == Some(&true) {
            flags.push('t');
            value.push("in the trunk".to_owned());
        }
        if with_book(|b| b.of(self.lead).of_slot(s.slot).is_some_and(|o| o.mask.is_some())) {
            flags.push('m');
            value.push("own mask".to_owned());
        }
        if s.look.is_none() {
            flags.push('e');
        }
        if is_row {
            flags.push('r');
        }
        let name = if s.look.is_none() && !is_row { "Empty".to_owned() } else { self.outfit_title(s.slot) };
        Line::new(Row::Outfit(s.slot), 0, heading, name, value.join(", "), 'f', &flags)
    }

    /// The page of the saved outfits, with the empty places: choosing one of those saves what is worn.
    fn saved_rows(&self, out: &mut Vec<Line>) {
        let mut has_free = false;
        for s in data::outfit_rows(&self.saved) {
            // Of the places that a mod adds, one free one is enough.
            let is_extra = !SAVED_SLOTS.iter().any(|(slot, _)| *slot == s.slot);
            if s.look.is_some() || !is_extra || !std::mem::replace(&mut has_free, true) {
                out.push(self.outfit_row(s, SAVED_OUTFITS));
            }
            has_free |= s.look.is_none();
        }
    }

    fn trunk_slots(&self) -> impl Iterator<Item = &Saved> {
        data::outfit_rows(&self.saved).into_iter().filter(|s| s.look.is_some() && self.in_trunk.get(&s.slot) == Some(&true))
    }

    /// The page of what is in the trunk.
    fn trunk_rows(&self, out: &mut Vec<Line>) {
        out.extend(self.trunk_slots().map(|s| self.outfit_row(s, TRUNK_OUTFITS)));
    }

    fn kit_row(&self, kit: u32, heading: &str) -> Line {
        let worn = self.worn_kit() == Some(kit);
        let (value, flags) = if worn { ("Worn", "wk") } else { ("", "k") };
        Line::new(Row::Kit(kit), 0, heading, self.title(kit), value.to_owned(), 'f', flags)
    }

    /// The page's rows as the player has ordered them; what is new comes after those. Empty places and groups stay
    /// last. A row that can be moved has the flag `d`.
    fn put_in_order(&self, page: Row, rows: &mut [Line]) {
        let order = with_book(|b| b.of(self.lead).order.get(&page.id()).cloned()).unwrap_or_default();
        let place = |l: &Line| order.iter().position(|id| *id == l.row.id()).unwrap_or(order.len());
        for l in rows.iter_mut() {
            let stays = match l.row {
                Row::Category(_) => page == Row::Bought,
                Row::Kit(k) => page == Row::Bought && !self.has(k),
                _ => l.flags.contains('e') && !l.flags.contains('r'),
            };
            if !stays {
                l.flags.push('d');
            }
        }
        rows.sort_by_key(|l| (!l.flags.contains('d'), place(l)));
    }

    /// Puts a row of the open page in another place among those that can be moved, counted from 0.
    fn move_row(&self, row: Row, to: usize) -> Option<()> {
        let page = self.open_page()?;
        let mut order: Vec<_> = self.rows().iter().filter(|l| l.flags.contains('d')).map(|l| l.row.id()).collect();
        let from = order.iter().position(|id| *id == row.id())?;
        let id = order.remove(from);
        order.insert(to.min(order.len()), id);
        with_book(|b| {
            let old = b.of_mut(self.lead).order.entry(page.id()).or_default();
            // What is not there at the moment keeps a place, behind the others.
            old.retain(|id| !order.contains(id));
            order.append(old);
            *old = order;
        });
        keep_book();
        Some(())
    }

    /// Whether the lead has this ready-made outfit.
    fn has(&self, kit: u32) -> bool {
        self.owned.contains(&kit) || self.has_kit(kit, &self.owned)
    }

    fn is_story(&self, category: usize) -> bool {
        self.list.categories.get(category).is_some_and(|c| c.node == data::STORY)
    }

    /// The ready-made outfits beside the wardrobe's groups; all of them when everything is shown.
    fn single_kits(&self) -> impl Iterator<Item = u32> {
        let all = with_book(|b| b.show_all);
        self.list.front.iter().copied().filter(move |k| self.kits.contains_key(k) && (all || self.has(*k)))
    }

    /// The groups with ready-made outfits, but for the story's.
    fn kit_groups(&self) -> impl Iterator<Item = usize> {
        (0..self.list.categories.len()).filter(|&c| self.is_outfits(c) && !self.is_story(c))
    }

    /// The page of the ready-made outfits that the lead has. When everything is shown, the rest is below, in its groups.
    fn bought_rows(&self, out: &mut Vec<Line>) {
        let groups = self.kit_groups().flat_map(|c| self.stock[c].iter().copied()).filter(|k| self.has(*k));
        let mut kits: Vec<u32> = Vec::new();
        for kit in self.single_kits().chain(groups) {
            if !kits.contains(&kit) {
                kits.push(kit);
            }
        }
        out.extend(kits.into_iter().map(|k| self.kit_row(k, BOUGHT_OUTFITS)));
        if with_book(|b| b.show_all) {
            out.extend(self.kit_groups().filter_map(|c| self.category_row(c, "All of Them")));
        }
    }

    /// The page of the game's own rows: those of one outfit in the wardrobe's order, and the story's outfits.
    fn games_rows(&self, out: &mut Vec<Line>) {
        let slot_of = |item: u32| ROW_SLOTS.iter().find(|(_, i, _)| *i == item).map(|(slot, ..)| *slot);
        let mut slots: Vec<u32> = self.list.front.iter().filter_map(|&i| slot_of(i)).collect();
        slots.extend(ROW_SLOTS.iter().map(|(slot, ..)| *slot).filter(|s| !slots.contains(s)).collect::<Vec<_>>());
        out.extend(slots.into_iter().filter_map(|s| self.outfit(s)).map(|s| self.outfit_row(s, GAMES_OUTFITS)));
        let story = (0..self.list.categories.len()).filter(|&c| self.is_outfits(c) && self.is_story(c));
        out.extend(story.filter_map(|c| self.category_row(c, GAMES_OUTFITS)));
    }

    /// The first tab: nothing on, to start anew, and the pages of outfits.
    fn outfit_rows(&self, out: &mut Vec<Line>, heading: &str) {
        out.push(Line::new(Row::Act(Act::Bare), 0, heading, "Naked", String::new(), 'a', ""));
        let saved = data::outfit_rows(&self.saved).iter().filter(|s| s.look.is_some()).count();
        let bought = self.kit_groups().flat_map(|c| self.stock[c].iter().copied()).chain(self.single_kits()).filter(|k| self.has(*k));
        let bought = bought.collect::<HashSet<_>>().len();
        let in_trunk = self.trunk_slots().count();
        for (row, name, n) in [(Row::Saved, SAVED_OUTFITS, saved), (Row::Trunk, TRUNK_OUTFITS, in_trunk), (Row::Bought, BOUGHT_OUTFITS, bought), (Row::Games, GAMES_OUTFITS, 0)] {
            if row == Row::Trunk && self.away {
                continue; // only the wardrobe's page knows
            }
            out.push(Line::new(row, 0, heading, name, match (row, n) {
                (_, 0) => String::new(),
                (Row::Trunk, n) => format!("{n} of {}", trunk::ROOM),
                _ => n.to_string(),
            }, 'p', ""));
        }
    }

    /// What the search finds: saved outfits, categories, and every piece by its name.
    fn found(&self, out: &mut Vec<Line>) {
        let fits = |text: String| {
            let text = text.to_lowercase();
            self.search.split_whitespace().all(|w| text.contains(w))
        };
        let mut kept = self.hits.borrow_mut();
        if kept.as_ref().is_none_or(|(words, _)| *words != self.search) {
            let all = self.stock.iter().enumerate().flat_map(|(c, items)| items.iter().map(move |&i| (c, i)));
            let found = all.filter(|&(c, i)| fits(format!("{} {}", self.category_name(c), self.title(i)))).take(MOST_FOUND).collect();
            *kept = Some((self.search.clone(), found));
        }
        let hits = kept.as_ref().map_or(&[][..], |(_, h)| h);
        let (mut fixed, tabs) = (Vec::new(), self.tabs());
        self.outfit_rows(&mut fixed, &tabs[0]);
        self.saved_rows(&mut fixed);
        fixed.extend(self.single_kits().map(|k| self.kit_row(k, BOUGHT_OUTFITS)));
        self.games_rows(&mut fixed);
        self.worn_rows(&mut fixed, tabs.len() - 1);
        fixed.retain(|l| !matches!(l.row, Row::Category(_)));
        out.extend(fixed.into_iter().filter(|l| !matches!(l.row, Row::Wear(_) | Row::Style(_) | Row::Shape(_))).filter(|l| fits(format!("{} {}", l.heading, l.name))));
        for c in 0..self.stock.len() {
            let name = self.category_name(c);
            if fits(name.clone()) {
                out.extend(self.category_row(c, &name));
            }
            for &item in hits.iter().filter(|(of, _)| *of == c).map(|(_, i)| i) {
                if out.len() >= MOST_FOUND {
                    return;
                }
                out.push(if self.is_outfits(c) { self.kit_row(item, &name) } else { self.wear_row(item, self.tab_of(c), &name) });
            }
        }
    }

    /// Whom the menu's own camera looks at.
    pub(super) fn shown_ped(&self) -> usize {
        clothes::wardrobe_preview_ped().filter(|_| !self.away).unwrap_or(self.ped)
    }

    /// For the animations of `racemenu.asi`: who is shown, if that is not the player. Asked once per stand-in.
    pub(super) fn shown_line(&self) -> String {
        let ped = self.shown_ped();
        if ped == self.ped {
            return String::new();
        }
        let (of, mut id) = self.shown_id.get();
        if of != ped || id.is_none() {
            id = clothes::script_id(ped);
            if of != ped {
                tracing::info!("vi_body [outfits]: the stand-in {ped:#x} is {id:x?} for scripts");
            }
            self.shown_id.set((ped, id));
        }
        let [lo, hi] = id.unwrap_or_default();
        format!("id\t{lo:x}\t{hi:x}\n")
    }
}

const SAVED_OUTFITS: &str = "Saved Outfits";
const TRUNK_OUTFITS: &str = "In the Trunk";
const BOUGHT_OUTFITS: &str = "Purchased Outfits";
const GAMES_OUTFITS: &str = "Game Outfits";
const BREAST_SHAPE: &str = "Breast Shape";
const PRESETS: &str = "Presets";
const RESET_SHAPE: &str = "Reset to Body Preset";
const PRESET: &str = "Preset";
/// The line of the presets for no preset. The menu's script knows it by this name: it cannot be renamed or deleted.
const AS_BODY: &str = "As Current Body Preset";

/// A row of the menu as it is sent.
struct Line {
    row: Row,
    tab: usize,
    heading: String,
    name: String,
    value: String,
    kind: char,
    flags: String,
    /// Of a slider: where it is, least, most, what is usual, and what it was.
    number: Option<[f32; 5]>,
    /// What its two ends are, `least|most`, where the name does not say it.
    ends: &'static str,
}

impl Line {
    fn new(row: Row, tab: usize, heading: &str, name: impl Into<String>, value: String, kind: char, flags: &str) -> Self {
        Self { row, tab, heading: heading.to_owned(), name: name.into(), value, kind, flags: flags.to_owned(), number: None, ends: "" }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    New,
    Bare,
    Undress,
    Back,
    Game,
    ShowAll,
    HideUnderwear,
}

impl Act {
    const ALL: [(Self, &str); 7] = [
        (Self::New, "new"),
        (Self::Bare, "bare"),
        (Self::Undress, "undress"),
        (Self::Back, "back"),
        (Self::Game, "game"),
        (Self::ShowAll, "all"),
        (Self::HideUnderwear, "underwear"),
    ];
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    /// By its place in the catalogue; the one after the last is for what has none.
    Category(usize),
    Wear(u32),
    Style(u32),
    /// The page with the breast sliders of a top, one of them by its place in [`SHAPE`], and the button that lets go of all.
    Shape(u32),
    Slider(u32, usize),
    /// Whether a top goes straight from one breast to the other.
    Bridge(u32),
    HerOwn(u32),
    /// On the same page: the list of the presets, and the buttons that save one.
    Preset(u32),
    SavePreset(u32),
    SaveOver(u32),
    /// The same for the presets of `physics_presets.rs`, of the breasts in a top or of the butt ([`BODY`]).
    Physics(Part, u32),
    SavePhysics(Part, u32),
    PhysicsOver(Part, u32),
    Outfit(u32),
    /// The pages of the saved outfits, of the ready-made ones that the lead has, and of the game's own rows.
    Saved,
    /// The saved outfits that are in the car's trunk.
    Trunk,
    Bought,
    Games,
    /// A ready-made outfit.
    Kit(u32),
    /// The mask of the outfit in this slot. No row of its own, only a list.
    Mask(u32),
    Act(Act),
}

impl Row {
    fn id(self) -> String {
        match self {
            Self::Category(c) => format!("c{c}"),
            Self::Wear(i) => format!("w{i:08x}"),
            Self::Style(i) => format!("v{i:08x}"),
            Self::Shape(i) => format!("p{i:08x}"),
            Self::Slider(i, k) => format!("s{i:08x}.{k}"),
            Self::Bridge(i) => format!("g{i:08x}"),
            Self::HerOwn(i) => format!("h{i:08x}"),
            Self::Preset(i) => format!("b{i:08x}"),
            Self::SavePreset(i) => format!("n{i:08x}"),
            Self::SaveOver(i) => format!("u{i:08x}"),
            // The menu's script takes `b` and a hexadecimal digit for a list of presets.
            Self::Physics(p, i) => format!("b{}{i:08x}", part_id(p)),
            Self::SavePhysics(p, i) => format!("n{}{i:08x}", part_id(p)),
            Self::PhysicsOver(p, i) => format!("u{}{i:08x}", part_id(p)),
            Self::Outfit(s) => format!("o{s:08x}"),
            Self::Saved => "psaved".to_owned(),
            Self::Trunk => "ptrunk".to_owned(),
            Self::Bought => "pbought".to_owned(),
            Self::Games => "pgames".to_owned(),
            Self::Kit(k) => format!("k{k:08x}"),
            Self::Mask(s) => format!("m{s:08x}"),
            Self::Act(a) => format!("x{}", Act::ALL.iter().find(|(b, _)| *b == a).map_or("", |(_, n)| n)),
        }
    }

    fn from_id(id: &str) -> Option<Self> {
        let (kind, rest) = id.split_at_checked(1)?;
        let hex = || u32::from_str_radix(rest, 16).ok();
        if let ("b" | "n" | "u", 9) = (kind, rest.len()) {
            let (part, item) = rest.split_at_checked(1)?;
            let part = Part::ALL.into_iter().find(|p| part_id(*p) == part)?;
            let item = u32::from_str_radix(item, 16).ok()?;
            return Some(match kind {
                "b" => Self::Physics(part, item),
                "n" => Self::SavePhysics(part, item),
                _ => Self::PhysicsOver(part, item),
            });
        }
        Some(match kind {
            "c" => Self::Category(rest.parse().ok()?),
            "w" => Self::Wear(hex()?),
            "v" => Self::Style(hex()?),
            "s" => {
                let (item, k) = rest.split_once('.')?;
                Self::Slider(u32::from_str_radix(item, 16).ok()?, k.parse().ok().filter(|k| *k <= LAST_SLIDER)?)
            }
            "g" => Self::Bridge(hex()?),
            "h" => Self::HerOwn(hex()?),
            "b" => Self::Preset(hex()?),
            "n" => Self::SavePreset(hex()?),
            "u" => Self::SaveOver(hex()?),
            "o" => Self::Outfit(hex()?),
            "p" if rest == "saved" => Self::Saved,
            "p" if rest == "trunk" => Self::Trunk,
            "p" if rest == "bought" => Self::Bought,
            "p" if rest == "games" => Self::Games,
            "p" => Self::Shape(hex()?),
            "k" => Self::Kit(hex()?),
            "m" => Self::Mask(hex()?),
            "x" => Self::Act(Act::ALL.iter().find(|(_, n)| *n == rest)?.0),
            _ => return None,
        })
    }
}

fn part_id(part: Part) -> &'static str {
    match part {
        Part::Breasts => "a",
        Part::Butt => "b",
    }
}

/// `<line of the list> <delete or name:New Name>`: does it with `rename`, and says it.
fn changed_name(
    what: &str,
    names: &[String],
    rename: impl FnOnce(&str, Option<&str>) -> Result<(), &'static str>,
    stays: &str,
) -> Option<String> {
    let (n, what) = what.split_once(' ')?;
    let old = names.get(n.parse::<usize>().ok()?.checked_sub(1)?)?;
    let new = what.strip_prefix("name:").map(outfits::tidy_name);
    if new.as_deref() == Some("") || (new.is_none() && what != "delete") {
        return None;
    }
    Some(match (rename(old, new.as_deref()), new) {
        (Err(why), _) => why.to_owned(),
        (_, Some(new)) => format!("{old} is {new} now."),
        (_, None) => format!("Deleted: {old}. {stays}"),
    })
}

/// Whether the top goes straight between the breasts now: as the player chose, else by the cloth mod's rule. `None` where
/// it cannot, or without the cloth mod.
fn bridged(item: u32) -> Option<bool> {
    let rule = bridge::rule_of(item)?;
    Some(breast_support::bridge_of(item).unwrap_or(rule))
}

#[cfg(test)]
mod tests {
    use super::super::outfit_data::tests::{Heap, wardrobe};
    use super::*;

    const SLOT: u32 = 0xE251_A9C6;
    const FREE: u32 = 0xFD37_5F91;
    const SWIM: u32 = 0x44A7_2B72;

    fn look(items: &[u32]) -> Look {
        Look(items.iter().map(|&item| Piece { item, variant: 0 }).collect())
    }

    fn saved() -> Vec<Saved> {
        let one = |slot, look| Saved { slot, label: OUTFIT_LABEL, number: 0, look };
        vec![one(FREE, None), one(SLOT, Some(look(&[104, 201]))), one(SWIM, Some(look(&[200])))]
    }

    /// Lucia in the shirt 200 and the jacket 101, with some of the catalogue's clothes.
    fn menu(h: &mut Heap) -> Menu {
        let owned = HashSet::from([101, 104, 105, 200, 201, 300]);
        Menu::new(CharacterSlot::Lucia, 1, 1, wardrobe(h), kits(), None, Some(owned), saved(), look(&[200, 101]), 0)
    }

    /// The ready-made outfits: 911 needs the jacket 102, which is not owned.
    fn kits() -> HashMap<u32, Look> {
        HashMap::from([(910, look(&[105, 200])), (911, look(&[102, 200])), (912, look(&[104, 201])), (913, look(&[103]))])
    }

    fn do_it(m: &mut Menu, line: &str) -> Option<String> {
        let mut part = line.split('\t');
        let mut next = || part.next().unwrap_or("");
        let (verb, a, b, c) = (next(), next(), next(), next());
        m.run(verb, a, b, c, &mut None, 1_000)
    }

    fn list(m: &mut Menu, id: &str) -> String {
        let mut out = None;
        m.run("list", id, "", "", &mut out, 0);
        out.unwrap()
    }

    fn state(m: &Menu) -> String {
        let mut out = String::new();
        m.write_state(&mut out);
        out
    }

    fn line(m: &Menu, id: &str) -> String {
        state(m).lines().find(|l| l.starts_with(&format!("r\t{id}\t"))).unwrap_or("").to_owned()
    }

    // The book is one for all, and so are the tests that change it.
    static ALONE: Mutex<()> = Mutex::new(());

    fn alone() -> std::sync::MutexGuard<'static, ()> {
        let g = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        with_book(|b| *b = OutfitBook::default());
        g
    }

    #[test]
    fn a_piece_or_outfit_that_is_not_owned_can_be_added() {
        let mut h = Heap::default();
        let mut m = menu(&mut h);
        let mut out = None;
        assert!(!m.owned.contains(&102));
        m.run("own", "k0000038f", "", "", &mut out, 0); // 911, which needs the jacket 102
        let (id, job, _) = m.job.clone().expect("a job");
        assert!(job.line().starts_with("own 0000038f ") && job.line().contains("00000066"), "{}", job.line());
        m.run("done", &id.to_string(), "1", "", &mut out, 0);
        assert!(m.owned.contains(&102) && m.owned.contains(&911) && m.job.is_none());
    }

    #[test]
    fn rows_have_ids_that_come_back() {
        for row in [Row::Category(3), Row::Wear(0xAB), Row::Style(1), Row::Shape(0xFF00_0001), Row::Slider(0xFF00_0001, 11), Row::Bridge(4), Row::HerOwn(5), Row::Preset(6), Row::SavePreset(7), Row::SaveOver(8), Row::Physics(Part::Breasts, 0xFF00_0001), Row::Physics(Part::Butt, BODY), Row::SavePhysics(Part::Butt, BODY), Row::PhysicsOver(Part::Breasts, 9), Row::Outfit(SLOT), Row::Saved, Row::Trunk, Row::Bought, Row::Games, Row::Kit(7), Row::Mask(SLOT), Row::Act(Act::New)] {
            assert_eq!(Row::from_id(&row.id()), Some(row));
        }
        assert_eq!((Row::from_id(""), Row::from_id("é"), Row::from_id("a19"), Row::from_id("xnot"), Row::from_id("pnot"), Row::from_id("s000000c8.99"), Row::from_id("s000000c8")), (None, None, None, None, None, None, None));
    }

    #[test]
    fn a_top_has_a_page_with_her_breast_sliders() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        let worn = m.tabs().len() - 1;
        do_it(m, &format!("tab\t{worn}"));
        assert_eq!(line(m, "p000000c8"), "", "what is not over the chest has none");
        do_it(m, "page\tp000000c8");
        assert!(state(m).contains("\npage\t\n"));
        // An old file with nothing but a support.
        breast_support::tests::forget(&[200]);
        breast_support::tests::support(200, 0.5);
        assert_eq!(line(m, "p000000c8"), "r\tp000000c8\t3\tPieces\tBreast Shape\tHer body\tp\t");
        assert!(state(m).contains("\nshaped\t000000c8\n"));
        do_it(m, "tab\t0");
        do_it(m, "page\tp000000c8");
        assert_eq!((m.tab, state(m).contains("\npage\tBreast Shape\n")), (worn, true));
        let rows = m.rows();
        assert_eq!((rows.len(), rows[2].name.as_str(), rows[5].name.as_str()), (SHAPE.len() + 5, RESET_SHAPE, "Breast Sag"));
        assert!(line(m, "h000000c8").ends_with("\t\ta\tq"), "a support is something set too");
        for (_, name, kind) in SHAPE {
            assert!(!name.is_empty() && race_menu::slider(kind, &mut breast_support::body()).is_some(), "{name}");
        }
        let breasts = |at: &str, percent: &str, c: &str| {
            let (lo, hi) = morph_bounds("gcbreasts", false);
            format!("r\ts000000c8.1\t3\tT-Shirts 1\tBreasts\t{percent}%\tn\t{c}\t{at}\t{lo:.5}\t{hi:.5}\t0.00000\t0.00000")
        };
        assert_eq!(line(m, "s000000c8.1"), breasts("0.00000", "+0", ""));
        do_it(m, "set\ts000000c8.1\t0.5");
        assert_eq!(line(m, "s000000c8.1"), breasts("0.50000", "+50", "c"));
        do_it(m, "set\ts000000c8.1\tnan");
        do_it(m, "step\ts000000c8.1\t-1\t0");
        assert!(line(m, "s000000c8.1").contains("\t+4"), "{}", line(m, "s000000c8.1"));
        assert!(line(m, "s000000c8.0").ends_with("\tFirm|Saggy"));
        do_it(m, "set\ts000000c8.0\t-9");
        assert!(line(m, "s000000c8.0").contains("\t-100%\tn\tc\t-1.00000\t-1.00000\t2.00000\t"));
        do_it(m, "tab\t3");
        assert!(line(m, "p000000c8").contains("\tBreast Shape\t2 set\t"));
        do_it(m, "page\tp000000c8");
        do_it(m, "reset\ts000000c8.1");
        assert_eq!(line(m, "s000000c8.1"), breasts("0.00000", "+0", ""));
        do_it(m, "find\tbreast");
        assert!(!state(m).contains("Breast Shape"));
        do_it(m, "find\t");
        do_it(m, "reset\tw000000c8");
        assert_eq!((m.open_page(), line(m, "s000000c8.0")), (None, String::new()), "not worn");
        do_it(m, "undo");
        do_it(m, "act\th000000c8\t");
        assert_eq!(m.open_page(), None, "this one is only known from the file");
        assert!(m.undo.is_empty(), "clothes only");
    }

    #[test]
    fn the_trunk_has_a_page() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        do_it(m, "page\tptrunk");
        assert!(m.glance.is_some() && do_it(m, &format!("act\to{SLOT:08x}\ttrunk")).unwrap().starts_with("One moment") && state(m).contains("\npage\tIn the Trunk\norder\t\n"));
        assert!(m.rows().is_empty());
        // No page in this process: it says so, and asks again the next time.
        assert_eq!(m.tick_glance(1_000), None);
        assert!(m.tick_glance(9_000).unwrap().contains("did not say"));
        assert!(!m.is_at_page() && !m.glanced);
        do_it(m, "page\tpsaved");
        assert!(m.glance.take().is_some());
        do_it(m, "page\tptrunk");
        assert!(m.glance.is_none(), "once");
        m.in_trunk = HashMap::from([(SLOT, true), (FREE, false)]);
        assert_eq!(line(m, "oe251a9c6"), "r\toe251a9c6\t0\tIn the Trunk\tOutfit 1\t2 pieces, in the trunk\tf\tt");
        assert_eq!(m.rows().len(), 1);
        do_it(m, "tab\t0");
        assert!(line(m, "ptrunk").contains("\tIn the Trunk\t1 of 5\t"));
        (m.away, m.glanced) = (true, false);
        assert!(line(m, "ptrunk").is_empty());
        do_it(m, "page\tpsaved");
        assert!(m.glance.is_none(), "no page to ask");
    }

    #[test]
    fn a_saved_outfit_is_known_by_its_clothes() {
        let piece = |item, slot| clothes::WornPiece { item, variant: 7, slot };
        let (top, shoes, hat) = (piece(200, 0xB717_4333), piece(201, 0xD7C6_BADD), piece(202, 0x1234));
        let want = look(&[200, 201]);
        assert!(is_outfit(&[top, shoes, hat], &want));
        assert!(!is_outfit(&[top], &want), "a piece is missing");
        assert!(!is_outfit(&[top, shoes, piece(203, 0x1D4C_528A)], &want), "trousers of another outfit");
        assert!(!is_outfit(&[], &Look::default()) && !is_outfit(&[top], &Look::default()));
    }

    #[test]
    fn away_from_the_wardrobe_nothing_needs_its_page() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        let last = m.tabs().len() - 1;
        do_it(m, &format!("tab\t{last}"));
        assert!(state(m).contains("Open the Game's Wardrobe") && state(m).contains("\naway\t\n"));
        (m.away, m.page_left) = (true, true);
        assert!(!state(m).contains("Open the Game's Wardrobe") && state(m).contains("\naway\t1\n"));
        assert_eq!(do_it(m, "act\txgame\t").as_deref(), Some("There is no wardrobe here."));
        assert!(!m.is_leaving());
        let slot = m.saved.iter().find(|s| s.look.is_some() && SAVED_SLOTS.iter().any(|(o, _)| *o == s.slot)).unwrap().slot;
        assert!(do_it(m, &format!("act\to{slot:08x}\ttrunk")).unwrap().contains("only be filled at a wardrobe"));
        assert!(m.trunk.is_none());
        // What is looked at goes on the player, so the player starts over when that ends.
        m.player.dressed = true;
        m.try_on(Some(look(&[101])));
        assert!(!m.player.dressed);
        m.player.dressed = true;
        m.close(false, 1_000);
        assert!(m.trial.is_none() && !m.player.dressed, "the look on trial has to come off first");
        assert_eq!(m.shown_ped(), m.ped);
    }

    #[test]
    fn its_name_leads_to_the_race_menu() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        assert!(!m.goes_to_race());
        assert_eq!(do_it(m, "racemenu"), None);
        assert!(m.is_leaving() && m.goes_to_race() && state(m).contains("\ntabs\t"), "its pages stay until the other one is there");
        m.close(false, 1_000);
        assert!(m.is_leaving() && !m.goes_to_race() && !state(m).contains("\ntabs\t"), "circle on the way only closes it");
    }

    #[test]
    fn a_top_can_be_worn_smaller() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        breast_support::tests::forget(&[200]);
        breast_support::tests::support(200, 0.5);
        do_it(m, &format!("tab\t{}", m.tabs().len() - 1));
        let id = format!("s000000c8.{TOP_SIZE}");
        let row = |m: &Menu| line(m, &id);
        assert_eq!(row(m), format!("r\t{id}\t3\tPieces\tTop Size\t100%\tn\t\t1.00000\t0.50000\t1.30000\t1.00000\t1.00000\tSmall|Loose"));
        do_it(m, &format!("set\t{id}\t0.1"));
        assert!(row(m).contains("\tTop Size\t50%\tn\tc\t0.50000\t"), "{}", row(m));
        do_it(m, &format!("step\t{id}\t1\t1"));
        let size = |m: &Menu| m.slider(200, TOP_SIZE).unwrap().value;
        assert_eq!(size(m), 0.5 + 0.05);
        // The size is the top's own: neither a preset nor the reset of the breast sliders changes it.
        do_it(m, "page\tp000000c8");
        assert_eq!(row(m), "", "below the piece alone");
        assert!(line(m, "h000000c8").ends_with("\t\ta\tq"));
        do_it(m, "set\ts000000c8.1\t0.5");
        do_it(m, "act\tn000000c8\tSized");
        do_it(m, "act\th000000c8\t");
        assert_eq!((size(m), m.slider(200, 1).unwrap().value), (0.5 + 0.05, 0.0));
        breast_support::wear_preset(200, "Sized");
        assert_eq!((size(m), m.slider(200, 1).unwrap().value), (0.5 + 0.05, 0.5));
        do_it(m, &format!("reset\t{id}"));
        assert_eq!(size(m), 1.0);
        breast_support::tests::forget(&[200]);
    }

    #[test]
    fn a_small_top_has_rows_of_its_own_on_how_it_gets_smaller() {
        let _g = alone();
        let _p = physics_presets::tests::alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        breast_support::tests::forget(&[200]);
        breast_support::tests::support(200, 0.0);
        do_it(m, &format!("tab\t{}", m.tabs().len() - 1));
        let id = format!("s000000c8.{TUNE}");
        assert_eq!(line(m, &id), "", "as made there is no way to set");
        do_it(m, &format!("set\ts000000c8.{TOP_SIZE}\t0.5"));
        assert!(line(m, &id).contains("\tNeckline Drop\t100%\t"), "{}", line(m, &id));
        do_it(m, &format!("set\t{id}\t1.5"));
        assert_eq!((m.slider(200, TUNE).unwrap().value, breast_support::tune_of(200).neck), (1.5, 1.5));
        // Its own as the size is: the reset of the breast sliders leaves it.
        do_it(m, "act\th000000c8\t");
        assert_eq!(breast_support::tune_of(200).neck, 1.5);
        do_it(m, &format!("reset\t{id}"));
        assert_eq!(breast_support::tune_of(200), Tune::default());
        breast_support::tests::forget(&[200]);
    }

    #[test]
    fn physics_presets_are_for_a_top_and_for_the_butt() {
        let _g = alone();
        let _p = physics_presets::tests::alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        breast_support::tests::forget(&[200]);
        breast_support::tests::support(200, 0.0);
        let her = jiggle::config();
        // As RaceMenu saves them.
        let soft = BodyPhysicsConfig { breast: 1.6, softness: 0.9, butt: 0.4, butt_settling: 0.9, ..her };
        for part in Part::ALL {
            physics_presets::save(part, 999, "Soft", &part.of(soft), false).unwrap();
        }
        let wearing = format!("tab\t{}", m.tabs().len() - 1);
        do_it(m, &wearing);
        let (top, butt) = ("ba000000c8", "bb00000000");
        assert!(line(m, butt).contains("\tButt Physics\tButt Physics Preset\tNot saved\to\t"), "{}", line(m, butt));
        assert_eq!(line(m, top), "", "on the page of the top");
        assert_eq!(list(m, butt), format!("{butt}\t0\n0\tAs It Is Now\n1\tSoft\n"));
        do_it(m, &format!("pick\t{butt}\t1"));
        assert_eq!((jiggle::config().butt, jiggle::config().butt_settling, jiggle::config().breast), (0.4, 0.9, her.breast));
        assert!(line(m, butt).contains("\tSoft\to\t"));
        do_it(m, &format!("pick\t{butt}\t0"));
        assert_eq!(jiggle::config(), her);

        do_it(m, "page\tp000000c8");
        do_it(m, "set\ts000000c8.1\t0.5");
        assert_eq!(list(m, top), format!("{top}\t0\n0\tAs It Is Now\n1\tSoft\n"));
        do_it(m, &format!("pick\t{top}\t1"));
        let of = |m: &Menu, name: &str| m.slider(200, SHAPE.iter().position(|s| s.1 == name).unwrap()).unwrap().value;
        assert_eq!((of(m, "Breast Bounce"), of(m, "Breast Bounce Softness"), of(m, "Breasts")), (1.6, 0.9, 0.5));
        assert_eq!(jiggle::config(), her, "only in this top");
        assert!(line(m, top).contains("\tBreast Physics Preset\tSoft\to\t"));
        assert_eq!(line(m, "ua000000c8"), "");
        do_it(m, &format!("pick\t{top}\t0"));
        assert_eq!((of(m, "Breast Bounce"), of(m, "Breasts")), (her.breast, 0.5));
        do_it(m, &format!("pick\t{top}\t1"));

        // Changed, and saved over or as a new one: RaceMenu has it at once.
        let bounce = SHAPE.iter().position(|s| s.0 == breast_support::BOUNCE).unwrap();
        do_it(m, &format!("set\ts000000c8.{bounce}\t0.7"));
        assert!(line(m, top).contains("\tSoft, changed\to\t") && line(m, "ua000000c8").contains("\tSave Over Soft\t\ta\tq"));
        assert_eq!(do_it(m, "act\tna000000c8\t soft ").unwrap(), "There is a preset with this name already.");
        assert_eq!(do_it(m, "act\tna000000c8\tCalm").unwrap(), "Saved: Calm. RaceMenu has it too.");
        assert_eq!(physics_presets::names(Part::Breasts), ["Calm", "Soft"]);
        assert_eq!(physics_presets::values(Part::Breasts, "Calm").unwrap()[breast_support::BOUNCE], 0.7);
        do_it(m, &format!("set\ts000000c8.{bounce}\t0.6"));
        assert!(do_it(m, "act\tua000000c8\t").unwrap().starts_with("Saved: Calm."));
        assert_eq!(physics_presets::values(Part::Breasts, "Calm").unwrap()[breast_support::BOUNCE], 0.6);
        list(m, top);
        assert_eq!(do_it(m, &format!("act\t{top}\t2 name:Lively")).unwrap(), "Soft is Lively now.");
        list(m, top);
        assert_eq!(do_it(m, &format!("act\t{top}\t1 delete")).unwrap(), "Deleted: Calm. What has it stays as it is.");
        assert_eq!((physics_presets::names(Part::Breasts), physics_presets::names(Part::Butt)), (vec!["Lively".to_owned()], vec!["Soft".to_owned()]));
        assert_eq!(of(m, "Breast Bounce"), 0.6);
        breast_support::tests::forget(&[200]);
    }

    #[test]
    fn a_top_goes_straight_between_the_breasts_or_not() {
        let _g = alone();
        let _rule = bridge::tests::only_one();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        breast_support::tests::forget(&[200]);
        breast_support::tests::support(200, 0.5);
        do_it(m, &format!("tab\t{}", m.tabs().len() - 1));
        let row = |m: &Menu| line(m, "g000000c8");
        bridge::tests::rule(200, None);
        assert_eq!(row(m), "", "no switch that does nothing");
        do_it(m, "step\tg000000c8\t1");
        assert_eq!(breast_support::bridge_of(200), None);
        // The switch shows what the rule does until the player chooses.
        bridge::tests::rule(200, Some(true));
        assert!(row(m).contains("\tPieces\tStraight Between Breasts\tON\tt\t"), "{}", row(m));
        do_it(m, "step\tg000000c8\t1");
        assert!(row(m).contains("\tOFF\tt\t") && breast_support::bridge_of(200) == Some(false));
        bridge::tests::rule(200, Some(false));
        do_it(m, "step\tg000000c8\t-1");
        assert!(row(m).contains("\tON\tt\t") && breast_support::bridge_of(200) == Some(true));
        // It is the top's own: no preset changes it, nor the reset of the breast sliders.
        do_it(m, "page\tp000000c8");
        do_it(m, "set\ts000000c8.1\t0.5");
        do_it(m, "act\tn000000c8\tStraight");
        do_it(m, "act\th000000c8\t");
        assert_eq!(breast_support::bridge_of(200), Some(true));
        breast_support::wear_preset(200, "Straight");
        assert_eq!(breast_support::bridge_of(200), Some(true));
        breast_support::wear_preset(201, "Straight");
        assert_eq!(breast_support::bridge_of(201), None);
        do_it(m, "reset\tg000000c8");
        do_it(m, &format!("tab\t{}", m.tabs().len() - 1));
        assert!(row(m).contains("\tOFF\tt\t") && breast_support::bridge_of(200).is_none(), "by the rule again");
        breast_support::tests::forget(&[200, 201]);
    }

    #[test]
    fn clothes_off_is_only_for_a_look() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        let bare = |m: &Menu| state(m).lines().find_map(|l| l.strip_prefix("bare\t").map(str::to_owned)).unwrap();
        let worn = m.want.clone();
        assert!(!worn.0.is_empty());
        assert_eq!(bare(m), "OFF");
        do_it(m, "act\txundress\t");
        assert_eq!((m.want.0.len(), bare(m).as_str(), m.undo.len()), (0, "ON", 0));
        do_it(m, "act\txundress\t");
        assert_eq!((&m.want, bare(m).as_str()), (&worn, "OFF"));
        // Something put on in between is a new look: the old one does not come back.
        do_it(m, "act\txundress\t");
        m.change("Piece".to_owned(), 1_000, |w| w.0.push(worn.0[0]));
        assert_eq!((m.want.0.len(), bare(m).as_str()), (1, "OFF"));
        do_it(m, "undo");
        assert_eq!((&m.want, bare(m).as_str()), (&worn, "OFF"), "undo has the old clothes");
        // Take Everything Off is for good.
        do_it(m, "act\txundress\t");
        do_it(m, "act\txbare\t");
        assert_eq!(bare(m), "");
        do_it(m, "undo");
        assert_eq!(m.want, worn);
        do_it(m, "redo");
        assert_eq!(bare(m), "");
        do_it(m, "act\txundress\t");
        m.leave(Leaving::WithPage, 1_000);
        assert!(m.want.0.is_empty());
    }

    #[test]
    fn she_is_dressed_again_when_the_menu_closes() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        let worn = m.want.clone();
        do_it(m, "act\txundress\t");
        m.close(false, 1_000);
        assert_eq!(m.want, worn);
    }

    #[test]
    fn a_tops_sliders_go_on_another_top_by_name() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        // The shirt 200 and the jacket 101 are both over the chest.
        breast_support::tests::forget(&[200, 101]);
        [200, 101].iter().for_each(|i| breast_support::tests::support(*i, 0.5));
        do_it(m, "page\tp000000c8");
        let preset = |m: &Menu, id: &str| line(m, id).split('\t').nth(5).unwrap_or("-").to_owned();
        assert_eq!(preset(m, "b000000c8"), "None");
        assert!(do_it(m, "act\tn000000c8\t  ").unwrap().contains("needs a name"));
        do_it(m, "set\ts000000c8.1\t0.5");
        do_it(m, "set\ts000000c8.0\t-1");
        assert_eq!((preset(m, "b000000c8"), line(m, "u000000c8")), ("Not saved".to_owned(), String::new()));
        assert!(do_it(m, "act\tn000000c8\tTight").unwrap().starts_with("Saved: Tight."));
        assert_eq!(do_it(m, "act\tn000000c8\ttight").unwrap(), "There is a preset with this name already.");
        assert_eq!(preset(m, "b000000c8"), "Tight");
        // Another top: shown while its line is looked at, and gone again with the first line.
        do_it(m, "tab\t3");
        assert!(line(m, "p000000c8").contains("\tBreast Shape\tTight\t"));
        do_it(m, "page\tp00000065");
        do_it(m, "set\ts00000065.2\t0.25");
        assert_eq!(list(m, "b00000065"), "b00000065\t0\tLucia.BreastPresets\t\n0\tAs It Is Now\n2\tAs Current Body Preset\n1\tTight\n");
        do_it(m, "pick\tb00000065\t1");
        let at = |m: &Menu, k: usize| m.slider(101, k).unwrap().value;
        assert_eq!((at(m, 0), at(m, 1), at(m, 2), preset(m, "b00000065")), (-1.0, 0.5, 0.0, "Tight".to_owned()));
        do_it(m, "pick\tb00000065\t0");
        assert_eq!((at(m, 1), at(m, 2), preset(m, "b00000065")), (0.0, 0.25, "Not saved".to_owned()));
        // Back to her body's own sliders, whatever the top had when the list was opened. It keeps its size.
        do_it(m, &format!("set\ts00000065.{TOP_SIZE}\t0.7"));
        do_it(m, "pick\tb00000065\t1");
        assert!(list(m, "b00000065").starts_with("b00000065\t1\t"));
        do_it(m, "pick\tb00000065\t2");
        let hers = |m: &Menu, k: usize| m.slider_or(101, k, true).unwrap().value;
        assert!((0..SHAPE.len()).all(|k| at(m, k) == hers(m, k)), "as her body");
        assert_eq!((preset(m, "b00000065"), at(m, TOP_SIZE)), ("None".to_owned(), 0.7));
        assert!(list(m, "b00000065").starts_with("b00000065\t2\t"), "and the list opens on it");
        assert_eq!(do_it(m, "act\tb00000065\t2 delete"), None, "it is no preset");
        do_it(m, "pick\tb00000065\t9");
        do_it(m, "pick\tb00000065\t1");
        assert!(list(m, "b00000065").starts_with("b00000065\t1\t"));
        // Changed after that: the preset and the other top stay as they are until it is saved over.
        do_it(m, "set\ts00000065.1\t1");
        assert_eq!((preset(m, "b00000065"), line(m, "u00000065").split('\t').nth(4)), ("Tight, changed".to_owned(), Some("Save Over Tight")));
        assert_eq!(m.slider(200, 1).unwrap().value, 0.5);
        assert!(do_it(m, "act\tu00000065\t").unwrap().starts_with("Saved: Tight."));
        assert_eq!((preset(m, "b00000065"), line(m, "u00000065")), ("Tight".to_owned(), String::new()));
        do_it(m, "page\tp000000c8");
        assert_eq!((preset(m, "b000000c8"), m.slider(200, 1).unwrap().value), ("Tight, changed".to_owned(), 0.5));
        // A new name goes to the tops that have it, and a deleted one leaves them their sliders.
        list(m, "b000000c8");
        assert_eq!(do_it(m, "act\tb000000c8\t1 name:Sports Bra").unwrap(), "Tight is Sports Bra now.");
        assert_eq!(preset(m, "b000000c8"), "Sports Bra, changed");
        assert_eq!(do_it(m, "act\tb000000c8\t0 delete"), None);
        list(m, "b000000c8");
        assert!(do_it(m, "act\tb000000c8\t1 delete").unwrap().starts_with("Deleted: Sports Bra."));
        assert_eq!((preset(m, "b000000c8"), m.slider(200, 1).unwrap().value), ("Not saved".to_owned(), 0.5));
        breast_support::tests::forget(&[200, 101]);
    }

    #[test]
    fn kinds_are_layered_and_one_kind_takes_over() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        // Jackets: 101, 104, 105.
        assert_eq!(list(m, "c1"), "c1\t1\tLucia.Clothes9EC1A181\tDenim|Denim>Biker Jacket|Leather\n1\tJackets 1\t1\t00000065\t9\n2\tJackets 2\t3\t00000068\t9\n3\tJackets 3\t1\t00000069\t9\n");
        assert_eq!(model_of("Tee, Long, Sandstone, White & Orange", "Tee, Long"), Some(9));
        assert_eq!((model_of("Tee", "Tee"), model_of("Tee Shirt, Red", "Tee")), (None, None));
        do_it(m, "wear\tc1\t2");
        assert_eq!(m.want.items(), [200, 104], "the shirt stays below");
        assert_eq!(do_it(m, "layer\tw00000069").as_deref(), Some("Jackets 3 is on as a layer."));
        assert_eq!(m.want.items(), [200, 104, 105], "two jackets");
        assert_eq!(do_it(m, "layer\tw00000069"), None, "it is on");
        do_it(m, "tab\t1");
        assert_eq!(line(m, "c1"), "r\tc1\t1\tTops\tJackets\tJackets 3 and 1 more\to\tc");
        do_it(m, "wear\tc1\t3");
        assert_eq!(m.want.items(), [200, 104], "chosen again it comes off");
        do_it(m, "undo");
        do_it(m, "reset\tc1");
        assert_eq!(m.want.items(), [200]);
        for (want, _) in [(vec![200, 104, 105], 0), (vec![200, 104], 1), (vec![200, 101], 2)] {
            do_it(m, "undo");
            assert_eq!(m.want.items(), want);
        }
        assert_eq!(do_it(m, "undo"), None);
        assert_eq!(do_it(m, "redo").as_deref(), Some("Done again: Jackets 2"));
        assert_eq!(m.want.items(), [200, 104]);
    }

    #[test]
    fn a_piece_takes_the_place_of_what_the_game_takes_off_for_it() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        // The game takes the shirt 201 off for the jacket 104, and not the other way round.
        *layers::CLASHES.lock().unwrap() = vec![(104, 201), (104, 9_999)];
        do_it(m, "wear\tc2\t2");
        assert_eq!(m.want.items(), [201, 101]);
        do_it(m, "try\tc1\t2");
        assert_eq!(m.trial.as_ref().map(Look::items), Some(vec![104]), "shown as it will be");
        do_it(m, "layer\tw00000068");
        assert_eq!(m.want.items(), [201, 101, 104]);
        assert!(layers::are_layered(201, 104) && !layers::are_layered(101, 104));
        do_it(m, "undo");
        do_it(m, "wear\tc1\t2");
        assert_eq!(m.want.items(), [104]);
        do_it(m, "wear\tc2\t2");
        assert_eq!(m.want.items(), [104, 201], "the shirt takes nothing off");

        // What is layered in an outfit goes into the file, and out again with the outfit.
        with_book(|b| b.lucia.of_slot_mut(SLOT).look = look(&[104, 201]));
        keep_book();
        assert_eq!(with_book(|b| b.layered.iter().map(|p| (p.over, p.under)).collect::<Vec<_>>()), [(104, 201)]);
        layers::CLASHES.lock().unwrap().clear();
        keep_book();
        assert_eq!(with_book(|b| b.layered.len()), 1, "not known at the moment");
        with_book(|b| b.lucia.forget(SLOT));
        keep_book();
        assert_eq!(with_book(|b| b.layered.len()), 0);
    }

    #[test]
    fn the_first_tab_is_the_wardrobes() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        assert_eq!(m.tabs(), ["Outfits", "Tops", "Accessories", "Wearing"]);
        let rows = |m: &Menu| m.rows().iter().map(|l| (l.name.clone(), l.kind)).collect::<Vec<_>>();
        let own = |all: &[(&str, char)]| all.iter().map(|(n, k)| ((*n).to_owned(), *k)).collect::<Vec<_>>();
        assert_eq!(rows(m), own(&[("Naked", 'a'), ("Saved Outfits", 'p'), ("In the Trunk", 'p'), ("Purchased Outfits", 'p'), ("Game Outfits", 'p')]));
        assert!(line(m, "pbought").contains("\tPurchased Outfits\t1\t"));
        do_it(m, "page\tpbought");
        assert!(state(m).contains("\npage\tPurchased Outfits\norder\t1\n"));
        assert_eq!(rows(m), own(&[("Piece 0000", 'f')]));
        do_it(m, "page\tpgames");
        assert_eq!(rows(m), own(&[("Swimwear", 'f'), ("Story", 'o')]));
        assert_eq!(list(m, "c0"), "c0\t0\tLucia.Clothes34810FFC\tEveryday Sets|More\n1\tStory 1\t2\t00000390\n", "of the others not all is owned");

        do_it(m, "wear\tc0\t1");
        assert_eq!(m.want.items(), [104, 201]);
        assert!(state(m).contains("\nworn\t00000068 000000c9 00000390\n"));
        assert!(line(m, "c0").ends_with("Story\tStory 1\to\td"));
        do_it(m, "act\tk0000038e\t");
        do_it(m, "page\tpbought");
        assert_eq!((m.want.items(), line(m, "k0000038e").ends_with("\tWorn\tf\twkd")), (vec![105, 200], true));
        do_it(m, "undo");
        do_it(m, "undo");
        assert_eq!(m.want.items(), [200, 101]);

        do_it(m, "page\tpsaved");
        assert!(state(m).contains("\npage\tSaved Outfits\n"));
        assert_eq!(rows(m), own(&[("Outfit 1", 'f'), ("Empty", 'f')]));
        assert!(line(m, "ofd375f91").contains("\tEmpty\tSave Current Outfit\tf\te"));
        do_it(m, "tab\t0");
        assert_eq!(rows(m).len(), 5);
        do_it(m, "act\txbare\t");
        assert!(m.want.0.is_empty());
    }

    #[test]
    fn outfits_stay_in_the_order_they_are_dragged_into() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        let ids = |m: &Menu| m.rows().iter().map(|l| l.row.id()).collect::<Vec<_>>();
        let slots = m.saved.iter().map(|s| s.slot).collect::<Vec<_>>();
        assert_eq!(do_it(m, "move\toe251a9c6\t1"), None, "no page is open");
        do_it(m, "page\tpgames");
        assert_eq!(ids(m), ["o44a72b72", "c0"]);
        do_it(m, "move\tc0\t0");
        assert_eq!(ids(m), ["c0", "o44a72b72"]);
        do_it(m, "move\tc0\t9");
        assert_eq!(ids(m), ["o44a72b72", "c0"], "not past the end");
        do_it(m, "move\tc0\t0");
        // An empty place stays last and cannot be moved.
        do_it(m, "page\tpsaved");
        do_it(m, "move\tofd375f91\t0");
        assert_eq!(ids(m), ["oe251a9c6", "ofd375f91"]);
        m.saved.iter_mut().find(|s| s.slot == FREE).unwrap().look = Some(look(&[200]));
        do_it(m, "move\tofd375f91\t0");
        assert_eq!(ids(m), ["ofd375f91", "oe251a9c6"]);
        assert!(line(m, "ofd375f91").ends_with("d"));
        // One that is away for a while has its place when it is back.
        m.saved.iter_mut().find(|s| s.slot == FREE).unwrap().look = None;
        assert_eq!(ids(m), ["oe251a9c6", "ofd375f91"]);
        m.saved.iter_mut().find(|s| s.slot == FREE).unwrap().look = Some(look(&[200]));
        assert_eq!(ids(m), ["ofd375f91", "oe251a9c6"]);
        do_it(m, "page\tpgames");
        assert_eq!(ids(m), ["c0", "o44a72b72"], "each page has its own");
        assert_eq!(m.saved.iter().map(|s| s.slot).collect::<Vec<_>>(), slots, "nothing moves in the game");
        with_book(|b| b.lucia.order.clear());
    }

    #[test]
    fn what_is_looked_at_is_not_worn() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        let trial = |m: &Menu| m.trial.as_ref().map(Look::items);
        for (row, want) in [
            ("c1\t2", Some(vec![200, 104])),
            ("c0\t1", Some(vec![104, 201])),
            ("w000000c9", Some(vec![201, 101])),
            ("c1\t1", None), // it is on already
            ("oe251a9c6", Some(vec![104, 201])),
            ("k0000038e", Some(vec![105, 200])),
            ("psaved", None),
            ("ofd375f91", None),
            ("c1\t9", None),
            ("k0000038e", Some(vec![105, 200])),
            ("", None),
        ] {
            do_it(m, &format!("try\t{row}"));
            assert_eq!(trial(m), want, "{row}");
            assert_eq!(m.want.items(), [200, 101], "{row}");
        }
        assert!(m.undo.is_empty());
        do_it(m, "try\tc1\t2");
        do_it(m, "wear\tc1\t2");
        assert_eq!((trial(m), m.want.items()), (None, vec![200, 104]));
        do_it(m, "try\tc1\t3");
        m.close(false, 0);
        assert_eq!((trial(m), m.want.items()), (None, vec![200, 104]), "leaving keeps what is worn");
    }

    #[test]
    fn only_owned_clothes_are_listed_until_everything_is_asked_for() {
        let _g = alone();
        let mut h = Heap::default();
        // 100, 102, 103 and 201 are in the wardrobe's list only. 201 is in a saved outfit too.
        let owned = HashSet::from([101, 104, 105, 200, 300]);
        let m = &mut Menu::new(CharacterSlot::Lucia, 1, 1, wardrobe(&mut h), kits(), None, Some(owned), saved(), look(&[200, 101]), 0);
        let own = vec![vec![], vec![101, 104, 105], vec![200], vec![300], vec![]];
        assert_eq!(m.stock, own);
        do_it(m, "find\tt-shirts 2");
        assert!(!state(m).contains("\nr\t"));
        do_it(m, "tab\t9");
        assert_eq!(line(m, "xall"), "r\txall\t3\tClothes\tShow All Clothing\tOFF\tt\t");

        do_it(m, "step\txall\t1");
        assert!(line(m, "xall").contains("\tON\t"));
        assert_eq!(m.stock, [vec![911, 912, 913], vec![100, 101, 102, 103, 104, 105], vec![200, 201], vec![300], vec![]]);
        assert_eq!(list(m, "c1").lines().count(), 7);
        do_it(m, "find\tt-shirts 2");
        assert_eq!(state(m).lines().filter(|l| l.starts_with("r\t")).count(), 1);
        do_it(m, "wear\tc1\t1");
        assert_eq!(m.want.items(), [200, 100]);

        // Off again: the search forgets it, and what is worn keeps its place.
        do_it(m, "step\txall\t1");
        assert!(!state(m).contains("\nr\t"));
        assert_eq!(m.stock, [vec![], vec![100, 101, 104, 105], vec![200], vec![300], vec![]]);
        assert!(list(m, "c1").starts_with("c1\t1\t"));

        // A saved outfit with a piece that is not owned.
        do_it(m, "act\toe251a9c6\twear");
        assert_eq!((&m.stock[0], &m.stock[2]), (&vec![912], &vec![200, 201]));
        for _ in 0..3 {
            m.name_ahead();
        }
        assert_eq!(m.named, 8);
    }

    #[test]
    fn hidden_underwear_leaves_the_look_and_comes_back() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        do_it(m, "tab\t3");
        assert_eq!(line(m, "xunderwear"), "r\txunderwear\t3\tClothes\tHide Underwear\tOFF\tt\t");
        // 200 stands for a bra that the game put on.
        m.games.insert(200);
        assert_eq!(m.own_part().items(), [101], "no part of the outfit");
        m.hide_underwear(true, 0);
        assert!(line(m, "xunderwear").contains("\tON\t"));
        assert_eq!(m.want.items(), [101]);
        do_it(m, "act\txback\t");
        assert_eq!(m.want.items(), [101], "no way back brings it");
        m.hide_underwear(false, 0);
        assert_eq!((m.want.items(), m.own_part().items()), (vec![200, 101], vec![101]));

        // Put on by hand it is the player's, and stays.
        m.hide_underwear(true, 0);
        do_it(m, "step\tw000000c8\t1");
        assert_eq!(m.own_part().items(), [101, 200]);
        m.hide_underwear(false, 0);
        m.hide_underwear(true, 0);
        assert_eq!(m.want.items(), [101, 200]);
    }

    #[test]
    fn without_the_games_list_only_worn_and_saved_clothes_are_listed() {
        let _g = alone();
        let mut h = Heap::default();
        let m = Menu::new(CharacterSlot::Lucia, 1, 1, wardrobe(&mut h), kits(), None, None, saved(), look(&[200, 101]), 0);
        assert_eq!(m.stock, [vec![912], vec![101, 104], vec![200, 201], vec![], vec![]]);
    }

    #[test]
    fn every_visit_to_the_wardrobe_counts_from_its_own_start() {
        let v = &mut None;
        assert_eq!(visit(v, 1_000, false), None);
        assert_eq!((visit(v, 5_000, true), visit(v, 5_500, true)), (Some(0), Some(500)));
        assert_eq!((visit(v, 5_600, false), visit(v, 5_700, true)), (None, Some(700)), "a page changed");
        assert_eq!(visit(v, 9_000, true), Some(4_000), "the game stood still for a while");
        assert_eq!(visit(v, 9_100, false), None);
        assert!(v.is_some());
        assert_eq!(visit(v, 10_100, false), None);
        assert!(v.is_none());
        assert_eq!(visit(v, 300_000, true), Some(0), "the next visit");
    }

    #[test]
    fn a_shop_that_reads_the_wardrobes_list_is_no_wardrobe() {
        // As in the logs of 2026-12-25: at home the tabs are up 0.1 s before the wardrobe counts as open.
        assert!(has_tabs(100_500, 440, 100_000) && has_tabs(100_500, 440, 100_200));
        assert!(!has_tabs(100_500, 440, 0), "never at a wardrobe in this game");
        assert!(!has_tabs(900_500, 440, 100_000), "at home before, now in a shop");
        let shop = 0x3A7D_C748;
        assert!(is_shops_look(true, true, shop));
        assert!(!is_shops_look(false, true, shop), "the wardrobe reads its list before its page is up");
        assert!(!is_shops_look(true, false, shop), "a shop's list that was read with no page up");
        assert!(!is_shops_look(true, true, CAT_WARDROBE_LUCIA) && !is_shops_look(true, true, 0));
    }

    #[test]
    fn pieces_go_off_and_on_again() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        do_it(m, "tab\t3");
        do_it(m, "step\tw000000c8\t1\t1");
        assert_eq!(m.want.items(), [101]);
        let pieces = |m: &Menu| m.rows().iter().filter(|l| matches!(l.row, Row::Wear(_))).map(|l| (l.row, l.value.clone())).collect::<Vec<_>>();
        assert_eq!(pieces(m), [(Row::Wear(101), "ON".to_owned())], "what is off is not listed as worn");
        do_it(m, "undo");
        assert!(m.want.is_same(&m.start));
        assert_eq!(pieces(m).len(), 2);
        do_it(m, "act\txbare\t");
        assert!(m.want.0.is_empty());
        do_it(m, "act\txback\t");
        assert!(m.want.is_same(&m.start));
    }

    #[test]
    fn the_search_finds_pieces() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        do_it(m, "find\tShirts 2");
        assert_eq!(state(m).lines().filter(|l| l.starts_with("r\t")).collect::<Vec<_>>(), ["r\tw000000c9\t1\tT-Shirts\tT-Shirts 2\tOFF\tt\t"]);
        do_it(m, "find\tstory");
        assert_eq!(m.rows().iter().map(|l| l.row).collect::<Vec<_>>(), [Row::Category(0), Row::Kit(912)]);
        do_it(m, "find\toutfit");
        assert!(line(m, "oe251a9c6").contains("Saved Outfits\tOutfit 1"));
        do_it(m, "tab\t0");
        assert!(m.search.is_empty());
    }

    #[test]
    fn outfits_are_worn_saved_named_and_deleted() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        do_it(m, "page\tpgames");
        assert!(line(m, "o44a72b72").contains("Outfits\tSwimwear\t1 piece\tf\trd"));
        do_it(m, "page\tpsaved");
        assert_eq!(line(m, "oe251a9c6"), "r\toe251a9c6\t0\tSaved Outfits\tOutfit 1\t2 pieces\tf\td");
        do_it(m, "act\toe251a9c6\twear");
        assert_eq!(m.want.items(), [104, 201]);
        assert!(line(m, "oe251a9c6").ends_with("\tWorn\tf\twd"));

        // A new one waits for the player to wear it, then goes to the free slot under the typed name.
        do_it(m, "wear\tc2\t1");
        assert_eq!(do_it(m, "act\tofd375f91\tnew:Beach Day"), None);
        assert!(m.job.is_none() && m.save.is_some());
        assert!(state(m).contains("busy\tSaving\n"));
        assert!(do_it(m, "act\toe251a9c6\tdelete").unwrap().starts_with("One moment"));
        m.player.dressed = true;
        assert_eq!(m.tick_save(1_100), None);
        let (id, job, _) = m.job.clone().unwrap();
        assert_eq!(job, Job::Save { slot: FREE, label: outfits::NAME_LABELS, number: 0 });
        assert!(state(m).contains(&format!("job\t{id} save fd375f91 bebea000 0\n")));
        assert_eq!(do_it(m, &format!("done\t{}\t1", id + 1)), None, "not this one");
        assert_eq!(do_it(m, &format!("done\t{id}\t1")).as_deref(), Some("Saved: Beach Day."));
        assert!(line(m, "ofd375f91").contains("Beach Day\tWorn"));
        assert_eq!(with_book(|b| b.lucia.of_slot(FREE).unwrap().look.items()), m.want.items());
        assert_eq!(lookup_game_text(outfits::NAME_LABELS).as_deref(), Some("Beach Day"));
        assert!(do_it(m, "act\txnew\t").unwrap().starts_with("Every slot is full"));

        // The same name again gets a number.
        do_it(m, "act\toe251a9c6\tname:Beach Day");
        let (id, job, _) = m.job.clone().unwrap();
        assert_eq!(job, Job::Name { slot: SLOT, label: outfits::NAME_LABELS, number: 1 });
        assert_eq!(do_it(m, &format!("done\t{id}\t1")).as_deref(), Some("It is Beach Day 2 now."));

        do_it(m, "act\tofd375f91\tdelete");
        let id = m.job.as_ref().unwrap().0;
        assert_eq!(do_it(m, &format!("done\t{id}\t0\tno room")).as_deref(), Some("That did not work: the game refused"));
        do_it(m, "act\tofd375f91\tdelete");
        let id = m.job.as_ref().unwrap().0;
        assert_eq!(do_it(m, &format!("done\t{id}\t1")).as_deref(), Some("Deleted: Beach Day."));
        assert!(line(m, "ofd375f91").contains("\tEmpty\tSave Current Outfit\tf\te"));
        assert_eq!(with_book(|b| b.lucia.saved.len()), 0);

        // The wardrobe's own rows are only worn and saved over.
        for what in ["delete", "trunk", "name:X", "new:X"] {
            do_it(m, &format!("act\to44a72b72\t{what}"));
            assert!(m.job.is_none() && m.trunk.is_none());
        }
        // No answer from the script.
        do_it(m, "act\toe251a9c6\tdelete");
        assert!(m.tick_save(1_000 + JOB_MS + 1).unwrap().contains("outfit_menu.luau"));
    }

    #[test]
    fn only_one_outfit_is_worn() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        let worn = |m: &mut Menu| {
            let mut all = Vec::new();
            for page in ["page\tpgames", "page\tpbought", "page\tpsaved"] {
                do_it(m, page);
                all.extend(m.rows().iter().filter(|l| l.flags.contains('w')).map(|l| l.row));
            }
            all
        };
        let swim = 0x44A7_2B72;
        let set = |m: &mut Menu, slot: u32, look: &Look| m.saved.iter_mut().find(|s| s.slot == slot).unwrap().look = Some(look.clone());
        // The same clothes in a saved outfit, in one of the wardrobe's rows and in a ready-made outfit.
        let story = m.outfit(SLOT).unwrap().look.clone().unwrap();
        set(m, swim, &story);
        do_it(m, "wear\tc0\t1");
        assert_eq!(m.want.items(), story.items());
        assert_eq!((worn(m), m.worn_kit()), (vec![], Some(0x390)), "the ready-made one was chosen");
        do_it(m, &format!("act\to{swim:08x}\twear"));
        assert_eq!((worn(m), m.worn_kit()), (vec![Row::Outfit(swim)], None));
        do_it(m, "act\toe251a9c6\twear");
        assert_eq!((worn(m), m.worn_kit()), (vec![Row::Outfit(SLOT)], None));
        // Nobody chose: the first one.
        (m.from, m.kit) = (None, None);
        assert_eq!(worn(m), [Row::Outfit(SLOT)]);
        // As on 2026-12-25: two bare outfits. Undressed by hand it is neither of them.
        set(m, swim, &Look::default());
        set(m, SLOT, &Look::default());
        do_it(m, "act\txbare\t");
        assert_eq!(worn(m), []);
        do_it(m, &format!("act\to{swim:08x}\twear"));
        assert_eq!(worn(m), [Row::Outfit(swim)]);
    }

    #[test]
    fn a_mask_belongs_to_an_outfit() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        do_it(m, "page\tpsaved");
        assert!(list(m, "me251a9c6").starts_with("me251a9c6\t0\tLucia.Clothes50F178C2\t\n0\tWhichever I Put On\n1\tMasks 1\t"));
        assert!(do_it(m, "pick\tme251a9c6\t1").unwrap().starts_with("Outfit 1 goes with Masks 1."));
        assert!(line(m, "oe251a9c6").ends_with("\t2 pieces, own mask\tf\tmd"));
        assert!(list(m, "me251a9c6").starts_with("me251a9c6\t1\t"));

        let worn = |items: &[(u32, u32)]| {
            items.iter().map(|&(item, slot)| clothes::WornPiece { item, variant: 1, slot }).collect::<Vec<_>>()
        };
        let (top, mask) = (clothes::FULL_NAKED_STRIP[0], clothes::MASK_SLOTS[0]);
        let steps = |items: &[(u32, u32)]| {
            with_book(|b| mask_steps(&b.lucia, &worn(items))).map(|s| s.map(|s| (s.item, s.add)))
        };
        assert_eq!(steps(&[(104, top), (201, top), (77, mask)]), Some([(77, false), (300, true)]));
        assert_eq!(steps(&[(104, top), (201, top), (300, mask)]), None, "it is on");
        assert_eq!(steps(&[(104, top), (201, top)]), None, "no mask is worn");
        assert_eq!(steps(&[(104, top), (77, mask)]), None, "another outfit");
        assert_eq!(steps(&[(104, top), (201, top), (OWN_HOOD, 1), (77, mask)]), None);
        do_it(m, "pick\tme251a9c6\t0");
        assert_eq!(steps(&[(104, top), (201, top), (77, mask)]), None);
    }

    #[test]
    fn the_game_has_the_last_word() {
        let _g = alone();
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        do_it(m, "wear\tc1\t2");
        let said = m.accept(&look(&[104, 105]), 0).unwrap();
        assert_eq!(said, "The game does not put T-Shirts 1 on with the rest. The game keeps Jackets 3 on.");
        assert_eq!(m.want.items(), [104, 105]);

        // The same, but the game had no clothes for the piece at all.
        do_it(m, "wear\tc2\t2");
        clothes::note_refused(201, true);
        let said = m.accept(&look(&[104, 105]), 0).unwrap();
        assert_eq!(said, "The game did not load T-Shirts 2 this time. Restart the game to wear it.");
        clothes::note_refused(201, false);
    }

    #[test]
    fn steps_take_off_first_and_leave_the_rest_alone() {
        let steps = dress_steps(&look(&[1, 2, 7]), &look(&[2, 3]), &|i| i == 7);
        assert_eq!(steps.iter().map(|s| (s.item, s.add)).collect::<Vec<_>>(), [(1, false), (3, true)]);
        let own = |i: u32| i == 9;
        assert!(is_dressed(&look(&[2, 1, 9]), &look(&[1, 2]), &own));
        assert!(!is_dressed(&look(&[1, 2, 8]), &look(&[1, 2]), &own));
        assert!(!is_dressed(&look(&[1]), &look(&[1, 2]), &own));
    }

    /// With RACEMENU_SAMPLES set to a folder, what the menu would be sent is written there, for the tests of its pages.
    #[test]
    fn samples_for_the_pages() {
        let _g = alone();
        let Ok(dir) = std::env::var("RACEMENU_SAMPLES") else { return };
        let mut h = Heap::default();
        let m = &mut menu(&mut h);
        do_it(m, "pick\tme251a9c6\t1");
        do_it(m, "wear\tc1\t2");
        let write = |name: String, text: String| std::fs::write(std::path::Path::new(&dir).join(name), text).unwrap();
        for t in 0..m.tabs().len() {
            do_it(m, &format!("tab\t{t}"));
            write(format!("outfit-{t}.txt"), format!("open\t1\nnotice\t0 \n{}", state(m)));
        }
        breast_support::tests::forget(&[200]);
        breast_support::tests::support(200, 0.5);
        do_it(m, &format!("tab\t{}", m.tabs().len() - 1));
        write("outfit-worn-top.txt".to_owned(), format!("open\t1\nnotice\t0 \n{}", state(m)));
        do_it(m, "page\tp000000c8");
        do_it(m, "set\ts000000c8.1\t0.5");
        ["Sports Bra", "Tight Crop Top", "Loose Shirt"].iter().for_each(|n| _ = do_it(m, &format!("act\tn000000c8\t{n}")));
        do_it(m, "set\ts000000c8.2\t0.25");
        write("outfit-presets.txt".to_owned(), list(m, "b000000c8"));
        write("outfit-shape.txt".to_owned(), format!("open\t1\nnotice\t0 \n{}", state(m)));
        breast_support::tests::forget(&[200]);
        do_it(m, "page\tpsaved");
        write("outfit-saved.txt".to_owned(), format!("open\t1\nnotice\t0 \n{}", state(m)));
        do_it(m, "page\tpgames");
        write("outfit-games.txt".to_owned(), format!("open\t1\nnotice\t0 \n{}", state(m)));
        do_it(m, "page\tpbought");
        write("outfit-bought.txt".to_owned(), format!("open\t1\nnotice\t0 \n{}", state(m)));
        write("outfit-list.txt".to_owned(), list(m, "c1"));
        write("outfit-story.txt".to_owned(), list(m, "c0"));
        write("outfit-masks.txt".to_owned(), list(m, "me251a9c6"));
        do_it(m, "find\tjackets");
        write("outfit-find.txt".to_owned(), format!("open\t1\nnotice\t0 \n{}", state(m)));
    }
}
