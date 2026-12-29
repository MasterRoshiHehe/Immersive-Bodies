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

/// The page's list component. Its rows are not in it but in a list that it points to.
const LIST_FIELD: usize = 0x110;

/// The way from the page to the list of its rows: the field of the page, then the fields of what is found there.
type Way = [usize; 3];
/// No further field.
const HERE: usize = usize::MAX;

/// The way on which Saved Outfits was seen last. The page keeps its list when it goes from one menu to the next.
static WAY: Mutex<Option<Way>> = Mutex::new(None);
/// When all of the page was last searched. That is thousands of reads.
static SEARCHED: AtomicU64 = AtomicU64::new(0);
const SEARCH_EVERY_MS: u64 = 150;

fn live_root() -> Option<usize> {
    // The page belongs to its own script. Where the menu ticks, another one may be running.
    [0, current_script_ctx()].into_iter().find_map(|ctx| {
        let (_, root, _) = resolve_live_shop_root(ctx)?;
        is_valid_ptr(root).then_some(root)
    })
}

/// The rows on the page now, each as the numbers in its record.
fn live_rows() -> Vec<Vec<u32>> {
    let Some(root) = live_root() else { return Vec::new() };
    let known = WAY.lock().ok().and_then(|w| *w);
    let now = crate::now_ms();
    let all = now.saturating_sub(SEARCHED.load(Ordering::Acquire)) >= SEARCH_EVERY_MS;
    let (rows, way) = page_rows(root, known, all);
    if known.is_none() && way.is_none() && all {
        SEARCHED.store(now, Ordering::Release);
    }
    if way.is_some() && way != known {
        tracing::info!("vi_body [trunk]: the page's rows are at {way:x?}, {} of them", rows.len());
        if let Ok(mut w) = WAY.lock() {
            *w = way;
        }
    }
    rows
}

/// The rows, and the way to them if Saved Outfits is one of them. `all`: look at the whole page if need be.
fn page_rows(root: usize, known: Option<Way>, all: bool) -> (Vec<Vec<u32>>, Option<Way>) {
    let has = |rows: &[Vec<u32>]| rows.iter().any(|r| r.contains(&ROW_SAVED));
    if let Some(way) = known {
        // Other rows there: another menu of the page.
        let rows = rows_on(root, way);
        if !rows.is_empty() {
            let way = has(&rows).then_some(way);
            return (rows, way);
        }
    }
    let mut found = None;
    ways(root, LIST_FIELD, |way, rows| {
        if has(&rows) {
            found = Some((rows, Some(way)));
        }
        found.is_none()
    });
    if known.is_none() && all {
        for field in (8..0xC00).step_by(8).filter(|f| *f != LIST_FIELD) {
            if found.is_some() {
                break;
            }
            ways(root, field, |way, rows| {
                if has(&rows) {
                    found = Some((rows, Some(way)));
                }
                found.is_none()
            });
        }
    }
    found.unwrap_or_default()
}

fn rows_on(root: usize, way: Way) -> Vec<Vec<u32>> {
    let mut at = root;
    for field in way.into_iter().filter(|f| *f != HERE) {
        match read_safe::<usize>(at + field).filter(|p| is_valid_ptr(*p)) {
            Some(p) => at = p,
            None => return Vec::new(),
        }
    }
    rows_at(at)
}

/// Every list that hangs on a field of the page, not more than two steps further. `see` says whether to go on.
fn ways(root: usize, field: usize, mut see: impl FnMut(Way, Vec<Vec<u32>>) -> bool) {
    let follow = |at: usize| read_safe::<usize>(at).filter(|p| is_valid_ptr(*p));
    let Some(first) = follow(root + field) else { return };
    let mut try_one = |way: Way, at: usize| {
        let rows = rows_at(at);
        rows.is_empty() || see(way, rows)
    };
    if !try_one([field, HERE, HERE], first) {
        return;
    }
    for a in (8..0x48).step_by(8) {
        let Some(second) = follow(first + a) else { continue };
        if !try_one([field, a, HERE], second) {
            return;
        }
        for b in (8..0x28).step_by(8) {
            if follow(second + b).is_some_and(|third| !try_one([field, a, b], third)) {
                return;
            }
        }
    }
}

/// What the page has, for the log, when Saved Outfits was not found or did not open. The next try searches anew.
fn tell_page() {
    if let Ok(mut w) = WAY.lock() {
        *w = None;
    }
    let Some(root) = live_root() else {
        tracing::info!("vi_body [trunk]: there is no page");
        return;
    };
    tracing::info!("vi_body [trunk]: page {root:x}, list {:x?}", read_safe::<usize>(root + LIST_FIELD).and_then(read_safe::<[usize; 8]>));
    ways(root, LIST_FIELD, |way, rows| {
        let first: Vec<_> = rows.iter().take(6).map(|r| r.iter().take(14).map(|x| format!("{x:x}")).collect::<Vec<_>>().join(" ")).collect();
        tracing::info!("vi_body [trunk]: {way:x?} has {} rows: {}", rows.len(), first.join(" | "));
        true
    });
}

/// A list: its kind, the array, how many are in it, for how many there is room.
fn rows_at(list: usize) -> Vec<Vec<u32>> {
    let read = || {
        let (at, n, room) =
            (read_safe::<usize>(list + 8)?, read_safe::<u32>(list + 0x10)?, read_safe::<u32>(list + 0x14)?);
        if !(1..=256).contains(&n) || room < n || room > 512 || !is_valid_ptr(at) {
            return None;
        }
        // The array has a head of its own, with its length twice.
        let head = |x: usize| read_safe::<u32>(at + x).is_some_and(|x| x >= n && x <= 512);
        let first = if head(8) && head(0xC) { at + 0x28 } else { at };
        let row = |i: usize| {
            let at = read_safe::<usize>(first + i * 8).filter(|p| is_valid_ptr(*p))?;
            Some(read_safe::<[u32; 64]>(at).map_or_else(|| read_safe::<[u32; 16]>(at).unwrap_or_default().to_vec(), |w| w.to_vec()))
        };
        let rows: Vec<_> = (0..n as usize).map(|i| row(i).unwrap_or_default()).collect();
        rows.iter().any(|r| !r.is_empty()).then_some(rows)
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
    /// Saved Outfits was not found or did not open: writes down what is there instead.
    fn not_found(&self) {}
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
    fn not_found(&self) {
        tell_page();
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
                None if waited > FIND_MS => {
                    page.not_found();
                    return Some(End::Failed("the wardrobe's page shows no saved outfits"));
                }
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
                    page.not_found();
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

/// The picture on a row whose outfit is in the trunk.
const ICON_TRUNK: u64 = 0x948D_29E7_E9AB_BCDF;
/// The pictures for wanted clothes. A row has room for one of the two, and the page shows this one then.
const ICONS_HEAT: [u64; 2] = [0x778C_9852_D963_32E3, 0x079E_C200_2BB7_BB4F];
/// All rows are there at once. This is for what the page still puts on them.
const SETTLE_MS: u64 = 120;

fn has_icon(row: &[u32], icon: u64) -> bool {
    row.windows(2).any(|w| w == [icon as u32, (icon >> 32) as u32])
}

/// An outfit that is looked for in Saved Outfits: its slot, the wardrobe's item for it, and its name.
pub(super) type Wanted = (u32, Option<u32>, u32);

/// The row of each: by its item, else by its name, else by its place among them.
fn rows_of(wanted: &[Wanted], rows: &[Vec<u32>]) -> Vec<Option<usize>> {
    let find = |x: u32, from: usize| (from..rows.len()).find(|&r| x != 0 && rows[r].contains(&x));
    let by_item: Vec<_> = wanted.iter().map(|w| w.1.and_then(|i| find(i, 0))).collect();
    if by_item.iter().any(Option::is_some) {
        return by_item;
    }
    let mut next = 0;
    let mut by_name = Vec::new();
    for w in wanted {
        let at = find(w.2, next);
        next = at.map_or(next, |a| a + 1);
        by_name.push(at);
    }
    if by_name.iter().any(Option::is_some) {
        return by_name;
    }
    (0..wanted.len()).map(|i| (i < rows.len()).then_some(i)).collect()
}

#[derive(Clone, Debug, PartialEq)]
enum Glancing {
    Find,
    Open,
    /// What the button says about the first of these rows, whose picture does not tell.
    Ask(Vec<(u32, usize)>),
    Back,
}

/// Reads which saved outfits are in the trunk, off the page's own rows. It changes nothing.
pub(super) struct Glance {
    wanted: Vec<Wanted>,
    step: Glancing,
    since: u64,
    /// The slots, and whether the outfit is in the trunk.
    known: Vec<(u32, bool)>,
}

impl Glance {
    pub(super) fn new(wanted: Vec<Wanted>, now: u64) -> Self {
        Self { wanted, step: Glancing::Find, since: now, known: Vec::new() }
    }

    fn go(&mut self, step: Glancing, now: u64) {
        (self.step, self.since) = (step, now);
    }

    fn ask(&mut self, open: Vec<(u32, usize)>, page: &impl Page, now: u64) {
        if let Some((_, row)) = open.first() {
            page.forget_button();
            page.send(EV_ITEM_FOCUSED, *row, 0);
            self.go(Glancing::Ask(open), now);
        } else {
            page.send(EV_ITEM_SELECTED, 0, HK_BACK_LO);
            self.go(Glancing::Back, now);
        }
    }

    fn read(&mut self, rows: &[Vec<u32>]) -> Vec<(u32, usize)> {
        let at = rows_of(&self.wanted, rows);
        let mut open = Vec::new();
        for ((slot, ..), row) in self.wanted.iter().zip(&at) {
            let Some(row) = *row else { continue };
            let is_in = has_icon(&rows[row], ICON_TRUNK);
            if !is_in && ICONS_HEAT.iter().any(|i| has_icon(&rows[row], *i)) {
                open.push((*slot, row));
            } else {
                self.known.push((*slot, is_in));
            }
        }
        let marked: Vec<_> = (0..rows.len()).filter(|&r| has_icon(&rows[r], ICON_TRUNK)).collect();
        tracing::info!("vi_body [trunk]: {} rows, in the trunk: {marked:?}, to ask: {open:x?}, the outfits' rows: {at:?}", rows.len());
        open
    }

    /// Every tick, until it is through. `None` in the answer: the page could not be read.
    pub(super) fn tick(&mut self, page: &impl Page, now: u64) -> Option<Option<Vec<(u32, bool)>>> {
        let waited = now.saturating_sub(self.since);
        let rows = page.rows();
        let saved = rows.iter().position(|r| r.contains(&ROW_SAVED));
        match self.step.clone() {
            Glancing::Find => match saved {
                Some(row) => {
                    page.send(EV_ITEM_FOCUSED, row, 0);
                    page.send(EV_ITEM_SELECTED, row, 0);
                    self.go(Glancing::Open, now);
                }
                None if waited > FIND_MS => {
                    page.not_found();
                    return Some(None);
                }
                None => {}
            },
            Glancing::Open => {
                if saved.is_none() && !rows.is_empty() {
                    if waited >= SETTLE_MS {
                        let open = self.read(&rows);
                        self.ask(open, page, now);
                    }
                } else if waited > OPEN_MS {
                    page.not_found();
                    return Some(None);
                }
            }
            Glancing::Ask(mut open) => {
                let says = match page.button() {
                    TXT_TAKE_OUT => Some(true),
                    TXT_PUT_IN => Some(false),
                    _ => None,
                };
                if says.is_some() || waited > ANSWER_MS {
                    let (slot, row) = open.remove(0);
                    tracing::info!("vi_body [trunk]: row {row}, {slot:08x}: the button says {says:?}");
                    self.known.extend(says.map(|is_in| (slot, is_in)));
                    self.ask(open, page, now);
                }
            }
            Glancing::Back => {
                if saved.is_some() || waited > BACK_MS {
                    return Some(Some(std::mem::take(&mut self.known)));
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

    /// Saved Outfits with pictures on its rows, and a button that says for a row looked at what it would do.
    struct Pictures(RefCell<(bool, u32, Vec<(u32, usize, u32)>)>, Vec<Vec<u32>>);

    impl Page for Pictures {
        fn rows(&self) -> Vec<Vec<u32>> {
            if self.0.borrow().0 { self.1.clone() } else { vec![vec![5], vec![6, ROW_SAVED]] }
        }
        fn send(&self, kind: u32, row: usize, button: u32) {
            let mut f = self.0.borrow_mut();
            f.2.push((kind, row, button));
            match (kind, button) {
                (EV_ITEM_SELECTED, 0) => f.0 = true,
                (EV_ITEM_SELECTED, HK_BACK_LO) => f.0 = false,
                (EV_ITEM_FOCUSED, _) if f.0 => f.1 = if self.1[row][0] == 77 { TXT_TAKE_OUT } else { TXT_PUT_IN },
                _ => {}
            }
        }
        fn wears(&self, _: &Look) -> bool {
            false
        }
        fn forget_button(&self) {
            self.0.borrow_mut().1 = 0;
        }
        fn button(&self) -> u32 {
            self.0.borrow().1
        }
    }

    fn glance(p: &Pictures, wanted: &[Wanted]) -> Option<Vec<(u32, bool)>> {
        let mut g = Glance::new(wanted.to_vec(), 0);
        (0..60_000).step_by(16).find_map(|now| g.tick(p, now)).unwrap()
    }

    #[test]
    fn the_rows_tell_which_outfits_are_in_the_trunk() {
        let half = |i: u64| [i as u32, (i >> 32) as u32];
        let row = |first: u32, name: u32, icon: u64| [&[first, name, 0][..], &half(icon), &[0, 0]].concat();
        let rows = vec![row(1, 50, 0), row(1, 50, ICON_TRUNK), row(77, 60, ICONS_HEAT[0]), row(1, 50, ICONS_HEAT[1]), row(1, 40, 0)];
        let p = Pictures(RefCell::default(), rows);
        let wanted = [(0xA, None, 50), (0xB, None, 50), (0xC, None, 60), (0xD, None, 50)];
        let mut known = glance(&p, &wanted).unwrap();
        known.sort_unstable();
        assert_eq!(known, [(0xA, false), (0xB, true), (0xC, true), (0xD, false)]);
        let sent = p.0.borrow().2.clone();
        assert!(!p.0.borrow().0 && sent.iter().all(|e| e.2 != HK_TRUNK), "back again, and nothing pressed");
        assert_eq!(sent.len(), 5, "only the two rows with the other picture were looked at");
        // By the item, whatever the order; by the place, if a row has neither.
        assert_eq!(rows_of(&[(1, Some(9), 0), (2, Some(8), 0)], &[vec![0, 8], vec![0, 9]]), [Some(1), Some(0)]);
        assert_eq!(rows_of(&[(1, Some(9), 3), (2, None, 0)], &[vec![0]]), [Some(0), None]);
        assert_eq!(rows_of(&[(1, None, 7), (2, None, 6)], &[vec![1], vec![6]]), [None, Some(1)]);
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

    /// As the game's script has it: the page's list component is no list, it points to one, and to the names of the rows.
    #[test]
    fn rows_are_found_behind_the_pages_list_component() {
        let list_of = |rows: &[[u32; 64]]| {
            let at: Vec<u64> = rows.iter().map(|r| r.as_ptr() as u64).collect();
            let n = rows.len() as u64;
            let array = [&[0u64, n | n << 32, 0, 0, 0][..], &at].concat();
            let list = vec![0u64, array.as_ptr() as u64, n | 8 << 32, 0, 0, 0, 0, 0];
            (list, array)
        };
        let mut saved = [[7u32; 64]; 3];
        saved[1][3] = ROW_SAVED;
        let (mut list, _a) = list_of(&saved);
        let names = [1u64; 16];
        let part = [0u64, 0, list.as_ptr() as u64, names.as_ptr() as u64, 0, 0, 0, 0, 0, 0];
        let mut page = vec![0u64; 0xC00 / 8];
        page[LIST_FIELD / 8] = part.as_ptr() as u64;
        let root = page.as_ptr() as usize;
        assert!(rows_at(part.as_ptr() as usize).is_empty(), "what the menu read until now");
        let (rows, way) = page_rows(root, None, false);
        assert_eq!((rows.len(), way), (3, Some([LIST_FIELD, 0x10, HERE])));
        assert_eq!(rows.iter().position(|r| r.contains(&ROW_SAVED)), Some(1));
        // The page goes to the outfits: the same place has other rows.
        let outfits = [[9u32; 64]; 2];
        let (inside, _b) = list_of(&outfits);
        list.copy_from_slice(&inside);
        let (rows, none) = page_rows(root, way, false);
        assert_eq!((rows.len(), none, rows[0][0]), (2, None, 9));
        assert!(page_rows(root, None, true).0.is_empty(), "no other list is taken for it");
        // Somewhere else on the page: found when all of it is searched.
        let (list, _c) = list_of(&saved);
        page[LIST_FIELD / 8] = 0;
        page[0x200 / 8] = list.as_ptr() as u64;
        let root = page.as_ptr() as usize;
        assert!(page_rows(root, None, false).1.is_none());
        assert_eq!(page_rows(root, None, true).1, Some([0x200, HERE, HERE]));
    }
}
