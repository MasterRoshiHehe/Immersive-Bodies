//! Face shape, the part that is on the skin: jaw, chin, cheeks, nose, mouth (`body_core::face_shape`).
//!
//! The game moves the skin of a face with its own network, on top of the positions of the head mesh. So these shapes
//! are written into the head mesh in the game's memory, and the face keeps moving as before. Only the close-up heads of
//! Lucia's and Jason's kind are understood; with another character's head the sliders rest.
//!
//! What the head mesh looks like, how it is found from the person, and when it must be left alone is Modmee's work
//! (`source/src/facemesh.inc`, `sculpt.inc`, `face_display.inc`, GPL-3.0-or-later). Its rules are kept:
//! - nothing is written while the played character changes or the game loads, nor for 8 s after it (the heads are moved
//!   and freed then);
//! - right before a write the head must still be named by the person, and hold exactly the words that were left in it;
//! - at the start of all sliders the game's own words go back.
//!
//! What differs: only the person's own pieces are searched, on a thread of its own, never the whole memory.

use std::collections::HashMap;
use std::sync::{Mutex, mpsc};

use body_core::face_shape::{FaceShape, Landmarks, Skin, displace, skin_values};
use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleA;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_IMAGE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE,
    PAGE_EXECUTE_WRITECOPY, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::runner_callback::{Name, follow_callback, leaves_for_nothing};
use crate::rva::{self, is_valid_ptr};
use crate::wardrobe_studio::read_safe;

/// Mesh kind and first streams of the close-up heads of the two leads.
const HEAD_KIND: u64 = 0x03d6_c426_0000_4042;
const HEADER: usize = 0x80;
const OBJECT: usize = 0x400;
const PIECE: usize = 0x50;
const MAX_PIECES: u32 = 64;
/// A person's pieces lead to a few thousand objects at most.
const MAX_OBJECTS: usize = 20_000;

/// The game's fill of a vertex buffer, which the runner replaces with its own, and its three window globals.
const RVA_FILL: usize = 0x009B_1CC0;
const RVA_WINDOWS: [usize; 3] = [0x09E1_DAC0, 0x09E1_DAC8, 0x09E1_DAD0];
/// Not zero while the game changes who is played.
const RVA_SWITCH_BUSY: usize = 0x0A95_15A0;

pub(crate) const QUIET_MS: u64 = 8_000;
const CHECK_MS: u64 = 1_000;
/// Between two writes while a slider is held.
const WRITE_MS: u64 = 60;
const RETRY_MS: u64 = 2_000;

/// What the editor tells the player about these sliders.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// Not looked for yet, or waiting after a change of character.
    Waiting,
    Ready,
    /// The head this person wears is of another kind.
    OtherHead,
    /// The runner's way to show a change was not found.
    NoRefresh,
}

pub(crate) fn read_words(at: usize, count: usize) -> Option<Vec<u64>> {
    let mut out = vec![0u64; count];
    let mut got = 0;
    let ok = is_valid_ptr(at)
        && unsafe {
            ReadProcessMemory(GetCurrentProcess(), at as _, out.as_mut_ptr().cast(), count * 8, &mut got)
        } != 0;
    (ok && got == count * 8).then_some(out)
}

pub(crate) fn write_words(at: usize, words: &[u64]) -> bool {
    let mut done = 0;
    let bytes = words.len() * 8;
    unsafe { WriteProcessMemory(GetCurrentProcess(), at as _, words.as_ptr().cast(), bytes, &mut done) != 0 && done == bytes }
}

/// A position: 24 bits up, 24 bits forward, 16 bits to the side.
fn unpack(q: u64) -> [u32; 3] {
    [
        ((q >> 16 & 0xffff) << 8 | q & 0xff) as u32,
        ((q >> 32 & 0xffff) << 8 | q >> 8 & 0xff) as u32,
        (q >> 48) as u32,
    ]
}

fn pack([up, fwd, side]: [u32; 3]) -> u64 {
    let (a, b, c) = (u64::from(up), u64::from(fwd), u64::from(side));
    (a >> 8 & 0xffff) << 16 | a & 0xff | (b >> 8 & 0xffff) << 32 | (b & 0xff) << 8 | (c & 0xffff) << 48
}

/// Where a head mesh is and how its positions are packed.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Head {
    at: usize,
    points: usize,
    base: [f32; 3],
    step: [f32; 3],
}

impl Head {
    fn read(at: usize) -> Option<Self> {
        if at & 0xFFFF != 0 {
            return None;
        }
        Self::parse(at, &read_safe::<[u32; HEADER / 4]>(at)?)
    }

    fn parse(at: usize, h: &[u32; HEADER / 4]) -> Option<Self> {
        if u64::from(h[0]) | u64::from(h[1]) << 32 != HEAD_KIND {
            return None;
        }
        // The positions run from the header to the next stream.
        let end = h[1..23].iter().map(|v| (v >> 8) as usize * 2).filter(|&o| o > HEADER).min()?;
        let three = |i: usize| [h[i], h[i + 1], h[i + 2]].map(f32::from_bits);
        let head = Self { at, points: (end - HEADER) / 8, base: three(0x18), step: three(0x1C) };
        let sane = (1_000..200_000).contains(&head.points)
            && head.base.iter().all(|v| v.is_finite())
            && head.step.iter().all(|v| v.is_finite() && *v > 0.0);
        sane.then_some(head)
    }

    fn words(&self) -> Option<Vec<u64>> {
        read_words(self.at + HEADER, self.points)
    }

    /// Model space: side, forward (the face looks to minus), up.
    fn point(&self, q: u64) -> [f64; 3] {
        let v = unpack(q);
        let at = |i: usize| f64::from(self.base[i]) + f64::from(self.step[i]) * f64::from(v[i]);
        [at(2), at(1), at(0)]
    }

    fn word(&self, p: [f64; 3]) -> u64 {
        let q = |v: f64, i: usize, most: f64| {
            ((v - f64::from(self.base[i])) / f64::from(self.step[i])).round().clamp(0.0, most) as u32
        };
        pack([q(p[2], 0, 16_777_215.0), q(p[1], 1, 16_777_215.0), q(p[0], 2, 65_535.0)])
    }

    /// The game's own `words` with the shapes on top. A point no shape reaches keeps its word exactly.
    fn shaped(&self, words: &[u64], shapes: &[(Skin, f32)]) -> Option<Vec<u64>> {
        let points: Vec<[f64; 3]> = words.iter().map(|&q| self.point(q)).collect();
        let near: Vec<[f32; 3]> = points.iter().map(|p| p.map(|v| v as f32)).collect();
        let marks = Landmarks::find(&near)?;
        let out = words.iter().zip(&points).zip(&near).map(|((&q, p), &n)| {
            let mut d = [0.0f32; 3];
            for &(shape, v) in shapes {
                let m = displace(shape, v, n, &marks);
                (0..3).for_each(|i| d[i] += m[i]);
            }
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if len > 1e-6 && len.is_finite() {
                self.word([p[0] + f64::from(d[0]), p[1] + f64::from(d[1]), p[2] + f64::from(d[2])])
            } else {
                q
            }
        });
        Some(out.collect())
    }
}

/// The cells that lead from a model of a piece to its head: the model names an object, the object names the head.
/// `object` 0: the model names the head itself.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Trail {
    model: usize,
    first: usize,
    object: usize,
    second: usize,
    head: usize,
}

impl Trail {
    fn holds(&self) -> bool {
        (self.object == 0 || read_safe::<usize>(self.first) == Some(self.object))
            && read_safe::<usize>(self.second) == Some(self.head)
    }
}

pub(crate) fn plain(v: usize) -> bool {
    is_valid_ptr(v) && v & 7 == 0
}

/// The models of the pieces a person shows, up to three per piece, one for each level of detail.
fn models(ped: usize) -> Vec<usize> {
    let list = || {
        let handler = read_safe::<usize>(ped + rva::ENT_DRAW_HANDLER_OFF).filter(|&p| plain(p))?;
        let look = read_safe::<usize>(handler + rva::DRAW_HANDLER_VAR_COMP_OFF).filter(|&p| plain(p))?;
        let count = read_safe::<u32>(look + 0x28).filter(|&n| n > 0 && n <= MAX_PIECES)?;
        let pieces = read_safe::<usize>(look + 0x30).filter(|&p| plain(p))?;
        read_words(pieces, count as usize * PIECE / 8)
    };
    let words = list().unwrap_or_default();
    words.chunks_exact(PIECE / 8).flat_map(|p| [p[0], p[3], p[6]]).map(|m| m as usize).filter(|&m| plain(m)).collect()
}

/// Up to `OBJECT` bytes, less where the next page cannot be read.
fn object(at: usize) -> Vec<u64> {
    read_words(at, OBJECT / 8)
        .or_else(|| {
            let rest = 0x1000 - (at & 0xFFF);
            if rest >= 8 && rest < OBJECT { read_words(at, rest / 8) } else { None }
        })
        .unwrap_or_default()
}

/// Follows the models to a head of the leads' kind: named by the model, or by an object the model names.
fn find_head(models: &[usize]) -> Option<Trail> {
    let mut seen = std::collections::HashSet::new();
    let head_at = |v: u64| Head::read(v as usize).map(|h| h.at);
    for &model in models {
        if !seen.insert(model) {
            continue;
        }
        let cells = object(model);
        for (i, &v) in cells.iter().enumerate() {
            if let Some(head) = head_at(v) {
                return Some(Trail { model, first: 0, object: 0, second: model + i * 8, head });
            }
        }
        for (i, &v) in cells.iter().enumerate() {
            let at = v as usize;
            if !plain(at) || seen.len() > MAX_OBJECTS || !seen.insert(at) {
                continue;
            }
            for (k, &w) in object(at).iter().enumerate() {
                if let Some(head) = head_at(w) {
                    return Some(Trail { model, first: model + i * 8, object: at, second: at + k * 8, head });
                }
            }
        }
    }
    None
}

/// A head our words are in, or were last seen in.
struct Worn {
    trail: Trail,
    head: Head,
    /// The game's own words.
    own: Vec<u64>,
    /// Ours, while they are in.
    ours: Option<Vec<u64>>,
    applied: Vec<(Skin, f32)>,
    /// The words are in, but the renderer has not been told.
    unseen: bool,
}

impl Worn {
    fn current(&self) -> &[u64] {
        self.ours.as_deref().unwrap_or(&self.own)
    }
}

pub(crate) type Refresh = unsafe extern "system" fn(*const [u64; 3], usize, usize);
pub(crate) type Note = unsafe extern "system" fn(*const [u64; 3]);
pub(crate) type Pieces = unsafe extern "system" fn(usize, usize);

#[derive(Clone, Copy)]
pub(crate) enum Renderer {
    Whole(Refresh),
    Split(Note, Pieces),
}

/// `true` when `len` bytes at `at` lie in the runner's own program, in code or in data.
fn in_runner(at: usize, len: usize, code: bool) -> bool {
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let size = size_of::<MEMORY_BASIC_INFORMATION>();
    if unsafe { VirtualQuery(at as _, &mut m, size) } != size {
        return false;
    }
    let runs = matches!(
        m.Protect & 0xff,
        PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY
    );
    m.AllocationBase == unsafe { GetModuleHandleA(std::ptr::null()) }
        && m.State == MEM_COMMIT
        && m.Type == MEM_IMAGE
        && m.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0
        && runs == code
        && at - m.BaseAddress as usize + len <= m.RegionSize
}

/// `Ok(None)`: not there yet, ask again later. `Err`: this runner does it in a way that is not understood.
pub(crate) fn find_renderer(base: usize) -> Result<Option<Renderer>, &'static str> {
    let Some(jump) = read_safe::<[u8; 5]>(base + RVA_FILL).filter(|j| j[0] == 0xE9) else { return Ok(None) };
    let by = i32::from_le_bytes([jump[1], jump[2], jump[3], jump[4]]);
    let mut hook = (base + RVA_FILL + 5).wrapping_add_signed(by as isize);
    if !in_runner(hook, 0x100, true) {
        // `jmp [rip+0]; <address>` near the game, where the runner's own code is out of reach.
        match read_safe::<[u8; 14]>(hook) {
            Some([0xFF, 0x25, 0, 0, 0, 0, to @ ..]) => hook = usize::from_le_bytes(to),
            _ => return Ok(None),
        }
        if !in_runner(hook, 0x100, true) {
            return Ok(None);
        }
    }
    let code = read_safe::<[u8; 0x100]>(hook).ok_or("its callback cannot be read")?;
    let slot = |at: usize| {
        let to = if in_runner(at, 8, false) { read_safe::<usize>(at) } else { None };
        match RVA_WINDOWS.iter().position(|w| to == Some(base + w)) {
            Some(0) => Name::SlotA,
            Some(1) => Name::SlotSize,
            Some(_) => Name::SlotB,
            None => Name::Unknown,
        }
    };
    let found = follow_callback(&code, hook, slot).ok_or("its callback is not understood")?;
    let start = read_safe::<[u8; 0x80]>(found.filled).filter(|_| in_runner(found.filled, 0x80, true));
    if !start.is_some_and(|s| leaves_for_nothing(&s, found.note.is_none())) {
        return Err("its refresh is not understood");
    }
    Ok(Some(match found.note {
        None => Renderer::Whole(unsafe { std::mem::transmute::<usize, Refresh>(found.filled) }),
        Some(note) if in_runner(note, 16, true) => unsafe {
            Renderer::Split(
                std::mem::transmute::<usize, Note>(note),
                std::mem::transmute::<usize, Pieces>(found.filled),
            )
        },
        Some(_) => return Err("its window call is not understood"),
    }))
}

#[derive(Default)]
struct State {
    ped: usize,
    last_tick: u64,
    quiet_until: u64,
    next_check: u64,
    next_write: u64,
    next_search: u64,
    search: Option<mpsc::Receiver<Option<Trail>>>,
    worn: Option<Worn>,
    /// The game's own words of heads that hold ours, by address: a head met again starts from these.
    left: HashMap<usize, (Vec<u64>, Vec<u64>)>,
    other_head: bool,
    renderer: Option<Renderer>,
    next_renderer: u64,
    no_renderer: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

pub fn status() -> Status {
    let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    match guard.as_ref() {
        Some(s) if s.no_renderer => Status::NoRefresh,
        Some(s) if s.worn.is_some() && s.renderer.is_some() => Status::Ready,
        Some(s) if s.other_head => Status::OtherHead,
        _ => Status::Waiting,
    }
}

/// Whom the shapes are for, and which. Set by every scan of the people around.
static TARGET: Mutex<Option<(usize, Vec<(Skin, f32)>)>> = Mutex::new(None);

/// Script thread: the played person and the face they should show.
pub fn aim(target: Option<(usize, &FaceShape)>) {
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = target.map(|(ped, shape)| (ped, skin_values(shape)));
}

/// The game is changing who is played.
pub(crate) fn switch_busy(base: usize) -> bool {
    read_safe::<u8>(base + RVA_SWITCH_BUSY) != Some(0)
}

/// Script thread, every tick. `watch`: the editor is open, so the head is looked for even while all sliders are at
/// their start.
pub fn tick(now: u64, watch: bool) {
    let base = rva::base();
    if base == 0 {
        return;
    }
    let (ped, want) = match TARGET.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        Some((ped, want)) => (Some(ped), want),
        None => (None, Vec::new()),
    };
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() && want.is_empty() && !watch {
        return;
    }
    let s = guard.get_or_insert_default();
    if s.quiet(now, ped.unwrap_or(0), switch_busy(base)) {
        return;
    }
    let Some(ped) = ped else { return };
    s.find_renderer(now, base);
    if s.renderer.is_none() {
        return;
    }
    s.check(now, ped, watch || !want.is_empty());
    s.apply(now, base, want);
}

impl State {
    /// A change of character, a load or a pause: forget the head without touching it, and wait.
    fn quiet(&mut self, now: u64, ped: usize, busy: bool) -> bool {
        let gap = self.last_tick != 0 && now.saturating_sub(self.last_tick) > 1_000;
        let first = self.last_tick == 0;
        self.last_tick = now;
        if busy || gap || (ped != self.ped && !first) {
            if let Some(w) = self.worn.take()
                && let Some(ours) = w.ours
            {
                self.left.insert(w.head.at, (w.own, ours));
            }
            self.quiet_until = now + QUIET_MS;
            self.search = None;
            self.next_search = 0;
            self.other_head = false;
        }
        self.ped = ped;
        now < self.quiet_until
    }

    fn find_renderer(&mut self, now: u64, base: usize) {
        if self.renderer.is_some() || self.no_renderer || now < self.next_renderer {
            return;
        }
        self.next_renderer = now + RETRY_MS;
        match find_renderer(base) {
            Ok(None) => {}
            Ok(Some(r)) => {
                tracing::info!("vi_body [face]: the runner's refresh of a mesh was found");
                self.renderer = Some(r);
            }
            Err(why) => {
                tracing::warn!("vi_body [face]: jaw, chin, cheek, nose and mouth shapes are off with this runner: {why}");
                self.no_renderer = true;
            }
        }
    }

    /// Is the head still worn, and does it still hold what was left in it? Else look for the one that is worn.
    fn check(&mut self, now: u64, ped: usize, wanted: bool) {
        if let Some(rx) = &self.search {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                got => {
                    self.search = None;
                    self.next_search = now + RETRY_MS;
                    self.take(got.ok().flatten().filter(Trail::holds));
                }
            }
        }
        if now < self.next_check {
            return;
        }
        self.next_check = now + CHECK_MS;
        if let Some(w) = &mut self.worn {
            let worn = w.trail.holds() && Head::read(w.head.at) == Some(w.head) && models(ped).contains(&w.trail.model);
            let words = if worn { w.head.words() } else { None };
            match words {
                Some(words) if words == w.current() => return,
                // The game put its own back: ours goes in again.
                Some(words) if words == w.own => {
                    w.ours = None;
                    w.applied.clear();
                    return;
                }
                // Another head was loaded in its place. Its words are its own.
                Some(words) => {
                    tracing::info!("vi_body [face]: the head was loaded again");
                    self.left.remove(&w.head.at);
                    w.own = words;
                    w.ours = None;
                    w.applied.clear();
                    return;
                }
                None => {
                    if let Some(Worn { head, own, ours: Some(ours), .. }) = self.worn.take() {
                        self.left.insert(head.at, (own, ours));
                    }
                }
            }
        }
        if wanted && now >= self.next_search && self.search.is_none() {
            let models = models(ped);
            let (tx, rx) = mpsc::channel();
            self.search = Some(rx);
            std::thread::spawn(move || tx.send(find_head(&models)));
        }
    }

    fn take(&mut self, trail: Option<Trail>) {
        let head = trail.and_then(|t| Head::read(t.head).map(|h| (t, h)));
        let Some((trail, head)) = head else {
            if !self.other_head {
                tracing::info!("vi_body [face]: no close-up head of Lucia's or Jason's kind on this body, its skin is left alone");
            }
            self.other_head = true;
            return;
        };
        let Some(words) = head.words() else { return };
        self.other_head = false;
        let (own, ours) = match self.left.remove(&head.at) {
            Some((own, ours)) if ours == words => (own, Some(ours)),
            _ => (words, None),
        };
        tracing::info!("vi_body [face]: head at {:#x}, {} points, ours in it: {}", head.at, head.points, ours.is_some());
        self.worn = Some(Worn { trail, head, own, ours, applied: Vec::new(), unseen: false });
    }

    fn apply(&mut self, now: u64, base: usize, want: Vec<(Skin, f32)>) {
        let (Some(w), Some(renderer)) = (&mut self.worn, self.renderer) else { return };
        if now < self.next_write || (!w.unseen && want == w.applied && (want.is_empty() || w.ours.is_some())) {
            return;
        }
        self.next_write = now + WRITE_MS;
        if !w.unseen {
            let next = if want.is_empty() {
                None
            } else {
                let Some(next) = w.head.shaped(&w.own, &want) else {
                    tracing::info!("vi_body [face]: this head does not have the expected face, its skin is left alone");
                    self.worn = None;
                    self.other_head = true;
                    self.next_search = u64::MAX;
                    return;
                };
                Some(next)
            };
            // Right before the write: the same head, worn, with exactly what was left in it.
            if !w.trail.holds() || Head::read(w.head.at) != Some(w.head) || w.head.words().as_deref() != Some(w.current()) {
                self.next_check = 0;
                return;
            }
            let first = w.ours.is_none() && next.is_some();
            if !write_words(w.head.at + HEADER, next.as_ref().unwrap_or(&w.own)) {
                tracing::warn!("vi_body [face]: the head could not be written, its skin is left alone");
                self.worn = None;
                self.next_search = u64::MAX;
                return;
            }
            if first {
                tracing::info!("vi_body [face]: shaping the skin with {} sliders", want.len());
            }
            w.ours = next;
            w.applied = want;
        }
        w.unseen = !show(renderer, base, w.head.at, HEADER + w.head.points * 8);
    }
}

/// Tells the renderer that these bytes changed. `false`: its window is not there yet.
pub(crate) fn show(renderer: Renderer, base: usize, at: usize, len: usize) -> bool {
    let [Some(a), Some(size), Some(b)] = RVA_WINDOWS.map(|w| read_safe::<u64>(base + w)) else { return false };
    if size == 0 {
        return false;
    }
    let windows = [a, size, b];
    unsafe {
        match renderer {
            Renderer::Whole(filled) => filled(&windows, at, len),
            Renderer::Split(note, filled) => {
                note(&windows);
                filled(at, len);
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use body_core::face_shape::{control, set_value};
    use std::alloc::{Layout, alloc_zeroed};

    const BASE: [f32; 3] = [0.42, -0.20, -0.09];
    const STEP: [f32; 3] = [2.0e-8, 2.0e-8, 3.0e-6];

    /// A head in memory as the game holds it, on a 64 KiB border. Never freed: the search may still read it.
    fn head() -> (usize, Vec<u64>) {
        let mut points = Vec::new();
        for i in 0..=80 {
            for j in 0..=80 {
                let (u, w) = (f64::from(i) / 40.0 - 1.0, f64::from(j) / 40.0 - 1.0);
                let r = u * u + w * w;
                if r < 1.0 {
                    let nose = 0.02 * (-(u * u + w * w) * 60.0).exp();
                    points.push([0.075 * u, -0.09 * (1.0 - r).sqrt() - nose, 0.55 + 0.10 * w]);
                }
            }
        }
        let bytes = 0x2_0000;
        let at = unsafe { alloc_zeroed(Layout::from_size_align(bytes, 0x1_0000).unwrap()) } as usize;
        let mut h = [0u32; HEADER / 4];
        h[0] = HEAD_KIND as u32;
        // The second stream of a real head starts where the 8983 positions end; here the count comes from another one.
        h[1] = (HEAD_KIND >> 32) as u32;
        h[5] = (((HEADER + points.len() * 8) / 2) as u32) << 8;
        for i in 0..3 {
            h[0x18 + i] = BASE[i].to_bits();
            h[0x1C + i] = STEP[i].to_bits();
        }
        unsafe { (at as *mut [u32; HEADER / 4]).write(h) };
        let head = Head::read(at).expect("a head");
        assert_eq!(head.points, points.len());
        let words: Vec<u64> = points.iter().map(|&p| head.word(p)).collect();
        assert!(write_words(at + HEADER, &words));
        (at, words)
    }

    #[test]
    fn positions_survive_packing() {
        let (at, words) = head();
        let h = Head::read(at).unwrap();
        for &q in &words {
            assert_eq!(pack(unpack(q)), q);
            assert_eq!(h.word(h.point(q)), q);
        }
        assert_eq!(unpack(pack([0x12_3456, 0xAB_CDEF, 0x9876])), [0x12_3456, 0xAB_CDEF, 0x9876]);
        assert_eq!(Head::read(at + 0x1_0000), None);
    }

    /// A person with two pieces. The second one leads to the head the way Lucia's does: model, object, head.
    fn person(head: usize) -> (usize, usize) {
        let block = |n: usize| Box::leak(vec![0usize; n].into_boxed_slice());
        let object = block(128);
        object[0x368 / 8] = head;
        let model = block(128);
        model[0xB0 / 8] = object.as_ptr() as usize;
        let shirt = block(128);
        let pieces = block(20);
        pieces[0] = shirt.as_ptr() as usize;
        pieces[10 + 3] = model.as_ptr() as usize;
        let look = block(16);
        look[0x28 / 8] = 2;
        look[0x30 / 8] = pieces.as_ptr() as usize;
        let handler = block(64);
        handler[rva::DRAW_HANDLER_VAR_COMP_OFF / 8] = look.as_ptr() as usize;
        let ped = block(16);
        ped[rva::ENT_DRAW_HANDLER_OFF / 8] = handler.as_ptr() as usize;
        (ped.as_ptr() as usize, model.as_ptr() as usize)
    }

    fn jaw(v: f32) -> Vec<(Skin, f32)> {
        let mut s = FaceShape::new();
        set_value(&mut s, control("jaw_wm").unwrap(), v);
        set_value(&mut s, control("nose_u").unwrap(), v / 4.0);
        skin_values(&s)
    }

    static SHOWN: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
    unsafe extern "system" fn filled(_: *const [u64; 3], at: usize, len: usize) {
        SHOWN.lock().unwrap().push((at, len));
    }

    #[test]
    fn a_head_is_found_shaped_and_given_back() {
        let (at, own) = head();
        let (ped, model) = person(at);
        // The three window globals of a made-up game.
        let game = Box::leak(vec![0u64; (RVA_WINDOWS[2] + 0x10) / 8].into_boxed_slice());
        game[RVA_WINDOWS[1] / 8] = 4096;
        let base = game.as_ptr() as usize;

        let trail = find_head(&models(ped)).expect("the head");
        assert_eq!((trail.model, trail.head), (model, at));
        assert!(trail.holds());

        let mut s = State { renderer: Some(Renderer::Whole(filled)), ..State::default() };
        assert!(!s.quiet(1_000, ped, false));
        s.take(Some(trail));
        s.apply(1_000, base, jaw(0.010));
        let ours = Head::read(at).unwrap().words().unwrap();
        let moved = ours.iter().zip(&own).filter(|(a, b)| a != b).count();
        assert!(moved > 50 && moved < own.len() / 2, "{moved} of {}", own.len());
        assert_eq!(SHOWN.lock().unwrap().last(), Some(&(at, HEADER + own.len() * 8)));

        // Nothing new: nothing written. Too soon: later.
        let n = SHOWN.lock().unwrap().len();
        s.apply(5_000, base, jaw(0.010));
        s.apply(5_010, base, jaw(0.008));
        assert_eq!(SHOWN.lock().unwrap().len(), n + 1);
        s.apply(5_020, base, jaw(0.006));
        assert_eq!(SHOWN.lock().unwrap().len(), n + 1);

        // The game puts its own back: ours goes in again.
        assert!(write_words(at + HEADER, &own));
        s.check(6_000, ped, true);
        s.apply(6_100, base, jaw(0.008));
        assert_ne!(Head::read(at).unwrap().words().unwrap(), own);

        // The character changes: not touched for 8 s, then the same head starts from the game's own words.
        assert!(s.quiet(6_900, ped, true));
        assert!(s.worn.is_none() && s.quiet(7_800, ped, false));
        s.take(Some(trail));
        assert_eq!(s.worn.as_ref().unwrap().own, own);

        // A word that is not ours: never written over.
        let mut strange = Head::read(at).unwrap().words().unwrap();
        strange[7] ^= 0xFF;
        assert!(write_words(at + HEADER, &strange));
        s.apply(20_000, base, Vec::new());
        assert_eq!(Head::read(at).unwrap().words().unwrap(), strange);
        assert!(write_words(at + HEADER, &own));
        s.check(21_000, ped, true);
        s.apply(21_000, base, jaw(0.010));
        s.apply(22_000, base, Vec::new());
        assert_eq!(Head::read(at).unwrap().words().unwrap(), own, "all sliders at the start: the game's own words");
    }

    #[test]
    fn it_waits_after_a_change_of_character_or_a_pause() {
        let mut s = State::default();
        assert!(!s.quiet(10, 1, false));
        assert!(!s.quiet(20, 1, false));
        assert!(s.quiet(30, 2, false));
        assert!((1..80).all(|i| s.quiet(30 + i * 100, 2, false)));
        assert!(!s.quiet(8_030, 2, false));
        assert!(s.quiet(9_500, 2, false), "no ticks for more than a second");
        assert!(s.quiet(9_510, 2, true));
    }

    #[test]
    fn a_body_with_another_kind_of_head_is_left_alone() {
        let (at, _) = head();
        unsafe { (at as *mut u32).add(1).write(0x1234_5678) };
        let (ped, _) = person(at);
        assert_eq!(find_head(&models(ped)), None);
        assert!(models(0x1_0000).is_empty());
    }
}
