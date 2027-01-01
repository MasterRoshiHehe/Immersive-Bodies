//! Keeps a saved outfit of Jason or Lucia as it was saved, also without a top or a bottom.
//!
//! `0x0277_2240` puts a stored outfit on a ped: when a save is loaded, after respawning and after
//! switching character. Before that it calls "add default clothes" (`0x0277_2770`) with the id of
//! the STORED outfit, so a look saved without a shirt gets one, and the saved outfit itself is
//! changed with it. That call is redirected here, and the one that does the same to the request built
//! from it.
//!
//! `0x0277_2770` is also how one chosen piece goes on: its third argument names it. That piece stays.
//!
//! Everything else reaches "add default clothes" at its entry. For Lucia or Jason as the player, and for their
//! wardrobe preview, whatever clothes it adds are taken out again, so an empty top, bottom or shoe slot stays empty
//! (no grey hoodie and pants). Underwear and the game's base layer stay: that is `underwear.rs`'s business.
//! `garment_refit.json` `keep_empty_slots: false` gives the game its way back.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use body_core::CharacterSlot;

use crate::live_preview::{
    SERVICE, clothes_in_request, locked, pieces_in_request, take_out, put_back, script_site, without_new_clothes,
    without_new_clothes_but,
};
use crate::{detour, layers, rva, state, underwear, wardrobe_naked, wardrobe_studio};

const FILL: usize = 0x0277_2770;
const FILL_CALL: usize = 0x0277_23f1;
/// Look of a stored outfit: `+4` is the number of its items. The game itself uses it for "is empty".
const LOOK_OF: usize = 0x0114_3140;
const LUCIA: u32 = 0xd058_819f;
const JASON: u32 = 0x072b_3ff4;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static LOGS: AtomicU32 = AtomicU32::new(0);

// At the call the game holds the owner in ebp and the outfit slot in r15d. Everyone but the two
// leads goes straight on, with the game's own return address (Outfitters reads it).
unsafe extern "C" {
    fn vi_saved_look_shim();
}
std::arch::global_asm!(
    ".p2align 4",
    ".globl vi_saved_look_shim",
    "vi_saved_look_shim:",
    "push rcx",
    "push rdx",
    "push r8",
    "push r9",
    "sub rsp, 0x28",
    "mov r8d, ecx",
    "mov ecx, ebp",
    "mov edx, r15d",
    "call {keep}",
    "add rsp, 0x28",
    "pop r9",
    "pop r8",
    "pop rdx",
    "pop rcx",
    "test eax, eax",
    "jnz 2f",
    "jmp qword ptr [rip + {original}]",
    "2:",
    "ret",
    keep = sym keep,
    original = sym ORIGINAL,
);

/// Only the character being played keeps a look as saved; the other lead is dressed by the game (user, 27 Dec 2026:
/// Jason, called up, ran around in his underwear). Unknown player (still loading): both, as before.
fn keeps(enabled: bool, owner: u32, played: Option<u32>, items: impl FnOnce() -> u32) -> bool {
    // An empty look (a new game) still gets the game's clothes.
    enabled && matches!(owner, LUCIA | JASON) && played.is_none_or(|p| p == owner) && items() != 0
}

extern "win64" fn keep(owner: u32, slot: u32, id: u32) -> u32 {
    let mut count = 0;
    let played = rva::local_player_ped().and_then(rva::identify_ped).and_then(|c| match c {
        CharacterSlot::Lucia => Some(LUCIA),
        CharacterSlot::Jason => Some(JASON),
        _ => None,
    });
    let kept = keeps(state::is_enabled(), owner, played, || {
        let look_of: extern "win64" fn(u32) -> usize =
            unsafe { std::mem::transmute(rva::base() + LOOK_OF) };
        let look = look_of(id);
        if rva::is_valid_ptr(look) {
            count = unsafe { *((look + 4) as *const u32) };
        }
        count
    });
    if played == Some(owner) && rva::is_valid_ptr(rva::base()) {
        if let Some((_, items)) = items_of(rva::base(), id) {
            let pieces: Vec<[u32; 2]> = items.iter().map(|&i| [i, 0]).collect();
            let here = 0usize;
            trace_footwear("saved outfit", slot as usize, 0, &pieces, &pieces, &raw const here);
        }
    }
    if kept {
        KEPT.set(Some(Instant::now()));
    }
    if matches!(owner, LUCIA | JASON) && LOGS.fetch_add(1, Ordering::Relaxed) < 64 {
        let who = if owner == LUCIA { "Lucia" } else { "Jason" };
        tracing::info!(
            "vi_body [saved look]: {who} outfit {slot:08x}, {count} items: {}",
            if kept { "kept as saved" } else { "the game may add clothes" }
        );
    }
    kept as u32
}

/// Fills the look once more while the ped's request is built. Outfitters stops that too, but only
/// after it has seen what the player goes without, which is too late for the first look of a save.
const REQUEST_FILL: usize = 0x0277_4310;
const REQUEST_FILL_CALL: usize = 0x0277_3caf;
static REQUEST_ORIGINAL: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// Set when `keep` left a saved look as it was; the same thread builds its request right after.
    static KEPT: Cell<Option<Instant>> = const { Cell::new(None) };
}

extern "win64" fn fill_request(id: u32, owner: u32) {
    let original: extern "win64" fn(u32, u32) =
        unsafe { std::mem::transmute(REQUEST_ORIGINAL.load(Ordering::Acquire)) };
    if KEPT.take().is_none_or(|t| t.elapsed() > Duration::from_millis(100)) {
        return original(id, owner);
    }
    let taken = without_new_clothes(rva::base(), id, || original(id, owner));
    tracing::info!("vi_body [saved look]: the game added {taken:08x?} to the saved outfit, taken out again");
}

/// "add default clothes" itself; its entry is detoured into [`vi_fill_shim`]. Nine call sites in 1.0.2.1, no pointer to it.
static FILL_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static FILL_LOGS: AtomicU32 = AtomicU32::new(0);
static KEEP_EMPTY_SLOTS: AtomicBool = AtomicBool::new(true);

thread_local! {
    /// Set while [`fill`] runs the game's code, which calls itself for parts of the outfit (`0x0277_3405`).
    static FILLING: Cell<bool> = const { Cell::new(false) };
}

/// From `garment_refit.json`, read again when it changes.
pub(crate) fn set_keep_empty_slots(on: bool) {
    if KEEP_EMPTY_SLOTS.swap(on, Ordering::Relaxed) != on {
        tracing::info!("vi_body [saved look]: empty slots stay empty: {on}");
    }
}

// `fill` answers 0 to go on with the game's code, which then sees its own return address
// (Outfitters reads it), or 0x100 plus the game's answer when it has called that itself.
unsafe extern "C" {
    fn vi_fill_shim();
}
std::arch::global_asm!(
    ".p2align 4",
    ".globl vi_fill_shim",
    "vi_fill_shim:",
    "push rcx",
    "push rdx",
    "push r8",
    "push r9",
    "sub rsp, 0x38",
    "lea rax, [rsp + 0x58]",
    "mov [rsp + 0x20], rax",
    "call {fill}",
    "add rsp, 0x38",
    "pop r9",
    "pop r8",
    "pop rdx",
    "pop rcx",
    "test eax, eax",
    "jnz 2f",
    "jmp qword ptr [rip + {original}]",
    "2:",
    "movzx eax, al",
    "ret",
    fill = sym fill,
    original = sym FILL_ORIGINAL,
);

type Fill = extern "win64" fn(u32, usize, usize, usize, usize, usize) -> u8;

/// Who the guard is for: any ped of the lead being played (the player, or a cutscene's copy of them), or a lead while
/// the wardrobe is open (its preview).
/// A call from inside the game's own fill goes on: the outer call takes out what both added.
fn guards(on: bool, nested: bool, lead: bool, player: bool, in_wardrobe: bool) -> bool {
    on && !nested && lead && (player || in_wardrobe)
}

/// The game's default clothes that come out again: every piece of clothing, shoes and accessories included, and its
/// cropped top, but not underwear. An outfit that holds the top already keeps it; only what a fill adds comes out (user,
/// 27 Dec 2026: headphones from the item wheel put a top on her).
fn is_default_clothes(item: u32, slot: u32) -> bool {
    wardrobe_naked::FULL_NAKED_STRIP.contains(&slot) && (item == underwear::GAME_TOP || !underwear::is_base_layer(item, slot))
}

/// The piece the game was asked to put on: `{item, variant}`, or nothing when it only fills the empty slots. The
/// wardrobe passes its own default top and bottom in the two arguments after it; those are fill like any other.
fn asked_for(piece: usize) -> u32 {
    if piece == 0 { 0 } else { unsafe { *(piece as *const u32) } }
}

/// `entry` is the stack at the call: return address, 4 shadow slots, arguments 5 and 6.
extern "win64" fn fill(id: u32, ped: usize, a: usize, b: usize, entry: *const usize) -> u32 {
    let on = state::is_enabled() && KEEP_EMPTY_SLOTS.load(Ordering::Relaxed);
    // By character, not by ped: a cutscene shows a copy of them (user, 27 Dec 2026: a top came on in a mission scene).
    let lead = rva::identify_ped(ped).filter(|c| matches!(c, CharacterSlot::Lucia | CharacterSlot::Jason));
    if !guards(
        on,
        FILLING.get(),
        lead.is_some(),
        lead.is_some() && lead == rva::local_player_ped().and_then(rva::identify_ped),
        wardrobe_studio::in_wardrobe(),
    ) {
        return 0;
    }
    let base = rva::base();
    // Only a request still being built: a stored outfit is kept by `keep`, and an empty request is a new game's.
    if clothes_in_request(base, id).is_none() {
        return 0;
    }
    let (ret, e, f) = unsafe { (*entry, *entry.add(5), *entry.add(6)) };
    let original: Fill = unsafe { std::mem::transmute(FILL_ORIGINAL.load(Ordering::Acquire)) };
    let mut answer = 0;
    let chosen = asked_for(a);
    FILLING.set(true);
    let before = pieces_in_request(base, id).unwrap_or_default();
    let taken = without_new_clothes_but(base, id, |item, slot| item == chosen || !is_default_clothes(item, slot), || {
        answer = original(id, ped, a, b, e, f)
    });
    FILLING.set(false);
    // Without footwear she stays without it: when the game's scripts apply to her what she already wears plus shoes or
    // boots, as on the way into or out of the apartment, the footwear is taken out before she gets it (user, 30 and 31
    // Dec 2026). Only Lucia, and only while played.
    let player = rva::local_player_ped() == Some(ped);
    if player && lead == Some(CharacterSlot::Lucia) && by_force_apply(base, |i| wardrobe_studio::read_safe::<usize>(entry as usize + i * 8)) {
        let asked: Vec<u32> = pieces_in_request(base, id).unwrap_or_default().iter().map(|p| p[0]).collect();
        let shoes = unwanted_footwear(&asked, crate::stay_bare::lucia_wears().as_deref(), crate::hair_makeup::item_def_slot_pub);
        if !shoes.is_empty() {
            let gone = take_out(base, id, &shoes);
            tracing::info!("vi_body [footwear]: she wears none, {gone} of {shoes:08x?} kept off her");
        }
    }
    if player {
        trace_footwear("fill", ret.wrapping_sub(base), chosen, &before, &pieces_in_request(base, id).unwrap_or_default(), entry);
    }
    let gone = layered_gone(&before, &pieces_in_request(base, id).unwrap_or_default());
    if !gone.is_empty() {
        let back = put_back(base, id, &gone);
        if BACK_LOGS.fetch_add(1, Ordering::Relaxed) < 32 {
            tracing::info!("vi_body [saved look]: the game took {gone:08x?} off, {back} put back below what is layered over it");
        }
    }
    if taken.as_ref().is_none_or(|t| !t.is_empty()) && FILL_LOGS.fetch_add(1, Ordering::Relaxed) < 64 {
        let from = ret.wrapping_sub(base);
        let player = rva::local_player_ped() == Some(ped);
        tracing::info!(
            "vi_body [saved look]: {from:#x} added {taken:08x?} to {}, taken out again",
            if player { "what the player wears" } else { "another copy of them (cutscene or wardrobe preview)" }
        );
    }
    0x100 | u32::from(answer)
}

/// Boots came on her on the way out of the apartment and no line said from where (mark 30 Dec 2026, 15:51). Every
/// request for the played character that holds footwear, or asks for it, is written with the game's chain of callers.
fn trace_footwear(what: &str, from: usize, chosen: u32, before: &[[u32; 2]], after: &[[u32; 2]], stack: *const usize) {
    let feet = |v: &[[u32; 2]]| v.iter().map(|p| p[0]).filter(|&i| is_footwear(i)).collect::<Vec<_>>();
    let (had, has) = (feet(before), feet(after));
    let asked = if chosen != 0 && is_footwear(chosen) { chosen } else { 0 };
    if had.is_empty() && has.is_empty() && asked == 0 {
        return;
    }
    // One line for each new combination, not one for each of the game's repeats.
    let mut sig = from as u64 ^ (u64::from(asked) << 32);
    for i in had.iter().chain(&has) {
        sig = sig.wrapping_mul(0x0000_0100_0000_01B3) ^ u64::from(*i);
    }
    if TRACE_LAST.swap(sig, Ordering::Relaxed) == sig || TRACE_LOGS.fetch_add(1, Ordering::Relaxed) >= 400 {
        return;
    }
    let base = rva::base();
    let chain: Vec<String> = (0..96)
        .filter_map(|i| wardrobe_studio::read_safe::<usize>(stack as usize + i * 8))
        .map(|v| v.wrapping_sub(base))
        .filter(|&v| (0x1000..0x0700_0000).contains(&v))
        .take(12)
        .map(|v| format!("{v:x}"))
        .collect();
    tracing::info!(
        "vi_body [footwear]: {what} from {from:#x}: asked {asked:08x}, in the request before {had:08x?}, after {has:08x?}; chain {}",
        chain.join(" ")
    );
}

/// The return address inside the handler of MISC::_FORCE_APPLY_OUTFIT_FROM_COLLECTION_TO_PED, as the game's chain of
/// callers showed it when the boots came on (mark 30 Dec 2026, 16:48).
const FORCE_APPLY_RETURN: usize = 0x03E8_466F;

fn by_force_apply(base: usize, stack: impl Fn(usize) -> Option<usize>) -> bool {
    (0..96).filter_map(stack).any(|v| v.wrapping_sub(base) == FORCE_APPLY_RETURN)
}

/// The footwear in a request that she is not to get: she wears none, and the request has no garment she does not
/// already wear, so it is her own look with footwear added. Another outfit comes with its footwear.
fn unwanted_footwear(asked: &[u32], worn: Option<&[u32]>, slot: impl Fn(u32) -> Option<u32>) -> Vec<u32> {
    let feet = |i: u32| matches!(slot(i), Some(0xD7C6_BADD | 0x777E_C6EF));
    let Some(worn) = worn else { return Vec::new() };
    if worn.iter().any(|&i| feet(i))
        || asked.iter().any(|&i| {
            !feet(i) && !worn.contains(&i) && slot(i).is_some_and(|s| wardrobe_naked::FULL_NAKED_STRIP.contains(&s))
        })
    {
        return Vec::new();
    }
    asked.iter().copied().filter(|&i| feet(i)).collect()
}

fn is_footwear(item: u32) -> bool {
    matches!(crate::hair_makeup::item_def_slot_pub(item), Some(0xD7C6_BADD | 0x777E_C6EF))
}

static TRACE_LAST: AtomicU64 = AtomicU64::new(0);
static TRACE_LOGS: AtomicU32 = AtomicU32::new(0);

static BACK_LOGS: AtomicU32 = AtomicU32::new(0);

/// What went although the player had layered it with a piece that is still there.
fn layered_gone(before: &[[u32; 2]], after: &[[u32; 2]]) -> Vec<[u32; 2]> {
    let gone = before.iter().filter(|b| !after.iter().any(|a| a[0] == b[0]));
    gone.filter(|g| after.iter().any(|a| layers::are_layered(a[0], g[0]))).copied().collect()
}

/// The game's last resort when an outfit can't be checked: three fixed items for Lucia or Jason (0x0277_4420).
/// Only logged, to see whether it ever comes into play.
const FALLBACK: usize = 0x0277_4420;
const FALLBACK_CALLS: [usize; 2] = [0x0277_3cee, 0x027a_4f41];
static FALLBACK_ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static FALLBACK_LOGS: AtomicU32 = AtomicU32::new(0);

extern "win64" fn fallback(id: u32, owner: u32) {
    if matches!(owner, LUCIA | JASON) && FALLBACK_LOGS.fetch_add(1, Ordering::Relaxed) < 32 {
        let who = if owner == LUCIA { "Lucia" } else { "Jason" };
        tracing::info!("vi_body [saved look]: request {id:#x}: the game gives {who} its fallback outfit");
    }
    let original: extern "win64" fn(u32, u32) =
        unsafe { std::mem::transmute(FALLBACK_ORIGINAL.load(Ordering::Acquire)) };
    original(id, owner)
}

/// Lists the items of an outfit for the game's scripts; false when it holds none.
const LIST: usize = 0x03eb_2840;
/// Where the wardrobe service asks that about the outfit the player is about to wear.
const LIST_SITE: u32 = 0x2a_c8f5;
static LIST_ORIGINAL: AtomicUsize = AtomicUsize::new(0);

type List = extern "win64" fn(u32, usize, u32) -> u32;

/// The game's test whether an outfit of the trunk is the one she wears (script `08d17348`, function `16a75f`).
const SHOP: u32 = 0x08d1_7348;
const WORN_TEST: std::ops::Range<u32> = 0x16_a75f..0x16_a8da;
/// An item that nobody wears.
const NO_PIECE: [u32; 2] = [1, 0];
static TRUNK_LOGS: AtomicU32 = AtomicU32::new(0);

/// Whether an outfit is only part of what she wears. The game finds every piece of it on her, takes it for the worn one
/// and lets nobody put it on, although there is more on her: a shirt, trousers, shoes. Hats, glasses, jewellery and
/// what the game puts below the clothes do not count, as they change without the outfit.
fn is_only_part(outfit: &[u32], worn: &[(u32, u32)]) -> bool {
    !outfit.is_empty()
        && worn.iter().any(|&(item, slot)| {
            !outfit.contains(&item) && wardrobe_naked::is_garment_slot(slot) && !underwear::is_base_layer(item, slot)
        })
}

/// The items of the outfit `id`; the caller holds the game's lock.
fn items_of(base: usize, id: u32) -> Option<(usize, Vec<u32>)> {
    let look_of: extern "win64" fn(u32) -> usize = unsafe { std::mem::transmute(base + LOOK_OF) };
    let look = look_of(id);
    if !rva::is_valid_ptr(look) {
        return None;
    }
    let (count, items) = unsafe { (*((look + 4) as *const u32), *((look + 8) as *const usize)) };
    if count == 0 || count > 256 || !rva::is_valid_ptr(items) {
        return None;
    }
    Some((look, (0..count as usize).map(|i| unsafe { *((items + i * 8) as *const u32) }).collect()))
}

fn list_for_worn_test(id: u32, out: usize, flags: u32, original: List) -> Option<u32> {
    let ped = rva::local_player_ped()
        .filter(|&p| matches!(rva::identify_ped(p), Some(CharacterSlot::Lucia | CharacterSlot::Jason)))?;
    let worn: Vec<_> = wardrobe_naked::worn_pieces(ped).into_iter().map(|w| (w.item, w.slot)).collect();
    let base = rva::base();
    locked(base, || {
        let (look, items) = items_of(base, id)?;
        let part = is_only_part(&items, &worn);
        if TRUNK_LOGS.fetch_add(1, Ordering::Relaxed) < 40 {
            let on = items.iter().filter(|i| worn.iter().any(|w| w.0 == **i)).count();
            tracing::info!(
                "vi_body [saved look]: is outfit {id:#x} {items:08x?} worn? {on} of {} pieces are on her{}",
                items.len(),
                if part { ", with other clothes: not the worn one" } else { "" }
            );
        }
        part.then(|| unsafe { with_one_item(look, &NO_PIECE, || original(id, out, flags)) })
    })
}

/// The service takes an outfit without a single item for "no outfit" and leaves the clothes that are
/// on her, so the last piece could not be taken off. The game never gets there by itself: it always
/// has its underwear in the outfit. Here such an outfit counts as one with an item, a body part that
/// is on her anyway. Only this answer changes, the outfit stays empty.
extern "win64" fn list(id: u32, out: usize, flags: u32) -> u32 {
    let original: List = unsafe { std::mem::transmute(LIST_ORIGINAL.load(Ordering::Acquire)) };
    if id as u16 != u16::MAX
        && state::is_enabled()
        && script_site().is_some_and(|(script, at)| script == SHOP && WORN_TEST.contains(&at))
        && let Some(result) = list_for_worn_test(id, out, flags, original)
    {
        return result;
    }
    let result = original(id, out, flags);
    if result as u8 != 0
        || id as u16 == u16::MAX
        || !state::is_enabled()
        || script_site() != Some((SERVICE, LIST_SITE))
    {
        return result;
    }
    let part = rva::local_player_ped()
        .filter(|&p| matches!(rva::identify_ped(p), Some(CharacterSlot::Lucia | CharacterSlot::Jason)))
        .and_then(|p| {
            wardrobe_naked::worn_pieces(p).into_iter().find(|w| w.item != 0 && wardrobe_naked::is_body_slot(w.slot))
        });
    let Some(part) = part else { return result };
    let base = rva::base();
    let result = locked(base, || {
        let look_of: extern "win64" fn(u32) -> usize = unsafe { std::mem::transmute(base + LOOK_OF) };
        let look = look_of(id);
        if !rva::is_valid_ptr(look) {
            return result;
        }
        let pair = [part.item, part.variant];
        if unsafe { ((look + 4) as *const u32).read_volatile() } != 0 {
            return original(id, out, flags);
        }
        unsafe { with_one_item(look, &pair, || original(id, out, flags)) }
    });
    tracing::info!("vi_body [saved look]: the last piece comes off, answered={}", result as u8 != 0);
    result
}

/// Runs `f` while the look at `look` (`+4` count, `+8` items) shows `item` and nothing else.
///
/// # Safety
/// `look` must be a look of the game, and its lock must be held.
unsafe fn with_one_item<T>(look: usize, item: &[u32; 2], f: impl FnOnce() -> T) -> T {
    let (count, items) = ((look + 4) as *mut u32, (look + 8) as *mut usize);
    unsafe {
        let (many, old) = (count.read_volatile(), items.read_volatile());
        count.write_volatile(many.min(1));
        items.write_volatile(item.as_ptr() as usize);
        count.write_volatile(1);
        let result = f();
        count.write_volatile(many.min(1));
        items.write_volatile(old);
        count.write_volatile(many);
        result
    }
}

pub(crate) fn install(base: usize) {
    // push r15, push r14, push r13
    let result = unsafe {
        detour::detour_or_chain(
            base + LIST,
            &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55],
            &[],
            list as *const () as usize,
            &LIST_ORIGINAL,
        )
    };
    match result {
        Ok(kind) => tracing::info!("vi_body [saved look]: the last piece of clothing can come off ({kind})"),
        Err(e) => tracing::warn!("vi_body [saved look]: the last piece stays on: {e}"),
    }
    let result = unsafe {
        detour::redirect_call(
            base + FILL_CALL,
            base + FILL,
            vi_saved_look_shim as *const () as usize,
            &ORIGINAL,
        )
    };
    match result {
        Ok(()) => tracing::info!("vi_body [saved look]: saved outfits stay without the game's default clothes"),
        Err(e) => tracing::warn!("vi_body [saved look]: unavailable: {e}"),
    }
    let result = unsafe {
        detour::redirect_call(
            base + REQUEST_FILL_CALL,
            base + REQUEST_FILL,
            fill_request as *const () as usize,
            &REQUEST_ORIGINAL,
        )
    };
    if let Err(e) = result {
        tracing::warn!("vi_body [saved look]: default clothes may show for a moment after loading: {e}");
    }
    // push rbp, push r15, push r14
    let result = unsafe {
        detour::detour_or_chain(
            base + FILL,
            &[0x55, 0x41, 0x57, 0x41, 0x56],
            &[],
            vi_fill_shim as *const () as usize,
            &FILL_ORIGINAL,
        )
    };
    match result {
        Ok(kind) => tracing::info!("vi_body [saved look]: empty slots stay empty, the game's default clothes come out ({kind})"),
        Err(e) => tracing::warn!("vi_body [saved look]: the game's default clothes stay possible: {e}"),
    }
    for at in FALLBACK_CALLS {
        let result = unsafe {
            detour::redirect_call(base + at, base + FALLBACK, fallback as *const () as usize, &FALLBACK_ORIGINAL)
        };
        if let Err(e) = result {
            tracing::warn!("vi_body [saved look]: fallback outfit at {at:#x} not watched: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footwear_is_kept_off_only_her_own_look_while_she_wears_none() {
        const BOOTS: u32 = 1;
        const SHIRT: u32 = 2;
        const DRESS: u32 = 3;
        const HAIR: u32 = 4;
        let slot = |i| match i {
            BOOTS => Some(0x777E_C6EF),
            SHIRT | DRESS => Some(wardrobe_naked::FULL_NAKED_STRIP[0]),
            _ => None,
        };
        let off = |asked: &[u32], worn| unwanted_footwear(asked, worn, slot);
        assert_eq!(off(&[BOOTS, HAIR], Some(&[HAIR])), vec![BOOTS], "nude");
        assert_eq!(off(&[BOOTS, SHIRT], Some(&[SHIRT])), vec![BOOTS], "dressed, no shoes");
        assert!(off(&[BOOTS, DRESS], Some(&[SHIRT])).is_empty(), "another outfit keeps its boots");
        assert!(off(&[BOOTS, SHIRT], Some(&[SHIRT, BOOTS])).is_empty(), "she has footwear on");
        assert!(off(&[BOOTS], None).is_empty(), "not yet known what she wears");
        let base = 0x1_4000_0000;
        let chain = [0x3eb_39c7, 0x3e8_eb30, 0x3e8_466f];
        assert!(by_force_apply(base, |i| chain.get(i).map(|v| base + v)));
        assert!(!by_force_apply(base, |i| chain[..2].get(i).map(|v| base + v)));
    }

    #[test]
    fn only_a_leads_saved_look_with_items_is_kept() {
        assert!(keeps(true, LUCIA, None, || 1));
        assert!(keeps(true, JASON, None, || 36));
        assert!(keeps(true, LUCIA, Some(LUCIA), || 36));
        assert!(!keeps(true, JASON, Some(LUCIA), || 36), "called up: the game dresses him");
        assert!(keeps(true, JASON, Some(JASON), || 36), "switched to him: the rule follows");
        assert!(!keeps(true, LUCIA, Some(JASON), || 36));
        assert!(!keeps(true, LUCIA, None, || 0));
        assert!(!keeps(false, LUCIA, None, || 36));
        assert!(!keeps(true, 0x1234_5678, None, || panic!("others are not looked up")));
    }

    #[test]
    fn everyone_else_reaches_the_games_code_with_all_arguments() {
        extern "win64" fn fill(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64) -> u64 {
            a + 10 * b + 100 * c + 1_000 * d + 10_000 * e + 100_000 * f
        }
        ORIGINAL.store(fill as *const () as usize, Ordering::Release);
        let shim: extern "win64" fn(u64, u64, u64, u64, u64, u64) -> u64 =
            unsafe { std::mem::transmute(vi_saved_look_shim as *const ()) };
        // Whatever ebp holds here, it is not one of the two leads.
        assert_eq!(shim(1, 2, 3, 4, 5, 6), 654_321);
        ORIGINAL.store(0, Ordering::Release);
    }

    #[test]
    fn a_fill_without_the_player_goes_on_with_all_arguments() {
        extern "win64" fn game(a: u64, b: u64, c: u64, d: u64, e: u64, f: u64) -> u64 {
            a + 10 * b + 100 * c + 1_000 * d + 10_000 * e + 100_000 * f
        }
        FILL_ORIGINAL.store(game as *const () as usize, Ordering::Release);
        let shim: extern "win64" fn(u64, u64, u64, u64, u64, u64) -> u64 =
            unsafe { std::mem::transmute(vi_fill_shim as *const ()) };
        assert_eq!(shim(1, 2, 3, 4, 5, 6), 654_321);
        FILL_ORIGINAL.store(0, Ordering::Release);
    }

    #[test]
    fn the_guard_is_for_the_leads_as_player_or_in_the_wardrobe() {
        assert!(guards(true, false, true, true, false), "the player");
        assert!(guards(true, false, true, true, true), "the player in the wardrobe");
        assert!(guards(true, false, true, false, true), "the wardrobe preview");
        assert!(!guards(true, false, true, false, false), "a story scene's copy of Lucia");
        assert!(!guards(true, false, false, true, true), "anyone else");
        assert!(!guards(false, false, true, true, false), "switched off");
    }

    #[test]
    fn a_nested_fill_goes_on_to_the_game() {
        assert!(!guards(true, true, true, true, true));
        // The flag is per thread: another thread's fill is guarded as usual.
        FILLING.set(true);
        let other = std::thread::spawn(|| FILLING.get()).join().unwrap();
        FILLING.set(false);
        assert!(!other);
    }

    #[test]
    fn hoodie_and_pants_come_out_but_underwear_stays() {
        const HOODIES: u32 = 0x70D4_BE6A;
        const PANTS: u32 = 0x1D4C_528A;
        const SHOES: u32 = 0xD7C6_BADD;
        const TANK_TOPS: u32 = 0x3F50_F104;
        assert!(is_default_clothes(0x1BE2_FD88, HOODIES), "grey hoodie");
        assert!(is_default_clothes(0x1234_5678, PANTS));
        assert!(is_default_clothes(0x1234_5678, SHOES));
        assert!(is_default_clothes(0x1234_5678, TANK_TOPS), "another tank top");
        // Hide Underwear off: the game's underwear and base top are left to it, so she is never bare by this guard.
        assert!(is_default_clothes(0x18CD_978D, TANK_TOPS), "the game's cropped top fills an empty slot like any other");
        assert!(!is_default_clothes(0x4940_0CA6, 0xA997_270C), "the game's bra");
        assert!(!is_default_clothes(0x1234_5678, 0xA997_270C), "any bra");
        assert!(!is_default_clothes(0xAD9D_1171, 0x768B_C00A), "G-string");
        assert!(!is_default_clothes(0x1234_5678, 0x3459_6CE1), "base top");
        assert!(!is_default_clothes(0x1234_5678, 0x864B_03AE), "hair");
    }

    #[test]
    fn the_switch_follows_the_file() {
        set_keep_empty_slots(false);
        assert!(!KEEP_EMPTY_SLOTS.load(Ordering::Relaxed));
        set_keep_empty_slots(true);
        assert!(KEEP_EMPTY_SLOTS.load(Ordering::Relaxed));
        assert!(body_core::GarmentRefitConfig::default().keep_empty_slots);
        let old: body_core::GarmentRefitConfig = serde_json::from_str(r#"{"jacket_room": false}"#).unwrap();
        assert!(old.keep_empty_slots, "a file without the key keeps empty slots empty");
    }

    #[test]
    fn an_empty_look_shows_one_item_only_meanwhile() {
        #[repr(C)]
        struct Look {
            room: u32,
            count: u32,
            items: usize,
        }
        let mut look = Look { room: 0, count: 0, items: 0x1234 };
        let at = &raw mut look as usize;
        let read = || unsafe { ((at + 4) as *const u32).read_volatile() };
        let first = || unsafe { *(((at + 8) as *const usize).read_volatile() as *const [u32; 2]) };
        assert_eq!(unsafe { with_one_item(at, &[7, 8], || (read(), first())) }, (1, [7, 8]));
        assert_eq!((look.room, look.count, look.items), (0, 0, 0x1234));
        look.count = 3;
        assert_eq!(unsafe { with_one_item(at, &NO_PIECE, || (read(), first())) }, (1, NO_PIECE));
        assert_eq!((look.room, look.count, look.items), (0, 3, 0x1234), "the outfit is as it was");
    }

    #[test]
    fn the_piece_that_was_asked_for_is_known() {
        assert_eq!(asked_for(0), 0, "only a fill");
        assert_eq!(asked_for([0x65A5_57A0u32, 0x44E2_1C90].as_ptr() as usize), 0x65A5_57A0);
    }

    #[test]
    fn an_outfit_is_worn_only_without_other_clothes_on() {
        const SUIT: u32 = 0x65A5_57A0;
        const HOOPS: u32 = 0x4F4A_1246;
        let denim = [(0x26AC_DD66, 0xB82D_0DBA), (0xDAF6_AC13, 0x9173_11A8), (0xC30F_DF1B, 0xB717_4333), (HOOPS, 0x1B2A_E76C)];
        assert!(is_only_part(&[HOOPS], &denim), "earrings alone are not the denim outfit");
        assert!(is_only_part(&[SUIT, HOOPS], &denim), "the suit is not on her, the game says so too");
        let all: Vec<u32> = denim.iter().map(|w| w.0).collect();
        assert!(!is_only_part(&all, &denim), "this is what she wears");
        let mut more = denim.to_vec();
        more.extend([(1, 0x7505_EF42), (2, 0x9925_C067), (3, 0xD49A_5421), (0xAD9D_1171, 0x768B_C00A), (4, 0x864B_03AE)]);
        assert!(!is_only_part(&all, &more), "a mask, a hat, shades, underwear and hair change nothing");
        assert!(!is_only_part(&[], &denim), "an empty outfit is left to the game");
    }

    #[test]
    fn only_layered_pieces_come_back() {
        let pair = |over, under| body_core::outfits::Layered { over, under, over_place: 1, under_place: 2 };
        layers::keep(&[pair(0xF1, 0xF2)]);
        let look = |items: &[u32]| items.iter().map(|&i| [i, 7]).collect::<Vec<_>>();
        assert_eq!(layered_gone(&look(&[0xF1, 0xF2, 0xF3]), &look(&[0xF1])), [[0xF2, 7]]);
        assert_eq!(layered_gone(&look(&[0xF1, 0xF2, 0xF3]), &look(&[0xF2])), [[0xF1, 7]]);
        assert!(layered_gone(&look(&[0xF1, 0xF2]), &look(&[0xF3])).is_empty(), "both are gone");
        assert!(layered_gone(&look(&[0xF1, 0xF3]), &look(&[0xF1])).is_empty());
    }
}
