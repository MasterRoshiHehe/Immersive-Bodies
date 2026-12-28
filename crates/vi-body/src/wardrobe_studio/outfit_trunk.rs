//! Puts a saved outfit into the car's trunk, or takes it out, through the wardrobe's own page.
//!
//! The game keeps the list of outfits in the trunk to itself: only its wardrobe page can change it. That page is still
//! open below our menu, and it is driven by events of a kind, a row and a button. So this goes the way a player goes:
//! to Saved Outfits, on to the outfit, the trunk button, and back. The page dresses the stand-in in the outfit that is
//! looked at, and that is how the right row is known before the button is pressed.

use body_core::outfits::Look;

use super::*;

/// The page's row for the saved outfits, by the hash of its text.
const ROW_SAVED: u32 = 0xC2C6_A68B;
/// The button for the trunk. It puts the outfit in or takes it out.
const HK_TRUNK: u32 = 0x82D6_33CD;
/// What the button says next, as the page asks the game for the text.
const TXT_TAKE_OUT: u32 = 0x4B41_A129;
const TXT_PUT_IN: u32 = 0xC863_72E8;

const FIND_MS: u64 = 2_000;
const OPEN_MS: u64 = 3_000;
const WEAR_MS: u64 = 3_000;
/// One row, when all of them have to be tried.
const TRY_MS: u64 = 1_500;
const ANSWER_MS: u64 = 900;
const BACK_MS: u64 = 2_000;

/// The text of the trunk button that was asked for last: 0 none, else one of the two.
static BUTTON: AtomicU32 = AtomicU32::new(0);
/// Our menu lies over the page until then, so the page must not react to the player. The menu says so again every tick:
/// should it ever stop, the page works again after this long.
static COVERED_UNTIL: AtomicU64 = AtomicU64::new(0);
const COVER_MS: u64 = 1_000;

pub(super) fn cover(on: bool) {
    COVERED_UNTIL.store(if on { crate::now_ms() + COVER_MS } else { 0 }, Ordering::Release);
}

pub(super) fn is_covered() -> bool {
    let until = COVERED_UNTIL.load(Ordering::Acquire);
    until != 0 && crate::now_ms() < until
}

/// Every text the game looks up comes by here.
#[inline]
pub(super) fn note_text(hash: u32) {
    if hash == TXT_TAKE_OUT || hash == TXT_PUT_IN {
        BUTTON.store(hash, Ordering::Release);
    }
}

/// An event of the player for the page: a row, a button or a tab.
pub(super) const fn is_players(kind: u32) -> bool {
    matches!(
        kind,
        EV_ITEM_FOCUSED | EV_ITEM_SELECTED | EV_SCREEN_HOTKEY | EV_HOTKEY_ACTION | EV_TAB_NEXT | EV_TAB_PREV
    )
}

/// Sends the page an event, past our own handling of what the player does. Script thread.
fn send(kind: u32, row: usize, button: u32) {
    let b = base();
    let orig = ORIG_PUSH_EVENT.load(Ordering::Acquire);
    if b == 0 || !is_valid_ptr(orig) {
        return;
    }
    let manager: extern "win64" fn() -> usize = unsafe { std::mem::transmute(b + RVA_UI_EVENTS) };
    let push: extern "win64" fn(usize, u32, *const [u32; 6]) = unsafe { std::mem::transmute(orig) };
    let event = [kind, row as u32, button, 0, 0, 0];
    push(manager(), CHAN_SHOP_MENU, &event);
}

/// Returns the object that takes the events: `mov rax, [rip + ..]; ret`.
const RVA_UI_EVENTS: usize = 0x044D_1120;
const UI_EVENTS_ENTRY: [u8; 8] = [0x48, 0x8b, 0x05, 0x81, 0x38, 0x95, 0x05, 0xc3];

pub(super) fn can_send() -> bool {
    let b = base();
    b != 0
        && is_valid_ptr(ORIG_PUSH_EVENT.load(Ordering::Acquire))
        && read_safe::<[u8; 8]>(b + RVA_UI_EVENTS) == Some(UI_EVENTS_ENTRY)
}

/// Closes the wardrobe as its own button does. The rest of the mod has to hear of it too.
pub(super) fn close_page(now: u64) {
    if !can_send() {
        return;
    }
    send(EV_ITEM_SELECTED, 0, HK_EXIT_LO);
    IN_WARDROBE.store(false, Ordering::Release);
    if let Ok(mut s) = SESSION.lock() {
        s.in_wardrobe = false;
    }
    wardrobe_naked::on_wardrobe_exit(now);
}

/// The rows on the page now, each as the numbers in its record.
fn live_rows() -> Vec<Vec<u32>> {
    let Some((_, root, _)) = resolve_live_shop_root(current_script_ctx()) else { return Vec::new() };
    read_safe::<usize>(root + 0x110).map(rows_at).unwrap_or_default()
}

fn rows_at(list: usize) -> Vec<Vec<u32>> {
    let read = || {
        let (at, n, room) =
            (read_safe::<usize>(list + 8)?, read_safe::<u32>(list + 0x10)?, read_safe::<u32>(list + 0x14)?);
        if !(1..=256).contains(&n) || room < n || room > 512 {
            return None;
        }
        // The array has a head of its own, with its length twice.
        let head = |x: usize| read_safe::<u32>(at + x).is_some_and(|x| x >= n && x <= 512);
        let first = if head(8) && head(0xC) { at + 0x28 } else { at };
        let row = |i: usize| {
            let at = read_safe::<usize>(first + i * 8)?;
            Some(read_safe::<[u32; 64]>(at).map_or_else(|| read_safe::<[u32; 16]>(at).unwrap_or_default().to_vec(), |w| w.to_vec()))
        };
        Some((0..n as usize).map(|i| row(i).unwrap_or_default()).collect())
    };
    read().unwrap_or_default()
}

/// The page as [`Run`] needs it.
pub(super) trait Page {
    fn rows(&self) -> Vec<Vec<u32>>;
    fn send(&self, kind: u32, row: usize, button: u32);
    /// Whether the stand-in wears this look.
    fn wears(&self, look: &Look) -> bool;
    fn forget_button(&self);
    fn button(&self) -> u32;
}

/// The one in the game. `wears` is known to the menu.
pub(super) struct Live<F>(pub(super) F);

impl<F: Fn(&Look) -> bool> Page for Live<F> {
    fn rows(&self) -> Vec<Vec<u32>> {
        live_rows()
    }
    fn send(&self, kind: u32, row: usize, button: u32) {
        send(kind, row, button);
    }
    fn wears(&self, look: &Look) -> bool {
        (self.0)(look)
    }
    fn forget_button(&self) {
        BUTTON.store(0, Ordering::Release);
    }
    fn button(&self) -> u32 {
        BUTTON.load(Ordering::Acquire)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    /// Look for Saved Outfits on the page.
    Find,
    /// It was opened from this row.
    Open(usize),
    /// Looking at an outfit, until the stand-in wears it.
    Look(usize),
    Pressed(usize),
    Back,
}

/// How it ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum End {
    /// It is in the trunk now, or no longer. `None`: the page did not say which.
    Done(Option<bool>),
    Failed(&'static str),
}

pub(super) struct Run {
    pub(super) slot: u32,
    look: Look,
    /// The row it should be in, and the wardrobe's item for it if that is known.
    row: usize,
    item: Option<u32>,
    step: Step,
    since: u64,
    /// The rows that were not it.
    tried: Vec<usize>,
    end: End,
}

impl Run {
    /// `row`: how many saved outfits come before it.
    pub(super) fn new(slot: u32, look: Look, row: usize, item: Option<u32>, now: u64) -> Self {
        let end = End::Failed("");
        Self { slot, look, row, item, step: Step::Find, since: now, tried: Vec::new(), end }
    }

    fn go(&mut self, step: Step, now: u64) {
        tracing::info!("vi_body [trunk]: {:08x} {:?} after {} ms", self.slot, step, now.saturating_sub(self.since));
        (self.step, self.since) = (step, now);
    }

    fn leave(&mut self, page: &impl Page, end: End, now: u64) {
        self.end = end;
        page.send(EV_ITEM_SELECTED, 0, HK_BACK_LO);
        self.go(Step::Back, now);
    }

    fn look_at(&mut self, row: usize, page: &impl Page, now: u64) {
        page.forget_button();
        page.send(EV_ITEM_FOCUSED, row, 0);
        self.go(Step::Look(row), now);
    }

    /// Every tick, until it answers.
    pub(super) fn tick(&mut self, page: &impl Page, now: u64) -> Option<End> {
        let waited = now.saturating_sub(self.since);
        let rows = page.rows();
        let saved = rows.iter().position(|r| r.contains(&ROW_SAVED));
        match self.step {
            Step::Find => match saved {
                Some(row) => {
                    page.send(EV_ITEM_FOCUSED, row, 0);
                    page.send(EV_ITEM_SELECTED, row, 0);
                    self.go(Step::Open(row), now);
                }
                None if waited > FIND_MS => return Some(End::Failed("the wardrobe's page shows no saved outfits")),
                None => {}
            },
            Step::Open(_) => {
                if saved.is_none() && !rows.is_empty() {
                    let by_item = self.item.and_then(|i| rows.iter().position(|r| r.contains(&i)));
                    if by_item.is_none() && self.row >= rows.len() {
                        self.row = 0;
                    }
                    self.look_at(by_item.unwrap_or(self.row), page, now);
                } else if waited > OPEN_MS {
                    return Some(End::Failed("the wardrobe did not open its saved outfits"));
                }
            }
            Step::Look(row) => {
                // A moment for the page to take the row in, also when the stand-in wears the outfit already.
                if waited > 250 && page.wears(&self.look) {
                    page.forget_button();
                    page.send(EV_ITEM_SELECTED, row, HK_TRUNK);
                    self.go(Step::Pressed(row), now);
                } else if waited > if self.tried.is_empty() { WEAR_MS } else { TRY_MS } {
                    self.tried.push(row);
                    match (0..rows.len()).find(|r| !self.tried.contains(r)) {
                        Some(next) => self.look_at(next, page, now),
                        None => self.leave(page, End::Failed("the wardrobe does not show this outfit"), now),
                    }
                }
            }
            Step::Pressed(_) => {
                let is_in = match page.button() {
                    TXT_TAKE_OUT => Some(true),
                    TXT_PUT_IN => Some(false),
                    _ => None,
                };
                if waited > ANSWER_MS || (waited > 300 && is_in.is_some()) {
                    self.leave(page, End::Done(is_in), now);
                }
            }
            Step::Back => {
                if saved.is_some() || waited > BACK_MS {
                    return Some(self.end);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use body_core::outfits::Piece;

    use super::*;

    fn look(item: u32) -> Look {
        Look(vec![Piece { item, variant: 0 }])
    }

    /// The game's page: outfits by the piece they are made of.
    struct Fake {
        inside: bool,
        outfits: Vec<u32>,
        trunk: Vec<u32>,
        at: usize,
        button: u32,
        log: Vec<(u32, usize, u32)>,
    }

    struct Paper(RefCell<Fake>);

    impl Page for Paper {
        fn rows(&self) -> Vec<Vec<u32>> {
            let f = self.0.borrow();
            if f.inside { f.outfits.iter().map(|o| vec![1, o + 1000]).collect() } else { vec![vec![5], vec![6, ROW_SAVED]] }
        }
        fn send(&self, kind: u32, row: usize, button: u32) {
            let mut f = self.0.borrow_mut();
            f.log.push((kind, row, button));
            match (kind, button) {
                (EV_ITEM_FOCUSED, _) => f.at = row,
                (EV_ITEM_SELECTED, 0) if !f.inside && row == 1 => (f.inside, f.at) = (true, 0),
                (EV_ITEM_SELECTED, HK_BACK_LO) => f.inside = false,
                (EV_ITEM_SELECTED, HK_TRUNK) => {
                    let o = f.outfits[row];
                    let had = f.trunk.contains(&o);
                    if had { f.trunk.retain(|x| *x != o) } else { f.trunk.push(o) }
                    f.button = if had { TXT_PUT_IN } else { TXT_TAKE_OUT };
                }
                _ => {}
            }
        }
        fn wears(&self, look: &Look) -> bool {
            let f = self.0.borrow();
            f.inside && look.has(f.outfits[f.at])
        }
        fn forget_button(&self) {
            self.0.borrow_mut().button = 0;
        }
        fn button(&self) -> u32 {
            self.0.borrow().button
        }
    }

    fn page(outfits: &[u32]) -> Paper {
        Paper(RefCell::new(Fake { inside: false, outfits: outfits.to_vec(), trunk: vec![], at: 0, button: 0, log: vec![] }))
    }

    fn run(page: &Paper, mut r: Run) -> (End, u64) {
        for now in (0..60_000).step_by(16) {
            if let Some(end) = r.tick(page, now) {
                return (end, now);
            }
        }
        panic!("it never ends");
    }

    #[test]
    fn an_outfit_goes_in_and_out_and_the_page_is_as_before() {
        let p = page(&[11, 12, 13]);
        assert_eq!(run(&p, Run::new(1, look(12), 1, None, 0)).0, End::Done(Some(true)));
        assert_eq!((p.0.borrow().trunk.clone(), p.0.borrow().inside), (vec![12], false));
        assert_eq!(run(&p, Run::new(1, look(12), 1, None, 0)).0, End::Done(Some(false)));
        assert!(p.0.borrow().trunk.is_empty());
    }

    #[test]
    fn the_right_row_is_found_by_its_item_or_by_what_the_stand_in_wears() {
        let p = page(&[11, 12, 13]);
        assert_eq!(run(&p, Run::new(1, look(13), 0, Some(1013), 0)).0, End::Done(Some(true)));
        assert!(!p.0.borrow().log.contains(&(EV_ITEM_FOCUSED, 0, 0)), "went there at once");
        assert_eq!(run(&p, Run::new(1, look(11), 9, None, 0)).0, End::Done(Some(true)));
        assert_eq!(p.0.borrow().trunk, [13, 11]);
        let (end, _) = run(&p, Run::new(1, look(12), 0, None, 0));
        assert_eq!((end, p.0.borrow().trunk.clone()), (End::Done(Some(true)), vec![13, 11, 12]));
    }

    #[test]
    fn another_outfit_is_never_put_in() {
        let p = page(&[11, 12]);
        let (end, now) = run(&p, Run::new(1, look(99), 0, None, 0));
        assert_eq!(end, End::Failed("the wardrobe does not show this outfit"));
        assert!(now < 6_000 && p.0.borrow().trunk.is_empty() && !p.0.borrow().inside);
        assert!(p.0.borrow().log.iter().all(|e| e.2 != HK_TRUNK));
    }

    #[test]
    fn a_page_that_does_not_answer_is_left_alone() {
        struct Dead(Vec<Vec<u32>>);
        impl Page for Dead {
            fn rows(&self) -> Vec<Vec<u32>> {
                self.0.clone()
            }
            fn send(&self, _: u32, _: usize, button: u32) {
                assert_eq!(button, 0);
            }
            fn wears(&self, _: &Look) -> bool {
                false
            }
            fn forget_button(&self) {}
            fn button(&self) -> u32 {
                0
            }
        }
        for (rows, why) in [(vec![], "shows no saved"), (vec![vec![ROW_SAVED]], "did not open")] {
            let mut r = Run::new(1, look(1), 0, None, 0);
            let end = (0..10_000).step_by(16).find_map(|now| r.tick(&Dead(rows.clone()), now));
            assert!(matches!(end, Some(End::Failed(w)) if w.contains(why)), "{end:?}");
        }
    }

    #[test]
    fn rows_are_read_from_the_page_list() {
        let rows: [[u32; 64]; 2] = [[7; 64], [ROW_SAVED; 64]];
        let at: Vec<u64> = rows.iter().map(|r| r.as_ptr() as u64).collect();
        let array = [&[0u64, 2 | 2 << 32, 0, 0, 0][..], &at].concat();
        let list = [0u64, array.as_ptr() as u64, 2 | 4 << 32];
        let read = rows_at(list.as_ptr() as usize);
        assert_eq!((read.len(), read[1].contains(&ROW_SAVED), read[0].contains(&ROW_SAVED)), (2, true, false));
        assert!(rows_at(8).is_empty());
    }
}
