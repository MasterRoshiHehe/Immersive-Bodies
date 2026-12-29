//! Hides the underwear that the game puts on Lucia or Jason by itself, for as long as the player wants, so that the skin
//! shows below the clothes: for skin textures that bring underwear of their own.
//!
//! What the player picks stays on, underwear too. The game does not say who put a piece on, so: swimwear, open tops and
//! all that the game's own wardrobe offers stay while they are worn openly ([`KEEP`]). The game also wears such pieces by
//! itself (plain swim briefs below dresses and trousers, a bandeau below an open shirt): below clothes they go too,
//! unless they are the player's pick. Of the rest only what is known to be the game's goes: its own bra and undies,
//! which no wardrobe names, and a bra or undies that it put on by itself along with one piece of clothing, whenever that
//! piece is worn. Anything else (what only another mod's wardrobe offers) is the player's and shows, however it came:
//! when it is unclear, showing it is the better mistake. The game's undies on a bare lower body are the player's too:
//! the game puts them only below clothes. Nothing is put on instead, and what was taken off comes back when the setting
//! is switched off.
//!
//! The wardrobe also puts a cropped tank top on with an open jacket when nothing is worn below it. That one goes too,
//! unless the player wore it before the jacket or picks it afterwards. Some outer pieces also take a one-piece off, and
//! then the game adds that top and a bottom: the top goes here too, and a swimsuit or bodysuit stays on instead of both
//! ([`one_piece_back`]).
//!
//! With swimsuits, shorts, skirts and jackets it also puts the bra worn last back on. So a bra is the player's pick only
//! for as long as they wear it, and one that came along with a piece is no pick while that piece is worn. A jacket that
//! the game would take off for a swimsuit or bodysuit picked after it stays on ([`jacket_back`]).
//!
//! The player can also keep a bottom layer of their own: the pieces worn in the underwear slots at that moment. They take
//! the place of the game's underwear and fill the slots that are empty, while a pick of the player goes before them.
//!
//! A look put together in the outfit menu is the player's own work, piece by piece. While it is worn nothing of it goes, and
//! with Hide Underwear on all underwear that it does not have does.
//!
//! Nothing here submits a request. The ped scan and the preview merge ask for steps and send them with their own.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use body_core::outfits::LeadOutfits;
use body_core::{CharacterSlot, HiddenUnderwear, PickedWith, UnderwearConfig, UnderwearPiece};

use crate::underwear_keep::{BANDEAUS, KEEP, OFFERED_BOTTOMS};
use crate::wardrobe_naked::{self as clothes, Step, WornPiece};

/// Bras, undies, and the plain top the game itself puts below clothes.
const SLOTS: [u32; 3] = [0xA997_270C, 0x768B_C00A, 0x3459_6CE1];

const BRAS: u32 = SLOTS[0];
const UNDIES: u32 = SLOTS[1];

/// Cover the upper body: T-shirts, tank tops, sweatshirts, sweaters.
const TOPS: [u32; 4] = [0xB717_4333, 0x3F50_F104, 0x690F_FEE0, 0x1F46_FAEE];
/// Can be open in front: shirts, hoodies, jackets, body warmers, coats, vests, other tops.
const OPEN_TOPS: [u32; 7] =
    [0x1B3E_549C, 0x70D4_BE6A, 0xB82D_0DBA, 0xAC64_1C9A, 0xE06D_30CE, 0x485E_E834, 0x96B7_9275];
/// Pants, shorts, skirts.
const BOTTOMS: [u32; 3] = [0x1D4C_528A, 0x9173_11A8, 0xA0E3_AB7F];
/// Dresses, full body clothes, jumpsuits, overalls, rompers, bodysuits.
const ONE_PIECES: [u32; 7] =
    [0xE067_789F, 0xA292_6F9B, 0xAC82_AD6B, 0x8024_7D56, 0xA90A_E93C, 0xBCFE_AD6C, 0xF2A8_5059];
const BASE_BOTTOMS: u32 = 0x4E34_7DC1;
const SWIMSUITS: u32 = 0x1FA3_2872;

/// The bra below nearly all of Lucia's outfits. No wardrobe offers it.
const GAME_BRA: u32 = 0x4940_0CA6;
/// Worn below dresses, skirts, trousers and robes, without a name in the game. Leonida Outfitters offers them too: see
/// [`is_picked_game_undies`].
const GAME_UNDIES: [u32; 4] = [0x4110_2F7B, 0xAD9D_1171, 0xE675_6D72, 0xE78D_82F5];

/// Those of them that are bikini bottoms (black, white).
const BIKINI_CUTS: [u32; 2] = [0xAD9D_1171, 0xE78D_82F5];

/// One-pieces that go below an outer piece: swimsuits and bodysuits.
const BELOW_OUTER: [u32; 2] = [SWIMSUITS, 0xF2A8_5059];
/// The cropped tank top that the game puts on Lucia below an outer piece when nothing else is there.
pub(crate) const GAME_TOP: u32 = 0x18CD_978D;

/// Underwear and the game's own base layer (its bra, undies and cropped top). These are the business of this module,
/// Hide Underwear on or off, so the default clothes guard in `saved_look` leaves them where the game puts them, but
/// for a cropped top that a fill adds.
pub(crate) fn is_base_layer(item: u32, slot: u32) -> bool {
    SLOTS.contains(&slot) || item == GAME_TOP || item == GAME_BRA || GAME_UNDIES.contains(&item)
}

const MAX_KNOWN: usize = 64;

const TRIES: u8 = 8;
/// Between two rounds of tries, and how long a ped must stay right before the count starts over.
const PAUSE_MS: u64 = 10_000;

struct Retry {
    ped: usize,
    tries: u8,
    last: u64,
}

struct State {
    cfg: UnderwearConfig,
    retry: Vec<Retry>,
    /// What the player wore last, per lead.
    player: [Vec<WornPiece>; 2],
    /// A wardrobe or shop was open since the player's look was noted outside.
    from_menu: bool,
    look_ms: u64,
    /// The clothes logged last, per lead and for player and preview.
    logged: [Vec<u32>; 4],
    /// Mask and hair last seen, by the same index as `logged`.
    logged_mask: [Option<String>; 4],
    log_lines: u32,
    /// The looks from the outfit menu, per lead.
    own: [LeadOutfits; 2],
    /// The piece of clothing that last came alone in the wardrobe, per lead, and when.
    single: [Option<(WornPiece, u64)>; 2],
}

impl State {
    fn new(cfg: UnderwearConfig) -> Self {
        State {
            cfg,
            retry: Vec::new(),
            player: Default::default(),
            from_menu: false,
            look_ms: 0,
            logged: Default::default(),
            logged_mask: Default::default(),
            log_lines: 0,
            own: Default::default(),
            single: [None; 2],
        }
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// The player was seen dressed. Losing everything after that is the game's shower; wearing nothing but hidden underwear
/// is the player's own choice.
static SEEN_DRESSED: AtomicBool = AtomicBool::new(false);
/// When the player's saved outfit was last put on; 0 never.
static LOADED_MS: AtomicU64 = AtomicU64::new(0);
/// Until then the ped can still wear the game's default clothes it was made with.
const LOAD_SETTLES_MS: u64 = 3_000;

fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(s.get_or_insert_with(|| State::new(UnderwearConfig::default())))
}

pub(crate) fn set_config(mut cfg: UnderwearConfig) {
    for c in [&mut cfg.lucia, &mut cfg.jason] {
        // Files of older versions hold it as a pick.
        c.picked.retain(|&i| i != GAME_BRA);
    }
    let mut all = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = all.as_mut() else {
        *all = Some(State::new(cfg));
        return;
    };
    // From another program only the switches count: what was taken off is known better here.
    switch(&mut s.cfg.lucia, cfg.lucia.hidden);
    switch(&mut s.cfg.jason, cfg.jason.hidden);
    s.retry.clear();
}

/// The looks that the player put together in the outfit menu.
pub(crate) fn set_own_looks(slot: CharacterSlot, looks: LeadOutfits) {
    with_state(|s| {
        s.own[usize::from(slot == CharacterSlot::Jason)] = looks;
        s.retry.clear();
    });
}

/// The pieces of the own look that is worn, if one is. Masks, underwear and the game's base layer may differ.
fn own_look(looks: &LeadOutfits, worn: &[WornPiece], slot_of: impl Fn(u32) -> Option<u32>) -> Option<Vec<u32>> {
    let is_loose = |i: u32| {
        let slot = worn.iter().find(|p| p.item == i).map(|p| p.slot).or_else(|| slot_of(i)).unwrap_or(0);
        is_base_layer(i, slot) || clothes::is_mask_slot(slot)
    };
    let items: Vec<u32> = worn
        .iter()
        .filter(|p| p.item != 0 && (clothes::FULL_NAKED_STRIP.contains(&p.slot) || clothes::is_mask_slot(p.slot)))
        .map(|p| p.item)
        .collect();
    looks.own_look(&items, is_loose).map(|l| l.items())
}

/// Whether the game's underwear in this slot has to go.
fn is_managed(c: &HiddenUnderwear, slot: u32) -> bool {
    c.hidden || c.layer.iter().any(|l| l.slot == slot)
}

/// Switching it on starts afresh: what is worn then counts as the game's.
fn switch(c: &mut HiddenUnderwear, on: bool) {
    if on && !c.hidden && c.layer.is_empty() {
        c.forced.clear();
        c.picked.clear();
        c.fill.clear();
        c.came.clear();
    }
    c.hidden = on;
}

pub(crate) fn is_hidden(slot: CharacterSlot) -> bool {
    with_state(|s| s.cfg.of(slot).is_some_and(|c| c.hidden))
}

/// Whether the ped scan has anything to look after.
pub(crate) fn active(slot: CharacterSlot) -> bool {
    with_state(|s| {
        let own = &s.own[usize::from(slot == CharacterSlot::Jason)];
        own.last.is_some()
            || !own.saved.is_empty()
            || s.cfg.of(slot).is_some_and(|c| c.hidden || !c.removed.is_empty() || !c.layer.is_empty())
    })
}

pub(crate) fn layer_len(slot: CharacterSlot) -> usize {
    with_state(|s| s.cfg.of(slot).map_or(0, |c| c.layer.len()))
}

/// Takes what is worn in the underwear slots as the bottom layer, or gives an existing one up; what is worn stays on.
/// Returns how many pieces the layer has now.
pub(crate) fn toggle_layer(slot: CharacterSlot, worn: &[WornPiece]) -> usize {
    let cfg = with_state(|s| {
        if let Some(c) = s.cfg.of_mut(slot) {
            set_layer(c, worn);
        }
        s.retry.clear();
        s.cfg.clone()
    });
    crate::state::save_underwear(&cfg);
    let layer = cfg.of(slot).map_or(&[][..], |c| &c.layer);
    tracing::info!("vi_body [underwear]: {slot:?} bottom layer {layer:08x?}");
    layer.len()
}

fn set_layer(c: &mut HiddenUnderwear, worn: &[WornPiece]) {
    if !c.layer.is_empty() {
        c.layer.clear();
        return;
    }
    if !c.hidden {
        c.forced.clear();
        c.picked.clear();
    }
    c.layer = worn
        .iter()
        .filter(|p| p.item != 0 && SLOTS.contains(&p.slot))
        .map(|p| UnderwearPiece { item: p.item, variant: p.variant, slot: p.slot })
        .collect();
}

pub(crate) fn toggle(slot: CharacterSlot) {
    let cfg = with_state(|s| {
        if let Some(c) = s.cfg.of_mut(slot) {
            switch(c, !c.hidden);
        }
        s.retry.clear();
        s.cfg.clone()
    });
    crate::state::save_underwear(&cfg);
}

/// Whether a piece in a look that the game saved (`look`: all its items) is there only because the game put it on: its
/// own bra, or its own undies below clothes. When in doubt the piece is the player's.
pub(crate) fn is_known_forced(slot: CharacterSlot, item: u32, look: &[u32]) -> bool {
    let worn: Vec<WornPiece> = look
        .iter()
        .map(|&i| WornPiece { item: i, variant: 0, slot: crate::hair_makeup::item_def_slot_pub(i).unwrap_or(0) })
        .collect();
    with_state(|s| s.cfg.of(slot).is_some_and(|c| is_known_forced_in(c, item, &worn)))
}

fn is_known_forced_in(c: &HiddenUnderwear, item: u32, look: &[WornPiece]) -> bool {
    !c.picked.contains(&item) && (item == GAME_BRA || (GAME_UNDIES.contains(&item) && !is_bare_below(look)))
}

/// The undies in `worn` that the player chose, not the game. When in doubt they are the player's.
pub(crate) fn chosen_lower(slot: CharacterSlot, worn: &[WornPiece]) -> Option<u32> {
    with_state(|s| {
        let own = own_look(&s.own[usize::from(slot == CharacterSlot::Jason)], worn, crate::hair_makeup::item_def_slot_pub);
        let c = HiddenUnderwear { own, ..s.cfg.of(slot)?.clone() };
        chosen_lower_in(&c, worn)
    })
}

fn chosen_lower_in(c: &HiddenUnderwear, worn: &[WornPiece]) -> Option<u32> {
    let is_theirs = |p: &WornPiece| match &c.own {
        Some(own) if own.contains(&p.item) => true,
        _ => c.layer.iter().any(|l| l.item == p.item) || !(is_forced(c, p, worn, None) || is_known_forced_in(c, p.item, worn)),
    };
    worn.iter().find(|p| p.item != 0 && p.slot == UNDIES && is_theirs(p)).map(|p| p.item)
}

/// What was taken off last and comes back when underwear is shown again.
pub(crate) fn taken_off(slot: CharacterSlot) -> Vec<UnderwearPiece> {
    with_state(|s| s.cfg.of(slot).map_or_else(Vec::new, |c| c.removed.clone()))
}

/// The player took these off themselves, so they do not come back.
pub(crate) fn give_up(slot: CharacterSlot, items: &[u32]) {
    let changed = with_state(|s| {
        let c = s.cfg.of_mut(slot)?;
        let before = c.removed.len();
        c.removed.retain(|r| !items.contains(&r.item));
        (c.removed.len() != before).then(|| s.cfg.clone())
    });
    if let Some(cfg) = changed {
        crate::state::save_underwear(&cfg);
    }
}

fn is_the_games(item: u32) -> bool {
    item == GAME_BRA || GAME_UNDIES.contains(&item)
}

fn is_bandeau(item: u32) -> bool {
    BANDEAUS.binary_search(&item).is_ok()
}

fn is_kept(item: u32) -> bool {
    KEEP.binary_search(&item).is_ok()
}

/// Whether this piece, which could be worn openly, serves as underwear in this look.
fn is_below_clothes(p: &WornPiece, worn: &[WornPiece]) -> bool {
    let wears = |slots: &[u32]| worn.iter().any(|w| w.item != 0 && slots.contains(&w.slot));
    if p.slot != UNDIES {
        return wears(&TOPS)
            || wears(&ONE_PIECES)
            || wears(&[SWIMSUITS])
            || (is_bandeau(p.item) && wears(&OPEN_TOPS));
    }
    wears(&BOTTOMS)
        || wears(&ONE_PIECES)
        // A shirt with nothing below it but briefs that no wardrobe names: underwear, no bikini.
        || (OFFERED_BOTTOMS.binary_search(&p.item).is_err()
            && (wears(&TOPS) || wears(&OPEN_TOPS) || wears(&[BASE_BOTTOMS])))
}

/// Slots that make an outfit what it is; shoes and accessories may change without that.
fn is_outfit_slot(slot: u32) -> bool {
    TOPS.contains(&slot) || OPEN_TOPS.contains(&slot) || BOTTOMS.contains(&slot) || ONE_PIECES.contains(&slot) || slot == SWIMSUITS
}

/// The tops, bottoms and one-pieces in `worn`, sorted: what tells one outfit from another.
fn outer(worn: &[WornPiece]) -> Vec<u32> {
    let mut list: Vec<u32> =
        worn.iter().filter(|p| p.item != 0 && is_outfit_slot(p.slot)).map(|p| p.item).collect();
    list.sort_unstable();
    list.dedup();
    list
}

/// Notes each picked piece of underwear that is worn, with the clothes around it, so that the same outfit brings it
/// back as the player's when it is worn again from a saved outfit or a wardrobe row.
fn note_outfits(c: &mut HiddenUnderwear, worn: &[WornPiece]) {
    let with = outer(worn);
    let picked: Vec<u32> = worn
        .iter()
        .filter(|p| p.item != 0 && SLOTS.contains(&p.slot) && c.picked.contains(&p.item))
        .map(|p| p.item)
        .collect();
    for item in picked {
        // The newest last: the oldest goes first when the list is full.
        c.outfits.retain(|o| !(o.item == item && o.with == with));
        if c.outfits.len() >= MAX_KNOWN {
            c.outfits.remove(0);
        }
        c.outfits.push(PickedWith { item, with: with.clone() });
    }
}

/// Underwear the player takes off while the rest of the outfit stays is no part of it any more.
fn drop_outfits(c: &mut HiddenUnderwear, before: &[WornPiece], after: &[WornPiece]) {
    if after.is_empty() || outer(before) != outer(after) {
        return;
    }
    let with = outer(after);
    for p in before.iter().filter(|p| p.item != 0 && SLOTS.contains(&p.slot) && !has(after, p.item)) {
        c.outfits.retain(|o| !(o.item == p.item && o.with == with));
    }
}

/// Whether `p` came back with the very clothes it was picked with.
fn picked_with(c: &HiddenUnderwear, p: &WornPiece, worn: &[WornPiece]) -> bool {
    c.outfits.iter().any(|o| o.item == p.item) && {
        let with = outer(worn);
        c.outfits.iter().any(|o| o.item == p.item && o.with == with)
    }
}

/// A whole outfit arrives (a saved outfit or wardrobe row put on, a load, a respawn): underwear that comes back with
/// the clothes it was picked with is a pick again, for as long as it is worn. Not for one piece changed in the
/// wardrobe, where the game puts the bra worn last back on by itself.
fn revive_picks(c: &mut HiddenUnderwear, worn: &[WornPiece]) -> Vec<u32> {
    let back: Vec<u32> = worn
        .iter()
        .filter(|p| p.item != 0 && SLOTS.contains(&p.slot) && !c.picked.contains(&p.item) && picked_with(c, p, worn))
        .map(|p| p.item)
        .collect();
    for &item in &back {
        note(&mut c.picked, item);
        c.forced.retain(|&f| f != item);
    }
    back
}

/// `new` is the piece that the player is looking at right now.
fn is_forced(c: &HiddenUnderwear, p: &WornPiece, worn: &[WornPiece], new: Option<u32>) -> bool {
    if let Some(own) = &c.own {
        return c.hidden && p.item != 0 && is_base_layer(p.item, p.slot) && !own.contains(&p.item);
    }
    if p.item == 0
        || new == Some(p.item)
        || !SLOTS.contains(&p.slot)
        || c.picked.contains(&p.item)
        || c.layer.iter().any(|l| l.item == p.item)
    {
        return false;
    }
    if is_kept(p.item) {
        // The game's own looks wear these below clothes too (swim briefs below trousers, a bandeau below an open shirt).
        // A bottom layer alone gives way to them.
        return c.hidden && is_below_clothes(p, worn);
    }
    // Of the rest only what is known to be the game's goes: its own bra and undies, and a bra that it put back on with
    // a piece of clothing that is worn now. Anything else (pieces that only another mod's wardrobe offers) is the
    // player's choice and shows.
    (is_the_games(p.item) || came_with_worn(c, p.item, worn)) && is_managed(c, p.slot)
}

/// Whether the game once put `item` on by itself together with a piece that is worn now.
fn came_with_worn(c: &HiddenUnderwear, item: u32, worn: &[WornPiece]) -> bool {
    c.came.iter().any(|&[i, with]| i == item && has(worn, with))
}

/// The game puts its undies below dresses, skirts, trousers and tops, never on a body with no clothes over it. There
/// they are the player's, however they came: a saved outfit, a wardrobe row, the trunk, another mod's menu.
fn is_bare_below(worn: &[WornPiece]) -> bool {
    let wears = |slots: &[u32]| worn.iter().any(|w| w.item != 0 && slots.contains(&w.slot));
    !wears(&BOTTOMS) && !wears(&ONE_PIECES) && !wears(&TOPS) && !wears(&OPEN_TOPS) && !wears(&[SWIMSUITS, BASE_BOTTOMS])
}

/// The game's undies worn on a bare lower body become a pick, for as long as they are worn. Not the game's own left
/// behind when the clothes over them come off: those were below clothes in `before`, the look just before.
fn revive_bare_undies(c: &mut HiddenUnderwear, before: &[WornPiece], worn: &[WornPiece]) -> Vec<u32> {
    let left_behind = |item: u32| has(before, item) && !is_bare_below(before);
    let back: Vec<u32> = worn
        .iter()
        .filter(|p| {
            p.item != 0
                && p.slot == UNDIES
                && GAME_UNDIES.contains(&p.item)
                && !c.picked.contains(&p.item)
                && is_bare_below(worn)
                && !left_behind(p.item)
        })
        .map(|p| p.item)
        .collect();
    for &item in &back {
        note(&mut c.picked, item);
        c.forced.retain(|&f| f != item);
    }
    back
}

/// Both ways a whole outfit brings underwear back as the player's.
fn revive_all(c: &mut HiddenUnderwear, before: &[WornPiece], worn: &[WornPiece]) -> Vec<u32> {
    let mut back = revive_picks(c, worn);
    back.extend(revive_bare_undies(c, before, worn));
    back
}

fn removals(c: &HiddenUnderwear, worn: &[WornPiece], new: Option<u32>) -> Vec<Step> {
    worn.iter()
        .filter(|p| is_forced(c, p, worn, new))
        .map(|p| Step { item: p.item, variant: p.variant, add: false })
        .collect()
}

/// Puts the bottom layer into the slots that are empty once `gone` is off. Not on a lead with nothing on: that is the
/// game's shower.
fn layer_steps(c: &HiddenUnderwear, worn: &[WornPiece], gone: &[Step], exists: &impl Fn(u32) -> bool) -> Vec<Step> {
    if c.own.is_some() || !clothes::has_any_garment_piece(worn) {
        return Vec::new();
    }
    let filled = |slot: u32| {
        worn.iter().any(|p| p.item != 0 && p.slot == slot && !gone.iter().any(|g| g.item == p.item))
    };
    c.layer
        .iter()
        .filter(|l| !filled(l.slot) && exists(l.item))
        .map(|l| Step { item: l.item, variant: l.variant, add: true })
        .collect()
}

fn note(list: &mut Vec<u32>, item: u32) {
    if !list.contains(&item) {
        if list.len() >= MAX_KNOWN {
            list.remove(0);
        }
        list.push(item);
    }
}

fn remember(c: &mut HiddenUnderwear, worn: &[WornPiece], new: Option<u32>) {
    let forced: Vec<_> = worn.iter().filter(|p| is_forced(c, p, worn, new)).collect();
    for p in forced {
        // What an own look goes without says nothing about other looks.
        if c.own.is_none() {
            note(&mut c.forced, p.item);
        }
        c.removed.retain(|r| r.slot != p.slot);
        c.removed.push(UnderwearPiece { item: p.item, variant: p.variant, slot: p.slot });
    }
}

/// Same as [`remember`] for a look that is only shown: a later look with it is no pick then. Swimwear and the like may
/// be picked after it was seen in an outfit.
fn note_seen(c: &mut HiddenUnderwear, worn: &[WornPiece], new: Option<u32>) {
    if c.own.is_some() {
        return;
    }
    let seen: Vec<_> = worn
        .iter()
        .filter(|p| is_forced(c, p, worn, new) && (!is_kept(p.item) || is_bandeau(p.item)))
        .map(|p| p.item)
        .collect();
    seen.into_iter().for_each(|i| note(&mut c.forced, i));
}

fn has(worn: &[WornPiece], item: u32) -> bool {
    worn.iter().any(|w| w.item == item)
}

/// Clothes and accessories in `after` that are not in `before`.
fn added<'a>(before: &'a [WornPiece], after: &'a [WornPiece]) -> impl Iterator<Item = &'a WornPiece> {
    after.iter().filter(|p| p.item != 0 && clothes::FULL_NAKED_STRIP.contains(&p.slot) && !has(before, p.item))
}

/// Whether `after` is what the game makes of a one-piece in `before` when an outer piece takes its place: nothing new but
/// that piece, the game's own top, and underwear and a bottom. An outfit brings shoes or a top of its own.
fn one_piece_made_way(before: &[WornPiece], after: &[WornPiece]) -> bool {
    let one_piece = |p: &WornPiece| p.slot == SWIMSUITS || ONE_PIECES.contains(&p.slot);
    let new: Vec<_> = added(before, after).collect();
    before.iter().any(|p| p.item != 0 && one_piece(p))
        && !after.iter().any(|p| p.item != 0 && one_piece(p))
        && new.iter().filter(|p| OPEN_TOPS.contains(&p.slot)).count() == 1
        && new.iter().any(|p| p.item == GAME_TOP)
        && new.iter().all(|p| {
            p.item == GAME_TOP || [&OPEN_TOPS[..], &SLOTS, &BOTTOMS].iter().any(|slots| slots.contains(&p.slot))
        })
}

/// The tops in `after` that came by themselves, each with the open jacket or shirt they came with.
fn fillers(c: &HiddenUnderwear, before: &[WornPiece], after: &[WornPiece]) -> Vec<[u32; 2]> {
    let open: Vec<_> = after.iter().enumerate().filter(|(_, p)| OPEN_TOPS.contains(&p.slot)).collect();
    if c.own.is_some() || !c.hidden || before.is_empty() || open.is_empty() {
        return Vec::new();
    }
    let only_tops =
        added(before, after).all(|p| TOPS.contains(&p.slot) || OPEN_TOPS.contains(&p.slot) || SLOTS.contains(&p.slot));
    let nothing_below = !before.iter().any(|b| TOPS.contains(&b.slot) || ONE_PIECES.contains(&b.slot));
    let made_way = one_piece_made_way(before, after);
    let mut list = Vec::new();
    for (at, top) in after.iter().enumerate().filter(|(_, p)| p.item != 0 && TOPS.contains(&p.slot)) {
        for &(i, jacket) in &open {
            let pair = [top.item, jacket.item];
            let known = c.fill.contains(&pair);
            let came = if has(before, top.item) {
                i > at && has(before, jacket.item) && known
            } else if has(before, jacket.item) {
                // The game lists such a top ahead of a jacket that is worn already, and the player's pick behind it.
                i > at && nothing_below && (only_tops || known)
            } else {
                (only_tops && nothing_below) || (made_way && top.item == GAME_TOP)
            };
            if came {
                list.push(pair);
            }
        }
    }
    list
}

/// Steps that keep a swimsuit or bodysuit on below an outer piece that the game would take it off for, in place of the
/// top and bottom that the game adds then. The game's own list of clothes takes both: only its wardrobe parts them.
fn one_piece_back(c: &HiddenUnderwear, before: &[WornPiece], after: &[WornPiece], exists: impl Fn(u32) -> bool) -> Vec<Step> {
    let Some(suit) = before.iter().find(|p| p.item != 0 && BELOW_OUTER.contains(&p.slot)) else { return Vec::new() };
    if c.own.is_some() || !c.hidden || !one_piece_made_way(before, after) || !exists(suit.item) {
        return Vec::new();
    }
    let back = Step { item: suit.item, variant: suit.variant, add: true };
    let instead = added(before, after).filter(|p| !OPEN_TOPS.contains(&p.slot));
    instead.map(|p| Step { item: p.item, variant: p.variant, add: false }).chain([back]).collect()
}

/// Steps that keep an open jacket or shirt on when a swimsuit or bodysuit is picked after it: the game takes the jacket
/// off then, although it lets both be worn the other way round ([`one_piece_back`]). Only for one piece changed in the
/// wardrobe: a whole outfit (a wardrobe row) brings its own top.
fn jacket_back(c: &HiddenUnderwear, before: &[WornPiece], after: &[WornPiece], exists: impl Fn(u32) -> bool) -> Vec<Step> {
    let one_piece = |p: &WornPiece| p.slot == SWIMSUITS || ONE_PIECES.contains(&p.slot);
    if c.own.is_some() || !c.hidden || before.iter().any(|p| p.item != 0 && one_piece(p)) {
        return Vec::new();
    }
    let new: Vec<_> = added(before, after).collect();
    let suits = new.iter().filter(|p| BELOW_OUTER.contains(&p.slot)).count();
    if suits != 1 || !new.iter().all(|p| BELOW_OUTER.contains(&p.slot) || SLOTS.contains(&p.slot)) {
        return Vec::new();
    }
    before
        .iter()
        .filter(|p| p.item != 0 && OPEN_TOPS.contains(&p.slot) && !has(after, p.item) && exists(p.item))
        .map(|p| Step { item: p.item, variant: p.variant, add: true })
        .collect()
}

/// The ones known as such in a look outside the wardrobe.
fn known_fillers(c: &HiddenUnderwear, worn: &[WornPiece]) -> Vec<[u32; 2]> {
    let worn_pair = |f: &&[u32; 2]| c.own.is_none() && c.hidden && f.iter().all(|&i| has(worn, i));
    c.fill.iter().filter(worn_pair).copied().collect()
}

fn note_fillers(c: &mut HiddenUnderwear, list: &[[u32; 2]]) {
    for f in list {
        if !c.fill.contains(f) {
            if c.fill.len() >= MAX_KNOWN {
                c.fill.remove(0);
            }
            c.fill.push(*f);
        }
    }
}

fn without(list: &[[u32; 2]], worn: &[WornPiece]) -> Vec<Step> {
    worn.iter()
        .filter(|p| list.iter().any(|f| f[0] == p.item))
        .map(|p| Step { item: p.item, variant: p.variant, add: false })
        .collect()
}

/// Notes the bras and the game's own undies that a look brings along with other clothes, each with those clothes.
fn note_company(c: &mut HiddenUnderwear, before: &[WornPiece], after: &[WornPiece], late: Option<WornPiece>) {
    if !c.hidden || before.is_empty() {
        return;
    }
    // The game puts a bra back with one piece changed in the wardrobe, at once or a moment later (`late`: that piece,
    // when it came alone just before). A whole outfit brings underwear of its own.
    // The game's undies are its own below clothes anyway: noted with whole outfits too, so that they are no pick when
    // the game asks for them again.
    let single = single_piece(before, after);
    let alone = added(before, after).all(|p| SLOTS.contains(&p.slot));
    let late = late.filter(|l| single.is_none() && alone && has(after, l.item));
    let whole = single.is_none() && late.is_none();
    let partners: Vec<WornPiece> = added(before, after).copied().chain(late).collect();
    let is_new = |p: &&WornPiece| {
        ((p.slot == BRAS && !whole) || GAME_UNDIES.contains(&p.item))
            && !c.picked.contains(&p.item)
            && is_below_clothes(p, after)
    };
    let pieces: Vec<WornPiece> = added(before, after).filter(is_new).copied().collect();
    for piece in pieces {
        // Undies come with what is worn over them, not with the top of the same look.
        let goes_with =
            |p: &&WornPiece| !SLOTS.contains(&p.slot) && (piece.slot == BRAS || BOTTOMS.contains(&p.slot) || ONE_PIECES.contains(&p.slot));
        for with in partners.iter().filter(goes_with) {
            let pair = [piece.item, with.item];
            if !c.came.contains(&pair) {
                if c.came.len() >= MAX_KNOWN {
                    c.came.remove(0);
                }
                c.came.push(pair);
            }
        }
    }
}

/// Whether undies that the game also puts on by itself are the player's pick, when they are all that is new. The game adds
/// them to dresses, skirts and tops without anything below (seen in the logs), never to shorts or trousers alone or to a
/// bare body.
fn is_picked_game_undies(before: &[WornPiece], after: &[WornPiece], item: u32) -> bool {
    let wears = |slots: &[u32]| after.iter().any(|w| w.item != 0 && slots.contains(&w.slot));
    if !GAME_UNDIES.contains(&item) || wears(&ONE_PIECES) || wears(&BOTTOMS[2..]) {
        return false;
    }
    let mut went = added(after, before).filter(|p| !SLOTS.contains(&p.slot));
    if wears(&BOTTOMS[..2]) {
        return went.next().is_none();
    }
    // The bikini cuts take the place of shorts, and the game does not add those here.
    if BIKINI_CUTS.contains(&item) {
        return went.all(|p| BOTTOMS.contains(&p.slot));
    }
    went.next().is_none() && !wears(&TOPS) && !wears(&OPEN_TOPS)
}

/// A bra or one of the game's undies taken off is no pick any more: the game puts it back on with other clothes.
fn forget_picks(c: &mut HiddenUnderwear, before: &[WornPiece], now: &[WornPiece]) {
    if !now.is_empty() {
        let is_bra = |i: u32| is_bandeau(i) || GAME_UNDIES.contains(&i) || before.iter().any(|p| p.item == i && p.slot == BRAS);
        c.picked.retain(|&i| has(now, i) || !is_bra(i));
    }
}

/// The underwear that is the only thing `after` adds to the clothes in `before`. An outfit brings more, and so does a
/// shirt that the game puts something below. If other clothes went at the same time, the piece may just have come back:
/// then only what the wardrobe offers counts.
fn only_new(c: &HiddenUnderwear, before: &[WornPiece], after: &[WornPiece]) -> Option<u32> {
    if before.is_empty() {
        return None;
    }
    let openly = |p: &WornPiece| is_kept(p.item) && !is_below_clothes(p, after);
    let went = added(after, before).any(|p| !SLOTS.contains(&p.slot));
    let offered = |p: &WornPiece| {
        if p.slot == UNDIES { OFFERED_BOTTOMS.binary_search(&p.item).is_ok() } else { is_kept(p.item) && !is_bandeau(p.item) }
    };
    let came_along =
        |p: &WornPiece| is_below_clothes(p, after) && c.came.iter().any(|&[bra, with]| bra == p.item && has(after, with));
    let all: Vec<_> = added(before, after).collect();
    if let [p] = all.as_slice() {
        if is_picked_game_undies(before, after, p.item) && !came_along(p) {
            return Some(p.item);
        }
    }
    let new: Vec<_> = all.into_iter().filter(|p| !is_the_games(p.item) && !came_along(p)).collect();
    let unknown: Vec<_> = new.iter().filter(|p| !c.forced.contains(&p.item)).copied().collect();
    match (unknown.as_slice(), new.as_slice()) {
        ([p], _) if SLOTS.contains(&p.slot) && (!went || offered(p)) => Some(p.item),
        // Known from another look, but now by itself and in the open.
        ([], [p]) if SLOTS.contains(&p.slot) && !went && openly(p) => Some(p.item),
        // Or below clothes that it did not come with.
        ([], [p]) if p.slot == BRAS && !went && is_kept(p.item) => Some(p.item),
        _ => None,
    }
}

/// Follows what the player wears while a wardrobe or shop is in use: notes picks and what the game adds.
/// The one piece of clothing that `after` adds to `before`, if just one; the game's own filler top aside.
fn single_piece(before: &[WornPiece], after: &[WornPiece]) -> Option<WornPiece> {
    let mut clothes = added(before, after).filter(|p| p.item != GAME_TOP && is_outfit_slot(p.slot));
    match (clothes.next(), clothes.next()) {
        (Some(p), None) => Some(*p),
        _ => None,
    }
}

/// How long after one piece of clothing a bra or undies that come alone may still be the game's, put back with it.
const LATE_MS: u64 = 1_500;

fn follow(c: &mut HiddenUnderwear, before: &[WornPiece], after: &[WornPiece]) {
    follow_late(c, before, after, None);
}

/// [`follow`], with the piece of clothing that came alone a moment before.
fn follow_late(c: &mut HiddenUnderwear, before: &[WornPiece], after: &[WornPiece], late: Option<WornPiece>) {
    forget_picks(c, before, after);
    // First: what the game brought along is no pick.
    note_company(c, before, after, late);
    if let Some(item) = only_new(c, before, after) {
        note(&mut c.picked, item);
        c.forced.retain(|&f| f != item);
    }
    drop_outfits(c, before, after);
    note_outfits(c, after);
    let came = fillers(c, before, after);
    // A top that stays by now is the player's own.
    c.fill.retain(|f| !(has(after, f[0]) && has(after, f[1])) || came.contains(f));
    note_fillers(c, &came);
    remember(c, after, None);
}

/// Steps for one ped. Remembers in `c` what is taken off, and forgets it once the player has it back.
fn plan(
    c: &mut HiddenUnderwear,
    worn: &[WornPiece],
    new: Option<u32>,
    player_outside: bool,
    exists: impl Fn(u32) -> bool,
) -> Vec<Step> {
    remember(c, worn, new);
    let mut steps = removals(c, worn, new);
    steps.extend(layer_steps(c, worn, &steps, &exists));
    if c.hidden {
        return steps;
    }
    // Something else in the slot by now is the player's own choice and stays.
    let filled = |slot: u32| worn.iter().any(|p| p.item != 0 && p.slot == slot);
    if player_outside {
        let layer = &c.layer;
        c.removed.retain(|r| !filled(r.slot) || layer.iter().any(|l| l.slot == r.slot));
    }
    let back = c.removed.iter().filter(|r| !is_managed(c, r.slot) && !filled(r.slot) && exists(r.item));
    steps.extend(back.map(|r| Step { item: r.item, variant: r.variant, add: true }));
    steps
}

impl State {
    /// Logs the clothes when they change, with what of them is hidden.
    fn log_look(&mut self, slot: CharacterSlot, worn: &[WornPiece], is_player: bool, gone: &[Step]) {
        const MAX_LINES: u32 = 400;
        let clothes: Vec<_> =
            worn.iter().filter(|p| p.item != 0 && clothes::FULL_NAKED_STRIP.contains(&p.slot)).collect();
        let items: Vec<u32> = clothes.iter().map(|p| p.item).collect();
        let at = usize::from(slot == CharacterSlot::Jason) * 2 + usize::from(is_player);
        let mask = crate::hair_makeup::mask_and_hair(worn);
        if self.logged_mask[at] != mask && self.log_lines < MAX_LINES {
            self.log_lines += 1;
            let now = mask.as_deref().unwrap_or("no mask on");
            tracing::info!("vi_body [mask]: {slot:?} player={is_player} {now}");
            self.logged_mask[at] = mask;
        }
        let last = &mut self.logged[at];
        if *last == items || self.log_lines >= MAX_LINES {
            return;
        }
        *last = items;
        self.log_lines += 1;
        let list: Vec<_> = clothes
            .iter()
            .map(|p| {
                let hides = gone.iter().any(|s| !s.add && s.item == p.item);
                format!("{:08x}:{:08x}{}", p.slot, p.item, if hides { " HIDES" } else { "" })
            })
            .collect();
        tracing::info!("vi_body [underwear]: {slot:?} player={is_player} wears [{}]", list.join(", "));
    }

    /// The game or another mod may insist: never argue without a pause.
    fn may_try(&mut self, ped: usize, wanted: bool, now: u64) -> bool {
        let at = match self.retry.iter().position(|r| r.ped == ped) {
            Some(at) => at,
            None if !wanted => return false,
            None => {
                self.retry.truncate(7);
                self.retry.insert(0, Retry { ped, tries: 0, last: now });
                0
            }
        };
        let r = &mut self.retry[at];
        if now.saturating_sub(r.last) >= PAUSE_MS {
            r.tries = 0;
        }
        if !wanted || r.tries >= TRIES {
            return false;
        }
        r.tries += 1;
        r.last = now;
        if r.tries == TRIES {
            tracing::warn!("vi_body [underwear]: it does not stay as asked on ped={ped:#x}, pausing");
        }
        true
    }
}

/// Adds this feature's steps for a lead's ped to `steps`, and drops others that would put the underwear on again.
pub(crate) fn extend_steps(
    slot: CharacterSlot,
    ped: usize,
    worn: &[WornPiece],
    is_player: bool,
    now: u64,
    steps: &mut Vec<Step>,
) {
    if worn.is_empty() || clothes::is_naked_shown() {
        return;
    }
    let player_outside = is_player && !crate::wardrobe_studio::in_wardrobe();
    let (mut mine, now_set, save) = with_state(|s| {
        let at = usize::from(slot == CharacterSlot::Jason);
        let Some(c) = s.cfg.of_mut(slot) else { return (Vec::new(), HiddenUnderwear::default(), None) };
        c.own = own_look(&s.own[at], worn, crate::hair_makeup::item_def_slot_pub);
        let before = c.clone();
        if !is_player {
            forget_picks(c, &[], &s.player[at]);
        }
        let new = if is_player { None } else { only_new(c, &s.player[at], worn) };
        let shown = if is_player { Vec::new() } else { fillers(c, &s.player[at], worn) };
        if player_outside {
            if s.from_menu && c.hidden {
                follow(c, &s.player[at], worn);
            }
            if c.hidden && c.own.is_none() {
                let back = revive_all(c, &s.player[at], worn);
                if !back.is_empty() {
                    tracing::info!("vi_body [underwear]: {slot:?} the player's again: {back:08x?}");
                }
                if !just_loaded(now) {
                    note_outfits(c, worn);
                }
            }
            s.from_menu = false;
            s.player[at] = worn.to_vec();
        }
        let mut mine = plan(c, worn, new, player_outside, clothes::item_def_exists);
        let tops = if is_player { known_fillers(c, worn) } else { shown };
        mine.extend(without(&tops, worn));
        let (now_set, changed) = (c.clone(), *c != before);
        s.log_look(slot, worn, is_player, &mine);
        (mine, now_set, changed.then(|| s.cfg.clone()))
    });
    let managed = now_set.hidden || !now_set.layer.is_empty() || now_set.own.is_some();
    if managed {
        steps.retain(|x| {
            let slot = crate::hair_makeup::item_def_slot_pub(x.item).unwrap_or(0);
            !x.add || !is_forced(&now_set, &WornPiece { item: x.item, variant: x.variant, slot }, worn, None)
        });
    }
    crate::outfitters::keep_hidden_steps(slot, worn, &mut mine);
    if let Some(cfg) = save {
        crate::state::save_underwear(&cfg);
    }
    if !with_state(|s| s.may_try(ped, !mine.is_empty(), now)) {
        if !managed && !mine.is_empty() {
            // A piece the game will not put on again is given up instead of asked for for ever.
            let cfg = with_state(|s| {
                if let Some(c) = s.cfg.of_mut(slot) {
                    c.removed.clear();
                }
                s.cfg.clone()
            });
            crate::state::save_underwear(&cfg);
        }
        return;
    }
    if player_outside && now_set.hidden && now_set.layer.is_empty() {
        let left: Vec<_> =
            worn.iter().copied().filter(|p| !mine.iter().any(|s| !s.add && s.item == p.item)).collect();
        if !clothes::has_any_garment_piece(&left) {
            SEEN_DRESSED.store(false, Ordering::Release);
        }
    }
    let list: Vec<_> = mine.iter().map(|s| format!("{}{:08x}", if s.add { '+' } else { '-' }, s.item)).collect();
    tracing::info!("vi_body [underwear]: {slot:?} ped={ped:#x} player={is_player} [{}]", list.join(", "));
    for s in mine {
        if !steps.iter().any(|x| x.item == s.item && x.add == s.add) {
            steps.push(s);
        }
    }
}

/// Steps for a look the wardrobe or a shop is about to show, so that the underwear is not even seen there. `for_player`: the look goes on to the player.
pub(crate) fn preview_steps(slot: CharacterSlot, worn: &[WornPiece], for_player: bool) -> Vec<Step> {
    if clothes::is_naked_shown() {
        return Vec::new();
    }
    let (mine, save) = with_state(|s| {
        let at = usize::from(slot == CharacterSlot::Jason);
        let own = own_look(&s.own[at], worn, crate::hair_makeup::item_def_slot_pub);
        let Some(c) = s.cfg.of_mut(slot).filter(|c| own.is_some() || c.hidden || !c.layer.is_empty()) else {
            return (Vec::new(), None);
        };
        c.own = own;
        let before = c.clone();
        forget_picks(c, &[], &s.player[at]);
        let new = only_new(c, &s.player[at], worn);
        let back = if for_player && c.own.is_none() { revive_all(c, &s.player[at], worn) } else { Vec::new() };
        if !back.is_empty() {
            tracing::info!("vi_body [underwear]: {slot:?} the player's again: {back:08x?}");
        }
        note_company(c, &s.player[at], worn, None);
        if for_player {
            remember(c, worn, new);
        } else {
            note_seen(c, worn, new);
        }
        let came = fillers(c, &s.player[at], worn);
        note_fillers(c, &came);
        let changed = *c != before;
        let mut steps = one_piece_back(c, &s.player[at], worn, clothes::item_def_exists);
        if !steps.is_empty() {
            tracing::info!("vi_body [underwear]: {slot:?} keeps the one-piece {:08x?}", steps.last().map(|s| s.item));
        }
        if !for_player {
            let jackets = jacket_back(c, &s.player[at], worn, clothes::item_def_exists);
            if !jackets.is_empty() {
                tracing::info!("vi_body [underwear]: {slot:?} keeps the jacket {:08x?}", jackets.iter().map(|s| s.item).collect::<Vec<_>>());
            }
            steps.extend(jackets);
        }
        steps.extend(removals(c, worn, new));
        steps.extend(without(&came, worn));
        steps.extend(layer_steps(c, worn, &steps, &clothes::item_def_exists));
        (steps, changed.then(|| s.cfg.clone()))
    });
    if let Some(cfg) = save {
        crate::state::save_underwear(&cfg);
    }
    mine
}

/// A wardrobe or clothing shop is open.
pub(crate) fn menu_open() {
    with_state(|s| s.from_menu = true);
}

pub(crate) fn look_due(now: u64) -> bool {
    with_state(|s| {
        let due = now.saturating_sub(s.look_ms) >= 300;
        if due {
            s.look_ms = now;
        }
        due
    })
}

/// The player's own look while the wardrobe is open. Nothing is taken off here: that follows when it closes.
pub(crate) fn note_player_look(slot: CharacterSlot, worn: &[WornPiece]) {
    if worn.is_empty() || clothes::is_naked_shown() {
        return;
    }
    let save = with_state(|s| {
        let at = usize::from(slot == CharacterSlot::Jason);
        if s.player[at] == worn {
            return None;
        }
        let own = own_look(&s.own[at], worn, crate::hair_makeup::item_def_slot_pub);
        let c = s.cfg.of_mut(slot).filter(|c| c.hidden)?;
        c.own = own;
        let before = c.clone();
        let now = crate::now_ms();
        let late = s.single[at].filter(|&(_, at_ms)| now.saturating_sub(at_ms) <= LATE_MS).map(|(p, _)| p);
        if let Some(p) = single_piece(&s.player[at], worn) {
            s.single[at] = Some((p, now));
        }
        follow_late(c, &s.player[at], worn, late);
        s.player[at] = worn.to_vec();
        let changed = *c != before;
        if c.picked != before.picked {
            tracing::info!("vi_body [underwear]: {slot:?} picked {:08x?}", c.picked.last());
        }
        s.log_look(slot, worn, true, &[]);
        changed.then(|| s.cfg.clone())
    });
    if let Some(cfg) = save {
        crate::state::save_underwear(&cfg);
    }
}

/// Tells a shower (the game took everything off) from a lead who wears nothing over the hidden underwear.
pub(crate) fn bare_by_choice(slot: CharacterSlot, worn: &[WornPiece]) -> bool {
    if clothes::has_any_garment_piece(worn) {
        if just_loaded(crate::now_ms()) {
            return false;
        }
        SEEN_DRESSED.store(true, Ordering::Release);
        return false;
    }
    let wants_nothing_on = with_state(|s| {
        s.own[usize::from(slot == CharacterSlot::Jason)].last.as_ref().is_some_and(|l| l.0.is_empty())
    });
    (is_hidden(slot) || wants_nothing_on) && !SEEN_DRESSED.load(Ordering::Acquire)
}

/// The saved outfit is being put on the player: the clothes seen before it say nothing.
pub(crate) fn note_loaded() {
    LOADED_MS.store(crate::now_ms().max(1), Ordering::Release);
    start_over();
}

pub(crate) fn just_loaded(now: u64) -> bool {
    settling(LOADED_MS.load(Ordering::Acquire), now)
}

/// How long ago the saved outfit was put on the player.
pub(crate) fn since_load(now: u64) -> Option<u64> {
    let at = LOADED_MS.load(Ordering::Acquire);
    (at != 0).then(|| now.saturating_sub(at))
}

fn settling(loaded: u64, now: u64) -> bool {
    loaded != 0 && now.saturating_sub(loaded) < LOAD_SETTLES_MS
}

/// The wardrobe is open or a new player ped is there: what is worn next is where the lead starts from.
pub(crate) fn start_over() {
    SEEN_DRESSED.store(false, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRA: u32 = SLOTS[0];
    const BASETOP: u32 = SLOTS[2];
    const SHORTS: u32 = 0x9173_11A8;
    const TIGHTS: u32 = 0x4E34_7DC1;

    fn w(item: u32, slot: u32) -> WornPiece {
        WornPiece { item, variant: 5, slot }
    }
    fn steps(c: &mut HiddenUnderwear, worn: &[WornPiece], outside: bool) -> Vec<(u32, bool)> {
        plan(c, worn, None, outside, |_| true).iter().map(|x| (x.item, x.add)).collect()
    }

    /// A whole outfit is put on the player.
    fn worn_again(c: &mut HiddenUnderwear, worn: &[WornPiece]) -> Vec<(u32, bool)> {
        revive_all(c, &[], worn);
        steps(c, worn, true)
    }

    fn picks(c: &mut HiddenUnderwear, before: &[WornPiece], after: &[WornPiece]) {
        if let Some(i) = only_new(c, before, after) {
            note(&mut c.picked, i);
        }
    }

    #[test]
    fn the_chosen_undies_are_told_from_the_games() {
        let (jeans, game, thong) = (w(4, BOTTOMS[0]), w(GAME_UNDIES[0], UNDIES), w(70, UNDIES));
        let mut c = HiddenUnderwear::default();
        assert_eq!(chosen_lower_in(&c, &[jeans, game]), None, "the game's own below jeans");
        assert_eq!(chosen_lower_in(&c, &[jeans, thong]), Some(70));
        assert_eq!(chosen_lower_in(&c, &[jeans]), None);
        assert_eq!(chosen_lower_in(&c, &[game]), Some(GAME_UNDIES[0]), "with nothing over them they are the player's");
        c.picked.push(GAME_UNDIES[0]);
        assert_eq!(chosen_lower_in(&c, &[jeans, game]), Some(GAME_UNDIES[0]));
        c.picked.clear();
        c.own = Some(vec![4, GAME_UNDIES[0]]);
        assert_eq!(chosen_lower_in(&c, &[jeans, game]), Some(GAME_UNDIES[0]), "part of an own look");
    }

    #[test]
    fn a_picked_g_string_comes_back_with_its_saved_outfit() {
        const SHOES: u32 = 0xD7C6_BADD;
        const SHADES: u32 = 0xD49A_5421;
        const HOODIES: u32 = 0x70D4_BE6A;
        let g = w(0xAD9D_1171, UNDIES);
        let (shoes, shades) = (w(0x5845_B63A, SHOES), w(0xAA43_93DC, SHADES));
        let mut c = HiddenUnderwear { hidden: true, picked: vec![g.item], ..Default::default() };
        // Worn as picked, then saved into a row.
        note_outfits(&mut c, &[g, shoes, shades]);
        // Shoes and glasses don't make an outfit: they may change.
        assert_eq!(c.outfits, vec![PickedWith { item: g.item, with: vec![] }]);
        note_outfits(&mut c, &[shades, g, shoes]);
        assert_eq!(c.outfits.len(), 1, "noted once");
        // Taken off for something else: no pick any more.
        forget_picks(&mut c, &[g, shoes, shades], &[shoes, shades]);
        assert!(c.picked.is_empty());
        // The row is worn again: it stays, in any order.
        assert!(worn_again(&mut c, &[shades, shoes, g]).is_empty());
        assert!(!c.forced.contains(&g.item));
        assert!(c.picked.contains(&g.item), "a pick again while worn");
        c.picked.clear();
        assert!(worn_again(&mut c, &[g, w(9, SHOES)]).is_empty(), "other shoes");
        c.picked.clear();
        // The same G-string with clothes it was never picked with is the game's again.
        let hoodie = w(0x1BE2_FD88, HOODIES);
        assert_eq!(worn_again(&mut c, &[g, w(1, 0x1D4C_528A)]), vec![(g.item, false)]);
        assert_eq!(worn_again(&mut c, &[g, shoes, shades, hoodie]), vec![(g.item, false)]);
        // Only picks are noted.
        let bra = w(0x4940_0CA6, BRA);
        note_outfits(&mut c, &[bra, shoes]);
        assert!(c.outfits.iter().all(|o| o.item != bra.item));
    }

    #[test]
    fn a_pick_with_a_dress_stays_with_that_dress_until_taken_off() {
        const DRESS: u32 = ONE_PIECES[0];
        let (g, dress, other) = (w(0xAD9D_1171, UNDIES), w(0x0D2E_5500, DRESS), w(0x0D2E_5501, DRESS));
        let mut c = HiddenUnderwear { hidden: true, picked: vec![g.item], ..Default::default() };
        note_outfits(&mut c, &[dress, g]);
        assert_eq!(c.outfits, vec![PickedWith { item: g.item, with: vec![dress.item] }]);
        c.picked.clear();
        assert!(worn_again(&mut c, &[g, dress]).is_empty(), "the saved dress brings it");
        c.picked.clear();
        assert_eq!(worn_again(&mut c, &[g, other]), vec![(g.item, false)], "another dress does not");
        // Taken off in the wardrobe with the dress kept on: it is no part of that outfit any more.
        c.picked.push(g.item);
        follow(&mut c, &[dress, g], &[dress]);
        assert!(c.outfits.is_empty());
        assert_eq!(worn_again(&mut c, &[g, dress]), vec![(g.item, false)]);
    }

    #[test]
    fn the_games_undies_with_nothing_over_them_are_the_players() {
        const SHOES: u32 = 0xD7C6_BADD;
        const PANTS: u32 = 0x1D4C_528A;
        let (g, shoes, pants, tee) = (w(0xAD9D_1171, UNDIES), w(0x5845_B63A, SHOES), w(1, PANTS), w(2, TOPS[0]));
        // Today's Swimwear row, saved before the list existed, still marked as the game's: it stays.
        let mut c = HiddenUnderwear { hidden: true, forced: vec![g.item], ..Default::default() };
        assert!(worn_again(&mut c, &[g, shoes]).is_empty());
        assert!(c.picked.contains(&g.item) && !c.forced.contains(&g.item));
        // Taken off for trousers: no pick any more, and below trousers the game's.
        forget_picks(&mut c, &[g, shoes], &[shoes, pants]);
        assert!(!c.picked.contains(&g.item));
        assert_eq!(worn_again(&mut c, &[g, shoes, pants]), [(g.item, false)]);
        // Below a top with nothing else the game puts them too, the bikini cuts as well.
        assert_eq!(worn_again(&mut c, &[g, tee]), [(g.item, false)]);
        // Outside the wardrobe too (the trunk, another mod's menu): the ped scan asks the same.
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        assert_eq!(revive_all(&mut c, &[shoes], &[g, shoes]), [g.item]);
        // The game's own left alone when the trousers over them come off: still the game's.
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        assert!(revive_all(&mut c, &[g, pants, shoes], &[g, shoes]).is_empty());
        assert_eq!(steps(&mut c, &[g, shoes], true), [(g.item, false)]);
        // After a restart: the list of picked outfits is in the file.
        follow(&mut c, &[shoes], &[shoes, g]);
        assert!(c.picked.contains(&g.item));
        follow(&mut c, &[shoes, g], &[shoes, pants]);
        let mut back: HiddenUnderwear = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert!(revive_all(&mut back, &[g, pants, shoes], &[g, shoes]).contains(&g.item), "picked with this outfit");
    }

    #[test]
    fn a_bra_the_game_puts_back_goes_but_one_in_a_whole_outfit_shows() {
        const TEAL: u32 = 0x0C77_4CDF;
        const OTHER_BRA: u32 = 0x9F9D_F32E;
        let (suit, skirt, shrug, tee) = (w(1, SWIMSUITS), w(2, BOTTOMS[2]), w(3, OPEN_TOPS[0]), w(4, TOPS[0]));
        let teal = w(TEAL, BRA);
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        // 12-25 17:07: one skirt picked, the game brings the bra worn last along.
        follow(&mut c, &[suit], &[suit, skirt, teal]);
        assert!(c.picked.is_empty());
        assert_eq!(steps(&mut c, &[skirt, teal, shrug], true), [(TEAL, false)]);
        // The same a moment later: the shrug first, the bra on its own right after.
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        follow_late(&mut c, &[tee], &[tee, shrug], None);
        follow_late(&mut c, &[tee, shrug], &[tee, shrug, teal], Some(shrug));
        assert!(c.picked.is_empty());
        assert_eq!(steps(&mut c, &[tee, shrug, teal], true), [(TEAL, false)]);
        // Picked by the player on its own, later: a pick.
        follow_late(&mut c, &[tee, shrug], &[tee, shrug, w(OTHER_BRA, BRA)], None);
        assert!(c.picked.contains(&OTHER_BRA));
        // A whole outfit (a wardrobe row, a saved outfit) with a bra that no wardrobe of the game has: it shows.
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        let row = [w(77, BRA), tee, w(5, BOTTOMS[0]), w(6, 0xD7C6_BADD)];
        follow(&mut c, &[suit], &row);
        assert!(c.came.is_empty(), "nothing learned from a whole outfit");
        assert!(steps(&mut c, &row, true).is_empty());
        // The bandeau that one-pieces bring is on the game's wardrobe list: below a one-piece it goes, from a save too.
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        assert_eq!(worn_again(&mut c, &[w(0x28D0_0594, BRA), w(8, ONE_PIECES[0])]), [(0x28D0_0594, false)]);
        // Old files: pairs that were learned from whole outfits are left behind.
        let old: HiddenUnderwear = serde_json::from_str(r#"{"hidden": true, "came": [[1, 2]]}"#).unwrap();
        assert!(old.came.is_empty());
    }

    #[test]
    fn a_jacket_stays_when_a_swimsuit_goes_on_after_it() {
        let (jacket, crop, shorts) = (w(1, OPEN_TOPS[0]), w(GAME_TOP, TOPS[0]), w(2, SHORTS));
        let (suit, body) = (w(3, SWIMSUITS), w(4, 0xF2A8_5059));
        let c = HiddenUnderwear { hidden: true, ..Default::default() };
        let back = |before: &[WornPiece], after: &[WornPiece]| -> Vec<(u32, bool)> {
            jacket_back(&c, before, after, |_| true).iter().map(|s| (s.item, s.add)).collect()
        };
        assert_eq!(back(&[jacket, crop, shorts], &[suit]), [(1, true)]);
        assert_eq!(back(&[jacket], &[body, w(5, BRA)]), [(1, true)]);
        // Taken off on purpose, a whole row with other things, or a dress: left as it is.
        assert!(back(&[jacket, shorts], &[shorts]).is_empty());
        assert!(back(&[jacket, shorts], &[suit, w(6, 0xD7C6_BADD)]).is_empty());
        assert!(back(&[jacket], &[w(7, ONE_PIECES[0])]).is_empty());
        assert!(back(&[jacket, w(8, SWIMSUITS)], &[suit]).is_empty(), "a one-piece was on already");
        let off = HiddenUnderwear::default();
        assert!(jacket_back(&off, &[jacket], &[suit], |_| true).is_empty());
    }

    #[test]
    fn the_outfit_menu_tells_the_games_underwear_in_a_saved_look() {
        let g = 0xAD9D_1171;
        let (bra, previewed) = (w(GAME_BRA, BRA), w(0x9F9D_F32E, BRA));
        let (gs, pants, shoes) = (w(g, UNDIES), w(1, BOTTOMS[0]), w(2, 0xD7C6_BADD));
        let mut c = HiddenUnderwear { hidden: true, forced: vec![previewed.item, g], ..Default::default() };
        assert!(is_known_forced_in(&c, GAME_BRA, &[bra, pants]));
        assert!(!is_known_forced_in(&c, previewed.item, &[previewed, pants]), "only looked at: kept");
        assert!(!is_known_forced_in(&c, g, &[gs, shoes]), "nothing over it: kept");
        assert!(is_known_forced_in(&c, g, &[gs, pants]), "below trousers: the game's");
        c.picked.push(g);
        assert!(!is_known_forced_in(&c, g, &[gs, shoes]) && !is_known_forced_in(&c, g, &[gs, pants]));
    }

    #[test]
    fn the_list_of_picked_outfits_keeps_the_newest() {
        let mut c = HiddenUnderwear { hidden: true, picked: vec![7], ..Default::default() };
        for i in 0..(MAX_KNOWN as u32 + 5) {
            note_outfits(&mut c, &[w(7, UNDIES), w(100 + i, 0x1D4C_528A)]);
        }
        assert_eq!(c.outfits.len(), MAX_KNOWN);
        assert_eq!(c.outfits.last().unwrap().with, vec![100 + MAX_KNOWN as u32 + 4]);
        assert_eq!(c.outfits[0].with, vec![105]);
        let old: HiddenUnderwear = serde_json::from_str(r#"{"hidden": true, "chosen": [7]}"#).unwrap();
        assert!(old.outfits.is_empty(), "files from before keep working");
    }

    #[test]
    fn clothes_seen_right_after_loading_do_not_count() {
        assert!(!settling(0, 100));
        assert!(settling(5_000, 5_000));
        assert!(settling(5_000, 7_999));
        assert!(!settling(5_000, 8_000));
    }

    #[test]
    fn hides_the_games_underwear_only_and_every_time() {
        const BRIEFS: u32 = 0xE675_6D72;
        let mut c = HiddenUnderwear::default();
        let worn = [w(GAME_BRA, BRA), w(BRIEFS, UNDIES), w(3, BASETOP), w(4, SHORTS), w(5, TIGHTS), w(6, 77)];
        assert!(steps(&mut c, &worn, true).is_empty(), "off by default");
        c.hidden = true;
        for outside in [true, false] {
            assert_eq!(steps(&mut c, &worn, outside), [(GAME_BRA, false), (BRIEFS, false)]);
        }
        assert!(steps(&mut c, &worn[3..], true).is_empty(), "nothing is put on instead");
        // Another outfit, much later.
        assert_eq!(steps(&mut c, &[w(0x4110_2F7B, UNDIES), w(4, SHORTS)], true), [(0x4110_2F7B, false)]);
        assert_eq!(c.removed.len(), 2);
        // What no wardrobe of the game offers and the game never put on is the player's: it shows. Also when it was
        // only looked at in the wardrobe before.
        let mods = [w(1, BRA), w(2, UNDIES), w(4, SHORTS)];
        assert!(steps(&mut c, &mods, true).is_empty());
        c.forced.extend([1, 2]);
        assert!(steps(&mut c, &mods, true).is_empty());
    }

    #[test]
    fn switching_it_off_gives_it_back_unless_the_slot_is_taken() {
        const BRIEFS: u32 = 0xE675_6D72;
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        steps(&mut c, &[w(GAME_BRA, BRA), w(BRIEFS, UNDIES)], true);
        c.hidden = false;
        assert_eq!(steps(&mut c, &[w(4, SHORTS)], true), [(GAME_BRA, true), (BRIEFS, true)]);
        assert_eq!(steps(&mut c, &[w(9, BRA)], true), [(BRIEFS, true)]);
        assert!(steps(&mut c, &[w(9, BRA), w(BRIEFS, UNDIES)], true).is_empty());
        assert!(c.removed.is_empty());
    }

    #[test]
    fn swimwear_and_picked_underwear_stay() {
        const BIKINI_TOP: u32 = 0x662D_9BF7;
        const SPORTS_BRA: u32 = 0x85C1_0CD2;
        assert!(KEEP.is_sorted_by(|a, b| a < b));
        assert!(!KEEP.contains(&GAME_BRA));
        let game = w(GAME_BRA, BRA);
        let mut c = HiddenUnderwear::default();
        switch(&mut c, true);
        assert!(steps(&mut c, &[w(BIKINI_TOP, BRA), w(4, SHORTS)], true).is_empty());
        assert!(steps(&mut c, &[w(SPORTS_BRA, BRA)], true).is_empty());

        // The game's bra comes back when the bikini is taken off.
        picks(&mut c, &[w(BIKINI_TOP, BRA), w(4, SHORTS)], &[game, w(4, SHORTS)]);
        assert_eq!(steps(&mut c, &[game, w(4, SHORTS)], true), [(GAME_BRA, false)]);
        // A look with an outfit brings its own.
        picks(&mut c, &[game, w(4, SHORTS)], &[w(20, UNDIES), w(9, TOPS[0])]);
        // Undies that no wardrobe of the game has: the player's, shown.
        assert!(steps(&mut c, &[w(20, UNDIES), w(9, TOPS[0])], true).is_empty());
        // Picked, and with later outfits too. With other clothes gone at the same time it may be the game's.
        picks(&mut c, &[game, w(4, SHORTS)], &[game, w(21, UNDIES)]);
        assert!(c.picked.is_empty());
        picks(&mut c, &[game], &[game, w(21, UNDIES)]);
        assert_eq!(steps(&mut c, &[game, w(21, UNDIES)], true), [(GAME_BRA, false)]);
        assert!(steps(&mut c, &[w(21, UNDIES), w(9, TOPS[0])], true).is_empty());
        // Known as the game's: taking the picked piece off brings it back, which is no pick.
        picks(&mut c, &[w(21, UNDIES)], &[w(20, UNDIES)]);
        assert!(steps(&mut c, &[w(20, UNDIES)], true).is_empty());
        // Switching it on again starts afresh.
        switch(&mut c, false);
        switch(&mut c, true);
        assert!(steps(&mut c, &[w(21, UNDIES)], true).is_empty());
        assert_eq!(steps(&mut c, &[w(GAME_BRA, BRA), w(21, UNDIES)], true), [(GAME_BRA, false)]);
    }

    /// The look the wardrobe asks for, as [`preview_steps`] answers it.
    fn shown(c: &mut HiddenUnderwear, player: &[WornPiece], look: &[WornPiece]) -> Vec<u32> {
        forget_picks(c, &[], player);
        let new = only_new(c, player, look);
        note_company(c, player, look, None);
        note_seen(c, look, new);
        let came = fillers(c, player, look);
        note_fillers(c, &came);
        let mut gone = removals(c, look, new);
        gone.extend(without(&came, look));
        look.iter().map(|p| p.item).filter(|i| !gone.iter().any(|g| g.item == *i)).collect()
    }

    /// From the log of 2026-12-25: the pieces and their order are the game's.
    #[test]
    fn the_wardrobes_crop_top_goes_unless_it_is_picked() {
        const CROP: u32 = 0x18CD_978D;
        let shoes = w(0x92D3_D2BD, 0xD7C6_BADD);
        let (crop, jacket, racer) = (w(CROP, TOPS[1]), w(0x26AC_DD66, OPEN_TOPS[2]), w(0xA20A_9626, OPEN_TOPS[2]));
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        // Shown and worn without it, the next jacket too, and when the wardrobe asks for the same look again.
        assert_eq!(shown(&mut c, &[shoes], &[shoes, crop, jacket]), [shoes.item, jacket.item]);
        follow(&mut c, &[shoes], &[shoes, jacket]);
        assert_eq!(shown(&mut c, &[shoes, jacket], &[shoes, crop, jacket]), [shoes.item, jacket.item]);
        assert_eq!(shown(&mut c, &[shoes, jacket], &[shoes, crop, racer]), [shoes.item, racer.item]);
        // Outside, the game puts the saved look on again.
        assert_eq!(known_fillers(&c, &[shoes, crop, jacket]), [[CROP, jacket.item]]);
        assert!(known_fillers(&c, &[shoes, crop]).is_empty(), "alone it is an ordinary top");
        // It got through to the player: still not theirs when the wardrobe closes.
        follow(&mut c, &[shoes], &[shoes, crop, jacket]);
        follow(&mut c, &[shoes, crop, jacket], &[shoes, crop, jacket]);
        assert_eq!(known_fillers(&c, &[shoes, crop, jacket]).len(), 1);
        // Picked with the jacket on: the game lists it behind the jacket.
        assert_eq!(shown(&mut c, &[shoes, jacket], &[shoes, jacket, crop]).len(), 3);
        follow(&mut c, &[shoes, jacket], &[shoes, jacket, crop]);
        assert!(known_fillers(&c, &[shoes, crop, jacket]).is_empty());
        // Worn first, then a jacket over it.
        shown(&mut c, &[shoes], &[shoes, crop, racer]);
        assert_eq!(shown(&mut c, &[shoes], &[shoes, crop]).len(), 2);
        follow(&mut c, &[shoes], &[shoes, crop]);
        assert_eq!(shown(&mut c, &[shoes, crop], &[shoes, crop, racer]).len(), 3);
        follow(&mut c, &[shoes, crop], &[shoes, crop, racer]);
        assert!(known_fillers(&c, &[shoes, crop, racer]).is_empty());
        // A whole outfit keeps its own top, and nothing happens while the setting is off.
        let outfit = [crop, jacket, w(5, BOTTOMS[1]), shoes];
        assert_eq!(shown(&mut c, &[shoes], &outfit).len(), 4);
        assert_eq!(shown(&mut HiddenUnderwear::default(), &[shoes], &[shoes, crop, jacket]).len(), 3);
    }

    /// From the log of 2026-12-25, 17:38 and 17:39 UTC.
    #[test]
    fn a_one_piece_stays_on_below_a_shrug_or_jacket() {
        let (net, dress) = (w(0x6ACD_0B77, SWIMSUITS), w(0x6970_846A, ONE_PIECES[0]));
        let (shrug, sports) = (w(0x7BFE_B245, OPEN_TOPS[2]), w(0x2B98_AAE7, OPEN_TOPS[2]));
        let (crop, shorts, shoes) = (w(GAME_TOP, TOPS[1]), w(0xB19A_C85A, BOTTOMS[1]), w(0x92D3_D2BD, 0xD7C6_BADD));
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        let kept = |c: &HiddenUnderwear, before: &[WornPiece], after: &[WornPiece]| -> Vec<(u32, bool)> {
            one_piece_back(c, before, after, |_| true).iter().map(|s| (s.item, s.add)).collect()
        };
        for look in [[shrug, shorts, crop], [shorts, shrug, crop], [crop, sports, shorts]] {
            // Without the crop top, whatever the order; the one-piece in place of it and the shorts.
            assert!(!shown(&mut c, &[net], &look).contains(&crop.item));
            let mut steps = kept(&c, &[net], &look);
            assert_eq!(steps.pop(), Some((net.item, true)));
            steps.sort();
            assert_eq!(steps, [(crop.item, false), (shorts.item, false)]);
        }
        // A dress does not go below a jacket, but the crop top goes all the same.
        assert!(kept(&c, &[dress], &[shrug, shorts, crop]).is_empty());
        assert_eq!(shown(&mut c, &[dress], &[shrug, shorts, crop]), [shrug.item, shorts.item]);
        // Outfits, jackets the game itself puts over it, and all else while the setting is off.
        let tee = w(5, TOPS[0]);
        for look in [&[crop, shrug, shorts, shoes][..], &[shrug, shorts], &[tee, shrug, shorts], &[net, sports], &[crop, shorts]] {
            assert!(kept(&c, &[net], look).is_empty());
        }
        assert_eq!(shown(&mut c, &[net], &[crop, shrug, shorts, shoes]).len(), 4);
        assert!(kept(&HiddenUnderwear::default(), &[net], &[shrug, shorts, crop]).is_empty());
        // Worn together by now: the next jacket takes its place the same way, and shoes change nothing.
        assert_eq!(kept(&c, &[net, shrug], &[crop, sports, shorts]).last(), Some(&(net.item, true)));
        assert_eq!(shown(&mut c, &[net, shrug], &[net, shrug, shoes]).len(), 3);
    }

    #[test]
    fn one_pieces_come_without_underwear() {
        const BANDEAU: u32 = 0x28D0_0594;
        let shoes = w(0x92D3_D2BD, 0xD7C6_BADD);
        let (suit, bandeau) = (w(0x6ACD_0B77, SWIMSUITS), w(BANDEAU, BRA));
        let (dress, briefs) = (w(0x6DF7_6A12, ONE_PIECES[0]), w(GAME_UNDIES[0], UNDIES));
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        for _ in 0..2 {
            assert_eq!(shown(&mut c, &[shoes], &[shoes, suit, bandeau]), [shoes.item, suit.item]);
            // Asked for again once it is worn.
            follow(&mut c, &[shoes], &[shoes, suit]);
            assert_eq!(shown(&mut c, &[shoes, suit], &[shoes, suit, bandeau]), [shoes.item, suit.item]);
            assert_eq!(shown(&mut c, &[shoes], &[briefs, shoes, dress]), [shoes.item, dress.item]);
        }
        // Another bra picked with the swimsuit on stays.
        let bra = w(0x0C77_4CDF, BRA);
        follow(&mut c, &[shoes, suit], &[shoes, suit, bra]);
        assert_eq!(c.picked, [bra.item]);
        assert_eq!(shown(&mut c, &[shoes, suit, bra], &[shoes, suit, bra]).len(), 3);
        // A shirt taken off the dress brings the game's briefs: no pick.
        let shirt = w(0x967D_4685, OPEN_TOPS[0]);
        follow(&mut c, &[shoes, dress, shirt], &[briefs, shoes, dress]);
        assert!(c.picked.is_empty());
        // The bandeau by itself is an ordinary top, and stays below a jacket then.
        follow(&mut c, &[shoes], &[shoes, bandeau]);
        assert_eq!(c.picked.last(), Some(&BANDEAU));
        assert_eq!(shown(&mut c, &[shoes, bandeau], &[shoes, bandeau, w(8, OPEN_TOPS[2])]).len(), 3);
        // Wrong picks of older versions are not taken over.
        let old = HiddenUnderwear { hidden: true, picked: vec![GAME_UNDIES[0], 7], ..Default::default() };
        set_config(UnderwearConfig { jason: old, ..Default::default() });
    }

    /// From the log of 2026-12-25, 17:06: a bandeau picked hours before came back with every piece.
    #[test]
    fn a_bra_worn_once_does_not_come_back_with_other_clothes() {
        let (suit, teal) = (w(0x6ACD_0B77, SWIMSUITS), w(0x0C77_4CDF, BRA));
        let (shorts, other) = (w(0xDAF6_AC13, SHORTS), w(0x7A7F_5A24, SHORTS));
        let (skirt, shrug) = (w(0xDF70_9AA2, BOTTOMS[2]), w(0x7BFE_B245, OPEN_TOPS[2]));
        let mut c = HiddenUnderwear { hidden: true, picked: vec![teal.item, 0x5DDA_37FC], ..Default::default() };
        assert_eq!(shown(&mut c, &[suit], &[suit, shorts, teal]), [suit.item, shorts.item]);
        assert_eq!(c.picked, [0x5DDA_37FC], "other picks stay");
        assert_eq!(shown(&mut c, &[suit], &[suit, skirt, teal]), [suit.item, skirt.item]);
        assert_eq!(shown(&mut c, &[suit], &[skirt, teal, shrug]), [skirt.item, shrug.item]);
        assert_eq!(shown(&mut c, &[suit], &[teal, shrug, shorts]), [shrug.item, shorts.item]);
        // Worn, and the wardrobe asks for the whole look again.
        follow(&mut c, &[suit], &[suit, shorts]);
        assert_eq!(shown(&mut c, &[suit, shorts], &[suit, shorts, teal]), [suit.item, shorts.item]);
        assert_eq!(shown(&mut c, &[suit, shorts], &[suit, other, teal]), [suit.item, other.item]);
        // It got through to the player: still no pick.
        follow(&mut c, &[suit, shorts], &[suit, shorts, teal]);
        assert!(!c.picked.contains(&teal.item));
        assert_eq!(steps(&mut c, &[suit, shorts, teal], true), [(teal.item, false)]);
        // Picked with the suit alone: stays with what comes on top, until it is taken off.
        assert_eq!(shown(&mut c, &[suit], &[suit, teal]).len(), 2);
        follow(&mut c, &[suit], &[suit, teal]);
        assert_eq!(shown(&mut c, &[suit, teal], &[suit, teal, shorts]).len(), 3);
        follow(&mut c, &[suit, teal], &[suit, teal, shorts]);
        assert!(steps(&mut c, &[suit, teal, shorts], true).is_empty());
        follow(&mut c, &[suit, teal, shorts], &[suit]);
        assert_eq!(shown(&mut c, &[suit], &[suit, shorts, teal]), [suit.item, shorts.item]);
        // A bikini top that comes along goes too with the suit, and stays in an outfit without one.
        let bikini = w(0x36F8_C249, BRA);
        assert_eq!(shown(&mut c, &[suit], &[suit, shorts, bikini]), [suit.item, shorts.item]);
        assert_eq!(shown(&mut c, &[suit], &[bikini, shrug, shorts]).len(), 3);
        // And as a pick it is always there.
        assert_eq!(shown(&mut c, &[shorts], &[shorts, bikini]).len(), 2);
        assert_eq!(shown(&mut c, &[shorts], &[shorts, teal]).len(), 2);
    }

    /// The black G-string from Outfitters' list is the one that the game puts below dresses.
    #[test]
    fn a_g_string_that_the_game_also_uses_can_be_picked() {
        let (black, bikini) = (w(0x4110_2F7B, UNDIES), w(0xAD9D_1171, UNDIES));
        let (tee, shorts) = (w(0x4D54_22A1, TOPS[0]), w(0xB19A_C85A, SHORTS));
        let (skirt, dress, jacket) = (w(0xBA8A_711E, BOTTOMS[2]), w(0x0E75_8813, ONE_PIECES[0]), w(0xD1E9_C114, OPEN_TOPS[2]));
        let other = w(0x1DB4_60C5, UNDIES);
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        // As the game adds it: with a dress, a skirt, or a jacket and nothing else. Also when it asks again.
        for look in [vec![dress], vec![tee, skirt], vec![jacket]] {
            let with: Vec<_> = [&[black][..], &look].concat();
            let without: Vec<_> = look.iter().map(|p| p.item).collect();
            assert_eq!(shown(&mut c, &[w(6, 77)], &with), without);
            follow(&mut c, &[w(6, 77)], &look);
            assert_eq!(shown(&mut c, &look, &with), without);
            follow(&mut c, &look, &with);
            assert!(c.picked.is_empty());
        }
        // Looked at and worn with shorts, also in place of other undies. Then it stays.
        assert_eq!(shown(&mut c, &[tee, shorts], &[black, tee, shorts]).len(), 3);
        assert_eq!(shown(&mut c, &[other, tee, shorts], &[black, tee, shorts]).len(), 3);
        follow(&mut c, &[other, tee, shorts], &[black, tee, shorts]);
        assert_eq!(c.picked, [black.item]);
        assert!(steps(&mut c, &[black, tee, shorts], true).is_empty());
        assert_eq!(shown(&mut c, &[black, tee, shorts], &[black, tee, skirt]).len(), 3);
        // Taken off: the game's again.
        follow(&mut c, &[black, tee, shorts], &[tee, shorts]);
        assert_eq!(shown(&mut c, &[tee, shorts], &[black, tee, skirt]), [tee.item, skirt.item]);
        // With nothing else on, and a bikini cut that takes the shorts off.
        assert_eq!(shown(&mut c, &[w(6, 77)], &[w(6, 77), black]).len(), 2);
        assert_eq!(shown(&mut c, &[tee, shorts], &[bikini, tee]).len(), 2);
        assert_eq!(shown(&mut c, &[tee, shorts], &[black, tee]), [tee.item]);
        // An outfit with trousers brings its own.
        let pants = w(9, BOTTOMS[0]);
        assert_eq!(shown(&mut c, &[tee, shorts], &[bikini, jacket, pants]), [jacket.item, pants.item]);
        follow(&mut c, &[tee, shorts], &[jacket, pants]);
        assert_eq!(shown(&mut c, &[jacket, pants], &[bikini, jacket, pants]), [jacket.item, pants.item]);
    }

    /// Looks of the game itself (its outfit data).
    #[test]
    fn swim_briefs_below_clothes_are_underwear() {
        const TEE: u32 = TOPS[0];
        const TANK: u32 = TOPS[1];
        const JACKET: u32 = OPEN_TOPS[0];
        const DRESS: u32 = ONE_PIECES[0];
        const PANTS: u32 = BOTTOMS[0];
        const PLAIN_BRIEFS: u32 = 0xA08C_4EE2;
        const G_STRING: u32 = 0xAD9D_1171;
        const BANDEAU: u32 = 0x28D0_0594;
        const SOLD_BOTTOMS: u32 = 0x5072_4F1E;
        const BIKINI_TOP: u32 = 0x662D_9BF7;
        assert!(OFFERED_BOTTOMS.is_sorted_by(|a, b| a < b) && BANDEAUS.is_sorted_by(|a, b| a < b));
        assert!(OFFERED_BOTTOMS.iter().chain(&BANDEAUS).all(|&i| is_kept(i)) && !is_kept(G_STRING) && is_kept(PLAIN_BRIEFS));
        let briefs = w(PLAIN_BRIEFS, UNDIES);
        let on = || HiddenUnderwear { hidden: true, ..Default::default() };
        for look in [w(9, DRESS), w(9, PANTS), w(9, SHORTS), w(9, TANK), w(9, JACKET)] {
            assert_eq!(steps(&mut on(), &[briefs, look], true), [(PLAIN_BRIEFS, false)], "{look:x?}");
        }
        // "Sunset": a bandeau below the open cardigan.
        let sunset = [w(G_STRING, UNDIES), w(BANDEAU, BRA), w(8, PANTS), w(9, JACKET)];
        assert_eq!(steps(&mut on(), &sunset, true), [(G_STRING, false), (BANDEAU, false)]);
        assert_eq!(steps(&mut on(), &[w(BANDEAU, BRA), w(9, TEE)], true), [(BANDEAU, false)]);
        // Swimwear worn as such, also with something open over it or with trousers.
        let bikini = [w(BIKINI_TOP, BRA), w(SOLD_BOTTOMS, UNDIES)];
        assert!(steps(&mut on(), &bikini, true).is_empty());
        assert!(steps(&mut on(), &[bikini[0], bikini[1], w(9, JACKET)], true).is_empty());
        assert!(steps(&mut on(), &[bikini[0], w(9, PANTS)], true).is_empty());
        assert!(steps(&mut on(), &[w(BIKINI_TOP, BRA), briefs], true).is_empty());
        // Off, or with only a bottom layer: as before.
        assert!(steps(&mut HiddenUnderwear::default(), &[briefs, w(9, DRESS)], true).is_empty());
    }

    #[test]
    fn only_what_the_player_equips_is_a_pick() {
        const PLAIN_BRIEFS: u32 = 0xA08C_4EE2;
        const BANDEAU: u32 = 0x28D0_0594;
        const TUBE_TOP: u32 = 0x7923_925F;
        let (bare, pants, shirt) = (w(6, 77), w(9, BOTTOMS[0]), w(10, OPEN_TOPS[0]));
        let (briefs, bandeau, tube) = (w(PLAIN_BRIEFS, UNDIES), w(BANDEAU, BRA), w(TUBE_TOP, BRA));
        let bottoms = w(0x5072_4F1E, UNDIES);
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        // Trousers bring briefs along, an open shirt a bandeau: shown without them, worn without them.
        let looks = [vec![bare, pants], vec![bare, pants, briefs], vec![bare, pants, briefs, shirt, bandeau]];
        assert_eq!(only_new(&c, &[bare], &looks[1]), None);
        follow(&mut c, &[bare], &looks[1]);
        assert_eq!(only_new(&c, &looks[1], &looks[2]), None);
        follow(&mut c, &looks[1], &looks[2]);
        assert!(c.picked.is_empty());
        assert_eq!(steps(&mut c, &looks[2], true), [(PLAIN_BRIEFS, false), (BANDEAU, false)]);
        // Taken off by now. Back alone when the shirt goes: still no pick.
        follow(&mut c, &[bare, pants, shirt], &[bare, pants, bandeau]);
        assert!(c.picked.is_empty());
        // A tube top looked at below the shirt shows, and stays once it is worn.
        let look = [bare, pants, shirt, tube];
        let new = only_new(&c, &[bare, pants, shirt], &look);
        assert_eq!(new, Some(TUBE_TOP));
        assert!(plan(&mut c, &look, new, false, |_| true).is_empty());
        assert!(!c.forced.contains(&TUBE_TOP));
        follow(&mut c, &[bare, pants, shirt], &look);
        assert_eq!(c.picked, [TUBE_TOP]);
        assert!(steps(&mut c, &look, true).is_empty());
        // Bikini bottoms picked below trousers, while the game brings its bandeau back.
        follow(&mut c, &[bare, pants], &[bare, pants, bottoms, bandeau]);
        assert!(steps(&mut c, &[bare, pants, bottoms], true).is_empty());
        // Without an open wardrobe before it nothing is a pick.
        assert_eq!(only_new(&c, &[], &[tube]), None);
        // The look of another program's file with wrong picks is not taken over.
        let old: HiddenUnderwear = serde_json::from_str(r#"{"hidden":true,"picked":[1]}"#).unwrap();
        assert!(old.hidden && old.picked.is_empty());
    }

    #[test]
    fn a_bottom_layer_takes_the_games_place() {
        const TOP: u32 = 0xB717_4333;
        let top = w(9, TOP);
        let mut c = HiddenUnderwear::default();
        set_layer(&mut c, &[w(30, BRA), w(31, UNDIES), top]);
        assert_eq!(c.layer.iter().map(|l| l.item).collect::<Vec<_>>(), [30, 31]);
        // Instead of the game's bra, and where there is nothing.
        assert_eq!(steps(&mut c, &[w(GAME_BRA, BRA), top], true), [(GAME_BRA, false), (30, true), (31, true)]);
        assert!(steps(&mut c, &[w(30, BRA), w(31, UNDIES), top], true).is_empty());
        // The base top is not part of this layer, and a bikini goes before it.
        assert_eq!(steps(&mut c, &[w(0x662D_9BF7, BRA), w(40, BASETOP), top], true), [(31, true)]);
        // Not in the shower.
        assert!(steps(&mut c, &[w(6, 77)], true).is_empty());
        // With the game's underwear hidden too.
        switch(&mut c, true);
        // A base top that no wardrobe of the game has (none seen in the logs) is the player's and stays.
        assert!(steps(&mut c, &[w(40, BASETOP), w(30, BRA), w(31, UNDIES), top], true).is_empty());
        assert_eq!(steps(&mut c, &[w(GAME_BRA, BRA), w(31, UNDIES), top], true), [(GAME_BRA, false), (30, true)]);
        switch(&mut c, false);
        // Given up: what is worn stays, and the next outfit has the game's again.
        set_layer(&mut c, &[]);
        assert!(c.layer.is_empty());
        assert!(steps(&mut c, &[w(30, BRA), w(31, UNDIES), top], true).is_empty());
        assert!(steps(&mut c, &[w(GAME_BRA, BRA), w(40, BASETOP), top], true).is_empty());
    }

    #[test]
    fn it_pauses_when_the_game_insists() {
        let mut s = State::new(UnderwearConfig::default());
        assert!(!s.may_try(1, false, 0));
        assert_eq!((0..40).filter(|i| s.may_try(1, true, 1000 + i * 200)).count(), TRIES as usize);
        assert!(s.may_try(1, true, 60_000));
    }

    #[test]
    fn hidden_underwear_alone_is_no_shower() {
        let lucia = CharacterSlot::Lucia;
        start_over();
        assert!(!bare_by_choice(lucia, &[w(6, 77)]));
        set_config(UnderwearConfig { lucia: HiddenUnderwear { hidden: true, ..Default::default() }, ..Default::default() });
        assert!(bare_by_choice(lucia, &[w(6, 77)]));
        assert!(!bare_by_choice(CharacterSlot::Jason, &[w(6, 77)]));
        assert!(!bare_by_choice(lucia, &[w(4, SHORTS)]));
        assert!(!bare_by_choice(lucia, &[w(6, 77)]), "all gone at once after being dressed");
        set_config(UnderwearConfig::default());
    }

    #[test]
    fn a_look_from_the_outfit_menu_is_left_as_it_was_put_together() {
        let (shirt, jeans) = (TOPS[0], BOTTOMS[0]);
        let own = |items: &[u32]| {
            let pieces = items.iter().map(|&item| body_core::outfits::Piece { item, variant: 0 }).collect();
            LeadOutfits { last: Some(body_core::outfits::Look(pieces)), ..Default::default() }
        };
        let is = |looks: &LeadOutfits, worn: &[WornPiece]| own_look(looks, worn, |i| [(70, BRA), (71, UNDIES)].iter().find(|p| p.0 == i).map(|p| p.1));
        let worn = [w(1, shirt), w(2, jeans), w(GAME_BRA, BRA), w(71, UNDIES)];
        let mine = own(&[1, 2, 71]);
        let c = |hidden: bool| HiddenUnderwear { hidden, own: is(&mine, &worn), ..Default::default() };
        assert_eq!(steps(&mut c(false), &worn, true), [], "underwear is shown");
        let mut c = c(true);
        assert_eq!(steps(&mut c, &worn, true), [(GAME_BRA, false)], "the bra was not chosen, the undies were");
        assert!(c.forced.is_empty() && c.removed.iter().map(|r| r.item).eq([GAME_BRA]));
        switch(&mut c, false);
        assert_eq!(steps(&mut c, &[worn[0], worn[1], worn[3]], true), [(GAME_BRA, true)], "shown again");
        // The mod's own underwear settings go on for every other look.
        assert_eq!(is(&mine, &worn[..1]), None);
        assert_eq!(is(&mine, &[w(1, shirt), w(2, jeans), w(3, TOPS[1])]), None);
        assert_eq!(is(&own(&[1, 2, 70]), &worn), Some(vec![1, 2, 70]), "without the bra it was saved with");
        assert_eq!(is(&own(&[]), &[]), Some(vec![]));
        let layer = HiddenUnderwear {
            layer: vec![UnderwearPiece { item: 80, variant: 0, slot: BRA }],
            own: is(&mine, &worn[..2]),
            ..Default::default()
        };
        assert!(layer.own.is_some() && layer_steps(&layer, &worn[..2], &[], &|_| true).is_empty());
    }
}
