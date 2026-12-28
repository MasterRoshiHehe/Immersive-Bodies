//! Hides the underwear that the game puts on Lucia or Jason by itself, for as long as the player wants, so that the skin
//! shows below the clothes: for skin textures that bring underwear of their own.
//!
//! What the player picks stays on, underwear too. The game does not say who put a piece on, so: swimwear, open tops and
//! all that the game's own wardrobe offers stay ([`KEEP`]). Other underwear is the player's pick if it is the only thing
//! that a wardrobe or shop look adds to the one shown before; what comes along with an outfit or is there when the
//! setting is switched on is the game's. Nothing is put on instead, and what was taken off comes back when the setting
//! is switched off.
//!
//! The player can also keep a bottom layer of their own: the pieces worn in the underwear slots at that moment. They take
//! the place of the game's underwear and fill the slots that are empty, while a pick of the player goes before them.
//!
//! Nothing here submits a request. The ped scan and the preview merge ask for steps and send them with their own.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use body_core::{CharacterSlot, HiddenUnderwear, UnderwearConfig, UnderwearPiece};

use crate::underwear_keep::KEEP;
use crate::wardrobe_naked::{self as clothes, Step, WornPiece};

/// Bras, undies, and the plain top the game itself puts below clothes.
const SLOTS: [u32; 3] = [0xA997_270C, 0x768B_C00A, 0x3459_6CE1];

/// The bra below nearly all of Lucia's outfits. No wardrobe offers it.
const GAME_BRA: u32 = 0x4940_0CA6;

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
    /// The look a wardrobe or shop asked for last, per lead, before anything was taken off.
    shown: [Vec<WornPiece>; 2],
}

impl State {
    fn new(cfg: UnderwearConfig) -> Self {
        State { cfg, retry: Vec::new(), shown: Default::default() }
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// The player was seen dressed. Losing everything after that is the game's shower; wearing nothing but hidden underwear
/// is the player's own choice.
static SEEN_DRESSED: AtomicBool = AtomicBool::new(false);

fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(s.get_or_insert_with(|| State::new(UnderwearConfig::default())))
}

pub(crate) fn set_config(cfg: UnderwearConfig) {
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

/// Whether the game's underwear in this slot has to go.
fn is_managed(c: &HiddenUnderwear, slot: u32) -> bool {
    c.hidden || c.layer.iter().any(|l| l.slot == slot)
}

/// Switching it on starts afresh: what is worn then counts as the game's.
fn switch(c: &mut HiddenUnderwear, on: bool) {
    if on && !c.hidden && c.layer.is_empty() {
        c.forced.clear();
        c.picked.clear();
    }
    c.hidden = on;
}

pub(crate) fn is_hidden(slot: CharacterSlot) -> bool {
    with_state(|s| s.cfg.of(slot).is_some_and(|c| c.hidden))
}

/// Whether the ped scan has anything to look after.
pub(crate) fn active(slot: CharacterSlot) -> bool {
    with_state(|s| s.cfg.of(slot).is_some_and(|c| c.hidden || !c.removed.is_empty() || !c.layer.is_empty()))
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

fn is_underwear(p: &WornPiece) -> bool {
    p.item != 0 && SLOTS.contains(&p.slot) && KEEP.binary_search(&p.item).is_err()
}

fn is_forced(c: &HiddenUnderwear, p: &WornPiece) -> bool {
    is_underwear(p)
        && is_managed(c, p.slot)
        && !c.picked.contains(&p.item)
        && !c.layer.iter().any(|l| l.item == p.item)
}

fn removals(c: &HiddenUnderwear, worn: &[WornPiece]) -> Vec<Step> {
    worn.iter()
        .filter(|p| is_forced(c, p))
        .map(|p| Step { item: p.item, variant: p.variant, add: false })
        .collect()
}

/// Puts the bottom layer into the slots that are empty once `gone` is off. Not on a lead with nothing on: that is the
/// game's shower.
fn layer_steps(c: &HiddenUnderwear, worn: &[WornPiece], gone: &[Step], exists: &impl Fn(u32) -> bool) -> Vec<Step> {
    if !clothes::has_any_garment_piece(worn) {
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

fn remember(c: &mut HiddenUnderwear, worn: &[WornPiece]) {
    let forced: Vec<_> = worn.iter().filter(|p| is_forced(c, p)).collect();
    for p in forced {
        note(&mut c.forced, p.item);
        c.removed.retain(|r| r.slot != p.slot);
        c.removed.push(UnderwearPiece { item: p.item, variant: p.variant, slot: p.slot });
    }
}

/// Notes the underwear that the player picked between two looks a wardrobe or shop showed.
fn note_picks(c: &mut HiddenUnderwear, before: &[WornPiece], after: &[WornPiece]) {
    let new = |p: &&WornPiece| p.item != 0 && !before.iter().any(|b| b.item == p.item);
    // An outfit brings more than underwear. A pick may take other things off, but adds nothing else.
    if before.is_empty() || after.iter().filter(new).any(|p| !SLOTS.contains(&p.slot)) {
        return;
    }
    let mut added = after.iter().filter(new);
    let (Some(p), None) = (added.next(), added.next()) else { return };
    if is_underwear(p) && p.item != GAME_BRA && !c.forced.contains(&p.item) {
        note(&mut c.picked, p.item);
    }
}

/// Steps for one ped. Remembers in `c` what is taken off, and forgets it once the player has it back.
fn plan(c: &mut HiddenUnderwear, worn: &[WornPiece], player_outside: bool, exists: impl Fn(u32) -> bool) -> Vec<Step> {
    remember(c, worn);
    let mut steps = removals(c, worn);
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
        let Some(c) = s.cfg.of_mut(slot) else { return (Vec::new(), HiddenUnderwear::default(), None) };
        let before = c.clone();
        let mine = plan(c, worn, player_outside, clothes::item_def_exists);
        let (now_set, changed) = (c.clone(), *c != before);
        (mine, now_set, changed.then(|| s.cfg.clone()))
    });
    let managed = now_set.hidden || !now_set.layer.is_empty();
    if managed {
        steps.retain(|x| {
            let slot = crate::hair_makeup::item_def_slot_pub(x.item).unwrap_or(0);
            !x.add || !is_forced(&now_set, &WornPiece { item: x.item, variant: x.variant, slot })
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

/// Steps for a look the wardrobe or a shop is about to show, so that the underwear is not even seen there. `browsing`:
/// the look comes from the player's choice in a menu. `for_player`: the look goes on to the player.
pub(crate) fn preview_steps(slot: CharacterSlot, worn: &[WornPiece], browsing: bool, for_player: bool) -> Vec<Step> {
    if clothes::is_naked_shown() {
        return Vec::new();
    }
    let (mine, save) = with_state(|s| {
        let at = usize::from(slot == CharacterSlot::Jason);
        let Some(c) = s.cfg.of_mut(slot).filter(|c| c.hidden || !c.layer.is_empty()) else { return (Vec::new(), None) };
        let before = c.clone();
        if browsing {
            note_picks(c, &s.shown[at], worn);
            s.shown[at] = worn.to_vec();
        }
        if for_player {
            remember(c, worn);
        }
        let changed = *c != before;
        if c.picked != before.picked {
            tracing::info!("vi_body [underwear]: {slot:?} picked {:08x?}", c.picked.last());
        }
        let mut steps = removals(c, worn);
        steps.extend(layer_steps(c, worn, &steps, &clothes::item_def_exists));
        (steps, changed.then(|| s.cfg.clone()))
    });
    if let Some(cfg) = save {
        crate::state::save_underwear(&cfg);
    }
    mine
}

/// Tells a shower (the game took everything off) from a lead who wears nothing over the hidden underwear.
pub(crate) fn bare_by_choice(slot: CharacterSlot, worn: &[WornPiece]) -> bool {
    if clothes::has_any_garment_piece(worn) {
        SEEN_DRESSED.store(true, Ordering::Release);
        return false;
    }
    is_hidden(slot) && !SEEN_DRESSED.load(Ordering::Acquire)
}

/// The wardrobe is open or a new player ped is there: what is worn next is where the lead starts from.
pub(crate) fn start_over() {
    SEEN_DRESSED.store(false, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    const BRA: u32 = SLOTS[0];
    const UNDIES: u32 = SLOTS[1];
    const BASETOP: u32 = SLOTS[2];
    const SHORTS: u32 = 0x9173_11A8;
    const TIGHTS: u32 = 0x4E34_7DC1;

    fn w(item: u32, slot: u32) -> WornPiece {
        WornPiece { item, variant: 5, slot }
    }
    fn steps(c: &mut HiddenUnderwear, worn: &[WornPiece], outside: bool) -> Vec<(u32, bool)> {
        plan(c, worn, outside, |_| true).iter().map(|x| (x.item, x.add)).collect()
    }

    #[test]
    fn hides_underwear_only_and_every_time() {
        let mut c = HiddenUnderwear::default();
        let worn = [w(1, BRA), w(2, UNDIES), w(3, BASETOP), w(4, SHORTS), w(5, TIGHTS), w(6, 77)];
        assert!(steps(&mut c, &worn, true).is_empty(), "off by default");
        c.hidden = true;
        for outside in [true, false] {
            assert_eq!(steps(&mut c, &worn, outside), [(1, false), (2, false), (3, false)]);
        }
        assert!(steps(&mut c, &worn[3..], true).is_empty(), "nothing is put on instead");
        // Another outfit, much later.
        assert_eq!(steps(&mut c, &[w(8, UNDIES), w(4, SHORTS)], true), [(8, false)]);
        assert_eq!(c.removed.len(), 3);
    }

    #[test]
    fn switching_it_off_gives_it_back_unless_the_slot_is_taken() {
        let mut c = HiddenUnderwear { hidden: true, ..Default::default() };
        steps(&mut c, &[w(1, BRA), w(2, UNDIES)], true);
        c.hidden = false;
        assert_eq!(steps(&mut c, &[w(4, SHORTS)], true), [(1, true), (2, true)]);
        assert_eq!(steps(&mut c, &[w(9, BRA)], true), [(2, true)]);
        assert!(steps(&mut c, &[w(9, BRA), w(2, UNDIES)], true).is_empty());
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
        note_picks(&mut c, &[w(BIKINI_TOP, BRA), w(4, SHORTS)], &[game, w(4, SHORTS)]);
        assert_eq!(steps(&mut c, &[game, w(4, SHORTS)], true), [(GAME_BRA, false)]);
        // A look with an outfit brings its own.
        note_picks(&mut c, &[game, w(4, SHORTS)], &[w(20, UNDIES), w(9, 77)]);
        assert_eq!(steps(&mut c, &[w(20, UNDIES), w(9, 77)], true), [(20, false)]);
        // Picked, even if other clothes go for it, and with later outfits too.
        note_picks(&mut c, &[game, w(4, SHORTS)], &[game, w(21, UNDIES)]);
        assert_eq!(steps(&mut c, &[game, w(21, UNDIES)], true), [(GAME_BRA, false)]);
        assert!(steps(&mut c, &[w(21, UNDIES), w(9, 77)], true).is_empty());
        // Known as the game's: taking the picked piece off brings it back, which is no pick.
        note_picks(&mut c, &[w(21, UNDIES)], &[w(20, UNDIES)]);
        assert_eq!(steps(&mut c, &[w(20, UNDIES)], true), [(20, false)]);
        // Switching it on again starts afresh.
        switch(&mut c, false);
        switch(&mut c, true);
        assert_eq!(steps(&mut c, &[w(21, UNDIES)], true), [(21, false)]);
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
        assert_eq!(steps(&mut c, &[w(40, BASETOP), w(30, BRA), w(31, UNDIES), top], true), [(40, false)]);
        switch(&mut c, false);
        // Given up: what is worn stays, and the next outfit has the game's again.
        set_layer(&mut c, &[]);
        assert!(c.layer.is_empty());
        assert_eq!(steps(&mut c, &[w(30, BRA), w(31, UNDIES), top], true), [(40, true)]);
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
}
