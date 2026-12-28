//! Lets the front of an open jacket follow the body while it is worn over a top.
//!
//! Most points of such a front are tied in the garment's mesh to a coarse sheet of cloth, which the game can move by
//! itself: above the 12-bit bone number, three of a point's four bone words hold a corner of that sheet and its share.
//! `chest_fit` and `skin_room` only place bones, so they cannot keep a top behind cloth that is not on the bones. Points
//! without these marks, such as the sleeves of the same jacket, follow their bones. So while a jacket is worn over a top
//! the marks are taken out of the mesh in the game's memory, and they are put back when it is not.
//!
//! How the game lays out a drawable is from vicerpf's docs/FORMAT.md (MIT) and JUNKYARD's part.py (GPL-3), how a person
//! leads to the pieces from Modmee (GPL-3). `face_mesh` has the rules for writing to a mesh; they are the same here.

use std::collections::HashMap;
use std::sync::{Mutex, mpsc};

use crate::face_mesh::{self, Renderer, plain, read_words, write_words};
use crate::rva;
use crate::wardrobe_studio::read_safe;

const PIECE: usize = 0x50;
const MAX_PIECES: u32 = 64;
/// Lists of models in a drawable, one for each level of detail.
const LEVELS: [usize; 4] = [0x50, 0x58, 0x60, 0x68];
/// Where a piece's word or an object it names can name a drawable.
const REACH: usize = 0x400;
/// The stream with four bone numbers of a point, 32 bits each.
const BONES: usize = 20;
const BONES_SIZE: u8 = 16;
/// The bone numbers of two words, without the marks.
const NUMBERS: u64 = 0x0000_0FFF_0000_0FFF;

const CHECK_MS: u64 = 1_000;
const RETRY_MS: u64 = 2_000;
/// Worn pieces can read as fewer for a moment while they change.
const KEEP_MS: u64 = 3_000;

/// One vertex buffer of a garment.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Mesh {
    /// The word of a worn piece that leads here.
    piece: usize,
    geometry: usize,
    points: usize,
    len: usize,
    count: usize,
    bones: usize,
}

fn pointer(at: usize) -> Option<usize> {
    read_safe::<usize>(at).filter(|&p| plain(p))
}

impl Mesh {
    /// The mesh and, for each point, whether it lies on the front of the chest. `None`: not a mesh, or one without the
    /// wide bone numbers that can hold marks.
    fn read(piece: usize, geometry: usize) -> Option<Self> {
        let buffer = pointer(geometry + 8)?;
        let points = pointer(buffer + 0x18)?;
        let len = read_safe::<u32>(buffer + 8)? as usize * (read_safe::<u32>(buffer + 0xC)? & 0xFFF) as usize;
        let declaration = pointer(buffer + 0x40)?;
        let count = (read_safe::<u32>(declaration + 0x138)? >> 10) as usize;
        let at = read_safe::<u32>(declaration + 4 * BONES)? as usize;
        let wide = read_safe::<u8>(declaration + 0xD0 + BONES)? == BONES_SIZE;
        let sane = wide
            && (1..=0x1_0000).contains(&count)
            && (0x80..=16 << 20).contains(&len)
            && at >= 0x80
            && at & 3 == 0
            && at + count * 16 <= len;
        sane.then_some(Self { piece, geometry, points, len, count, bones: points + at })
    }

    fn words(&self) -> Option<Vec<u64>> {
        read_words(self.bones, self.count * 2)
    }

    /// Points on the front of the chest, by the positions at the start of the buffer (24, 24 and 16 bits).
    fn front(&self) -> Option<Vec<bool>> {
        let h = read_safe::<[u32; 32]>(self.points)?;
        let axes = [[2, 1, 0], [2, 0, 1], [0, 1, 2]].get(h[0x1B] as usize).copied()?;
        let (base, step) = ([h[0x18], h[0x19], h[0x1A]].map(f32::from_bits), [h[0x1C], h[0x1D], h[0x1E]].map(f32::from_bits));
        let words = read_words(self.points + 0x80, self.count)?;
        Some(words.iter().map(|q| {
            let f = [q >> 8 & 0xFF_FFFF, (q >> 32 & 0xFFFF) << 8 | q & 0xFF, q >> 48];
            let mut p: [f32; 3] = [0.0; 3];
            (0..3).for_each(|k| p[axes[k]] = f[k] as f32 * step[k] + base[k]);
            // Model space: side, forward to minus, up from the bottom of the ribs.
            (0.03..0.15).contains(&p[0].abs()) && p[1] < -0.05 && (0.10..0.33).contains(&p[2])
        }).collect())
    }
}

fn marked(two: &[u64]) -> bool {
    two.iter().any(|w| w & !NUMBERS != 0)
}

/// The words that name what a person wears.
fn pieces(ped: usize) -> Vec<usize> {
    let list = || {
        let look = pointer(pointer(ped + rva::ENT_DRAW_HANDLER_OFF)? + rva::DRAW_HANDLER_VAR_COMP_OFF)?;
        let count = read_safe::<u32>(look + 0x28).filter(|&n| n > 0 && n <= MAX_PIECES)?;
        read_words(pointer(look + 0x30)?, count as usize * PIECE / 8)
    };
    let words = list().unwrap_or_default();
    let mut out: Vec<usize> =
        words.chunks_exact(PIECE / 8).flatten().map(|&w| w as usize).filter(|&w| plain(w)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The geometries of every model of a drawable, `None` where there is no drawable.
fn drawable(at: usize) -> Option<Vec<Vec<usize>>> {
    let mut out = Vec::new();
    for level in LEVELS {
        let Some(list) = pointer(at + level) else { continue };
        let n = read_safe::<u16>(list + 8).filter(|&n| n > 0 && n <= 64)?;
        let first = pointer(list)?;
        for i in 0..usize::from(n) {
            let model = pointer(first + 8 * i)?;
            let (list, n) = (pointer(model + 8)?, read_safe::<u16>(model + 0x36).filter(|&n| n > 0 && n <= 256)?);
            out.push((0..usize::from(n)).map(|k| pointer(list + 8 * k)).collect::<Option<Vec<_>>>()?);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The meshes of a model when its front hangs on the sheet. A knot or a hem that swings by itself stays as it is.
fn loose_front(piece: usize, geometries: &[usize]) -> Vec<(Mesh, Vec<u64>)> {
    let (mut front, mut loose, mut out) = (0, 0, Vec::new());
    for mesh in geometries.iter().filter_map(|&g| Mesh::read(piece, g)) {
        let (Some(words), Some(at)) = (mesh.words(), mesh.front()) else { continue };
        for (two, _) in words.chunks_exact(2).zip(at).filter(|(_, front)| *front) {
            front += 1;
            loose += usize::from(marked(two));
        }
        if marked(&words) {
            out.push((mesh, words));
        }
    }
    if front >= 20 && loose * 2 > front { out } else { Vec::new() }
}

/// Every mesh of what is worn that belongs to a front on the sheet, with the game's own words.
fn find(pieces: &[usize]) -> Vec<(Mesh, Vec<u64>)> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for &piece in pieces {
        let named = (0..REACH).step_by(8).filter_map(|o| pointer(piece + o));
        for at in std::iter::once(piece).chain(named) {
            if seen.insert(at)
                && let Some(models) = drawable(at)
            {
                out.extend(models.iter().flat_map(|m| loose_front(piece, m)));
            }
        }
    }
    let mut once = std::collections::HashSet::new();
    out.retain(|(m, _)| once.insert(m.bones));
    out
}

/// What a clip report and `skin_room` need to know.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Status {
    /// No jacket over a top.
    #[default]
    Idle,
    /// Not looked at yet, or waiting after a change of character.
    Waiting,
    /// Nothing worn has its front on the sheet.
    NoMarks,
    /// The marks are out, the front should follow the bones.
    Cleared,
    /// They are still in, and cannot be taken out.
    Failed,
}

struct Front {
    mesh: Mesh,
    own: Vec<u64>,
    ours: Vec<u64>,
    cleared: bool,
}

#[derive(Default)]
struct State {
    ped: usize,
    last_tick: u64,
    last_wanted: u64,
    quiet_until: u64,
    next_check: u64,
    next_renderer: u64,
    /// The pieces `fronts` was found for.
    looked: Option<Vec<usize>>,
    search: Option<(Vec<usize>, mpsc::Receiver<Vec<(Mesh, Vec<u64>)>>)>,
    fronts: Vec<Front>,
    sample: usize,
    /// The game's own words of meshes that were left without marks, by address.
    left: HashMap<usize, (Mesh, Vec<u64>)>,
    renderer: Option<Renderer>,
    no_renderer: bool,
    status: Status,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The played person, and whether they wear a jacket over a top. Set by every scan of the people around.
static TARGET: Mutex<Option<(usize, bool)>> = Mutex::new(None);

pub fn aim(target: Option<(usize, bool)>) {
    *TARGET.lock().unwrap_or_else(|e| e.into_inner()) = target;
}

pub fn status() -> Status {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(Status::Idle, |s| s.status)
}

/// Every part of what is worn over the chest hangs on the bones, so that placing bones is enough.
pub fn on_bones() -> bool {
    matches!(status(), Status::NoMarks | Status::Cleared)
}

/// Script thread, every tick.
pub fn tick(now: u64) {
    let base = rva::base();
    let target = *TARGET.lock().unwrap_or_else(|e| e.into_inner());
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if base == 0 || (guard.is_none() && !target.is_some_and(|t| t.1)) {
        return;
    }
    let s = guard.get_or_insert_default();
    s.step(now, base, target, face_mesh::switch_busy(base));
}

impl State {
    fn step(&mut self, now: u64, base: usize, target: Option<(usize, bool)>, busy: bool) {
        let (ped, wanted) = target.unwrap_or((0, false));
        if self.quiet(now, ped, busy) {
            self.say(if wanted { Status::Waiting } else { Status::Idle });
            return;
        }
        if wanted {
            self.last_wanted = now;
        }
        let want = self.last_wanted != 0 && now - self.last_wanted < KEEP_MS;
        if ped == 0 || now < self.next_check || (!want && self.fronts.is_empty() && self.status == Status::Idle) {
            return;
        }
        self.next_check = now + CHECK_MS;
        if !self.find_renderer(now, base) {
            self.say(if !want { Status::Idle } else if self.no_renderer { Status::Failed } else { Status::Waiting });
            return;
        }
        let worn = pieces(ped);
        self.drop_unworn(&worn);
        if want && !self.look(&worn) {
            self.say(Status::Waiting);
            return;
        }
        let done = self.as_left(want) || self.write(base, want);
        self.say(match (want, done) {
            (false, _) => Status::Idle,
            (true, false) => Status::Failed,
            (true, true) if self.fronts.is_empty() => Status::NoMarks,
            (true, true) => Status::Cleared,
        });
    }

    /// A change of character, a load or a pause: forget the meshes without touching them, and wait.
    fn quiet(&mut self, now: u64, ped: usize, busy: bool) -> bool {
        let first = self.last_tick == 0;
        let gap = !first && now.saturating_sub(self.last_tick) > 1_000;
        self.last_tick = now;
        if busy || gap || (ped != self.ped && !first) {
            self.drop_unworn(&[]);
            self.search = None;
            self.looked = None;
            self.last_wanted = 0;
            self.quiet_until = now + face_mesh::QUIET_MS;
        }
        self.ped = ped;
        now < self.quiet_until
    }

    fn find_renderer(&mut self, now: u64, base: usize) -> bool {
        if self.renderer.is_none() && !self.no_renderer && now >= self.next_renderer {
            self.next_renderer = now + RETRY_MS;
            match face_mesh::find_renderer(base) {
                Ok(found) => self.renderer = found,
                Err(why) => {
                    tracing::warn!("vi_body [jacket front]: jackets keep the game's own cloth with this runner: {why}");
                    self.no_renderer = true;
                }
            }
        }
        self.renderer.is_some()
    }

    fn drop_unworn(&mut self, worn: &[usize]) {
        for f in self.fronts.extract_if(.., |f| !worn.contains(&f.mesh.piece)) {
            if f.cleared {
                self.left.insert(f.mesh.bones, (f.mesh, f.own));
            }
        }
    }

    /// `true` once the fronts of exactly these pieces are known.
    fn look(&mut self, worn: &[usize]) -> bool {
        if self.looked.as_deref() == Some(worn) {
            return true;
        }
        match self.search.take() {
            Some((of, rx)) if of == worn => match rx.try_recv() {
                Ok(found) => {
                    self.take(found, worn);
                    return true;
                }
                Err(mpsc::TryRecvError::Empty) => self.search = Some((of, rx)),
                Err(mpsc::TryRecvError::Disconnected) => {}
            },
            _ => {
                let (tx, rx) = mpsc::channel();
                let of = worn.to_vec();
                self.search = Some((of.clone(), rx));
                std::thread::spawn(move || tx.send(find(&of)));
            }
        }
        false
    }

    fn take(&mut self, found: Vec<(Mesh, Vec<u64>)>, worn: &[usize]) {
        for (mesh, own) in found {
            if !self.fronts.iter().any(|f| f.mesh.bones == mesh.bones) {
                self.left.remove(&mesh.bones);
                let ours = own.iter().map(|w| w & NUMBERS).collect();
                self.fronts.push(Front { mesh, own, ours, cleared: false });
            }
        }
        // Meshes that are worn again and still without marks.
        for (_, (mesh, own)) in self.left.extract_if(|_, (m, _)| worn.contains(&m.piece)) {
            let ours: Vec<u64> = own.iter().map(|w| w & NUMBERS).collect();
            if Mesh::read(mesh.piece, mesh.geometry) == Some(mesh) && mesh.words().as_ref() == Some(&ours) {
                self.fronts.push(Front { mesh, own, ours, cleared: true });
            }
        }
        self.looked = Some(worn.to_vec());
        let points: usize = self.fronts.iter().map(|f| f.own.chunks_exact(2).filter(|p| marked(p)).count()).sum();
        tracing::info!("vi_body [jacket front]: {} meshes with {points} points on the game's own cloth", self.fronts.len());
    }

    /// All is as it should be, by a look at one mesh, another one each time: a garment is loaded again as a whole.
    fn as_left(&mut self, clear: bool) -> bool {
        if !clear || self.fronts.is_empty() || !self.fronts.iter().all(|f| f.cleared) {
            return false;
        }
        self.sample = (self.sample + 1) % self.fronts.len();
        let f = &self.fronts[self.sample];
        Mesh::read(f.mesh.piece, f.mesh.geometry) == Some(f.mesh) && f.mesh.words().as_ref() == Some(&f.ours)
    }

    /// Takes the marks out, or puts them back. `false` where a mesh is not as it was left.
    fn write(&mut self, base: usize, clear: bool) -> bool {
        let Some(renderer) = self.renderer else { return false };
        let (mut good, mut lost) = (true, false);
        for f in &mut self.fronts {
            // Right before the write: the same mesh, with exactly the game's words or ours in it.
            let words = if Mesh::read(f.mesh.piece, f.mesh.geometry) == Some(f.mesh) { f.mesh.words() } else { None };
            let (from, to) = if clear { (&f.own, &f.ours) } else { (&f.ours, &f.own) };
            match words {
                Some(w) if w == *to => {
                    f.cleared = clear;
                    continue;
                }
                Some(w) if w == *from => {}
                _ => {
                    (good, lost) = (false, true);
                    continue;
                }
            }
            if write_words(f.mesh.bones, to) && face_mesh::show(renderer, base, f.mesh.points, f.mesh.len) {
                f.cleared = clear;
            } else {
                // Not shown: the old words again, so that the next check tries both.
                write_words(f.mesh.bones, from);
                good = false;
            }
        }
        if lost {
            self.drop_unworn(&[]);
            self.looked = None;
        } else if !clear && good {
            self.fronts.clear();
            self.looked = None;
        }
        good
    }

    fn say(&mut self, status: Status) {
        if self.status != status {
            tracing::info!("vi_body [jacket front]: {:?} -> {status:?}", self.status);
            self.status = status;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARK: u64 = 0x1B00_0000_7CFF_0000;

    fn block(words: usize) -> &'static mut [u64] {
        Box::leak(vec![0u64; words].into_boxed_slice())
    }

    fn at(b: &[u64]) -> usize {
        b.as_ptr() as usize
    }

    fn put<T>(b: &mut [u64], offset: usize, v: T) {
        assert!(offset + size_of::<T>() <= b.len() * 8);
        unsafe { b.as_mut_ptr().byte_add(offset).cast::<T>().write_unaligned(v) };
    }

    /// A drawable of one model with one mesh of `n` points on the front of the chest, the first `loose` of them marked.
    fn garment(n: usize, loose: usize) -> (usize, usize) {
        let bones = 0x80 + n * 8;
        let points = block((bones + n * 16) / 8);
        for (o, v) in [(0x60, 0.0f32), (0x64, 0.0), (0x68, -0.2), (0x70, 1.0e-6), (0x74, 1.0e-6), (0x78, 3.0e-6)] {
            put(points, o, v);
        }
        put(points, 0x6C, 1u32); // up, side, forward
        for i in 0..n {
            let (up, side, fwd) = (200_000u64 + i as u64, 80_000u64, 30_000u64);
            points[16 + i] = side & 0xFF | up << 8 | (side >> 8) << 32 | fwd << 48;
            for k in 0..2 {
                points[bones / 8 + 2 * i + k] = 0x0000_0123_0000_0045 | if i < loose { MARK & !NUMBERS } else { 0 };
            }
        }
        let declaration = block(0x140 / 8);
        put(declaration, 4 * BONES, bones as u32);
        put(declaration, 0xD0 + BONES, BONES_SIZE);
        put(declaration, 0x138, (n as u32) << 10);
        let buffer = block(16);
        put(buffer, 8, n as u32);
        // The streams of this mesh are 24 bytes a point, the header comes on top of them.
        put(buffer, 8, (points.len() * 8) as u32);
        put(buffer, 0xC, 1u32);
        put(buffer, 0x18, at(points));
        put(buffer, 0x40, at(declaration));
        let geometry = block(16);
        put(geometry, 8, at(buffer));
        let geometries = block(1);
        geometries[0] = at(geometry) as u64;
        let model = block(16);
        put(model, 8, at(geometries));
        put(model, 0x36, 1u16);
        let models = block(1);
        models[0] = at(model) as u64;
        let list = block(2);
        put(list, 0, at(models));
        put(list, 8, 1u16);
        let drawable = block(16);
        put(drawable, LEVELS[0], at(list));
        (at(drawable), at(points) + bones)
    }

    /// A person that wears these drawables; the first `n` of the pieces show. Returns the person and the count's place.
    fn person(worn: &[usize]) -> (usize, usize) {
        let pieces = block(worn.len() * PIECE / 8);
        for (i, w) in worn.iter().enumerate() {
            pieces[i * PIECE / 8] = *w as u64;
        }
        let look = block(16);
        put(look, 0x28, worn.len() as u32);
        put(look, 0x30, at(pieces));
        let handler = block(64);
        put(handler, rva::DRAW_HANDLER_VAR_COMP_OFF, at(look));
        let ped = block(16);
        put(ped, rva::ENT_DRAW_HANDLER_OFF, at(handler));
        (at(ped), at(look) + 0x28)
    }

    static SHOWN: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
    unsafe extern "system" fn filled(_: *const [u64; 3], at: usize, len: usize) {
        SHOWN.lock().unwrap().push((at, len));
    }

    /// The window globals of a made-up game, open.
    fn game() -> usize {
        let g = block((0x09E1_DAD0 + 0x10) / 8);
        g[0x09E1_DAC8 / 8] = 4096;
        at(g)
    }

    fn state() -> State {
        State { renderer: Some(Renderer::Whole(filled)), ..State::default() }
    }

    /// Script ticks of 100 ms from `from` to `to`; waits for the search in between.
    fn run(s: &mut State, base: usize, target: Option<(usize, bool)>, from: u64, to: u64) {
        for now in (from..to).step_by(100) {
            s.step(now, base, target, false);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn marks(bones: usize, n: usize) -> usize {
        read_words(bones, 2 * n).unwrap().chunks_exact(2).filter(|p| marked(p)).count()
    }

    #[test]
    fn only_a_front_on_the_sheet_is_taken_and_given_back() {
        let ((jacket, jb), (top, tb)) = (garment(200, 190), garment(200, 20));
        let (ped, _) = person(&[top, jacket]);
        let own = read_words(jb, 400).unwrap();
        let (base, mut s) = (game(), state());
        run(&mut s, base, Some((ped, false)), 100, 3_000);
        assert_eq!((s.status, marks(jb, 200)), (Status::Idle, 190));
        run(&mut s, base, Some((ped, true)), 3_000, 7_000);
        assert_eq!((s.status, marks(jb, 200), marks(tb, 200)), (Status::Cleared, 0, 20), "the knot of the top stays");
        assert!(read_words(jb, 400).unwrap().iter().zip(&own).all(|(a, b)| *a == b & NUMBERS), "the bones stay");
        let points = jb - 0x80 - 200 * 8;
        assert!(SHOWN.lock().unwrap().contains(&(points, 0x80 + 200 * 24)), "the whole buffer is shown");

        // The game loads its own words again: the marks go out again.
        assert!(write_words(jb, &own));
        run(&mut s, base, Some((ped, true)), 7_000, 9_000);
        assert_eq!((s.status, marks(jb, 200)), (Status::Cleared, 0));

        // The top reads as gone for a moment, then it is.
        run(&mut s, base, Some((ped, false)), 9_000, 10_000);
        assert_eq!(marks(jb, 200), 0);
        run(&mut s, base, Some((ped, false)), 10_000, 14_000);
        assert_eq!((s.status, read_words(jb, 400).unwrap()), (Status::Idle, own));
    }

    #[test]
    fn a_jacket_taken_off_and_put_on_again_still_has_a_way_back() {
        let (jacket, jb) = garment(100, 100);
        let (ped, count) = person(&[garment(100, 0).0, jacket]);
        let own = read_words(jb, 200).unwrap();
        let (base, mut s) = (game(), state());
        run(&mut s, base, Some((ped, true)), 100, 4_000);
        assert_eq!(s.status, Status::Cleared);
        let show = |n: u32| unsafe { (count as *mut u32).write(n) };
        show(1);
        run(&mut s, base, Some((ped, true)), 4_000, 8_000);
        assert_eq!(s.status, Status::NoMarks);
        show(2);
        run(&mut s, base, Some((ped, true)), 8_000, 12_000);
        assert_eq!((s.status, marks(jb, 100)), (Status::Cleared, 0));
        // A change of character: nothing is written for a while, then the same mesh is known again.
        s.step(12_000, base, Some((ped, true)), true);
        assert_eq!(s.status, Status::Waiting);
        run(&mut s, base, Some((ped, true)), 12_100, 24_000);
        assert_eq!(s.status, Status::Cleared);
        run(&mut s, base, Some((ped, false)), 24_000, 29_000);
        assert_eq!(read_words(jb, 200).unwrap(), own);
    }

    #[test]
    fn strange_words_are_never_written_over() {
        let (jacket, jb) = garment(100, 100);
        let (ped, _) = person(&[jacket]);
        let (base, mut s) = (game(), state());
        run(&mut s, base, Some((ped, true)), 100, 4_000);
        let mut strange = read_words(jb, 200).unwrap();
        strange[7] ^= 1;
        assert!(write_words(jb, &strange));
        run(&mut s, base, Some((ped, true)), 4_000, 9_000);
        run(&mut s, base, Some((ped, false)), 9_000, 14_000);
        assert_eq!(read_words(jb, 200).unwrap(), strange);
    }

    #[test]
    fn without_a_window_nothing_is_left_changed() {
        let (jacket, jb) = garment(100, 100);
        let (ped, _) = person(&[jacket]);
        let mut s = state();
        run(&mut s, at(block((0x09E1_DAD0 + 0x10) / 8)), Some((ped, true)), 100, 5_000);
        assert_eq!((s.status, marks(jb, 100)), (Status::Failed, 100));
    }

    /// The game's own files, given as `file,virtual size,drawable;...` in `VI_BODY_WORN`: what is found and changed.
    #[test]
    #[ignore = "needs clothing files from the game"]
    fn real_garments() {
        let mut worn = Vec::new();
        for one in std::env::var("VI_BODY_WORN").unwrap().split(';') {
            let part: Vec<&str> = one.split(',').collect();
            let (file, size, drawable) =
                (std::fs::read(part[0]).unwrap(), part[1].parse::<usize>().unwrap(), part[2].parse::<usize>().unwrap());
            let (v, p) = (block(size / 8 + 1), block((file.len() - size) / 8 + 1));
            unsafe {
                std::ptr::copy_nonoverlapping(file.as_ptr(), v.as_mut_ptr().cast(), size);
                std::ptr::copy_nonoverlapping(file.as_ptr().add(size), p.as_mut_ptr().cast(), file.len() - size);
            }
            let (va, pa, rest) = (at(v), at(p), file.len() - size);
            for w in v.iter_mut() {
                match *w as usize {
                    q @ 0x5000_0000.. if q < 0x5000_0000 + size => *w = (va + q - 0x5000_0000) as u64,
                    q @ 0x6000_0000.. if q < 0x6000_0000 + rest => *w = (pa + q - 0x6000_0000) as u64,
                    _ => {}
                }
            }
            worn.push(va + drawable);
            let found = find(&[va + drawable]);
            let points: usize = found.iter().map(|(_, w)| w.chunks_exact(2).filter(|p| marked(p)).count()).sum();
            println!("{}: {} meshes to change, {points} marked points", part[0], found.len());
        }
        let (ped, _) = person(&worn);
        let before: Vec<_> = find(&worn);
        let (base, mut s) = (game(), state());
        run(&mut s, base, Some((ped, true)), 100, 6_000);
        println!("status {:?}, {} meshes", s.status, s.fronts.len());
        assert!(find(&worn).is_empty());
        let t = std::time::Instant::now();
        (0..100).for_each(|_| assert!(s.as_left(true)));
        println!("one check: {:?}", t.elapsed() / 100);
        run(&mut s, base, Some((ped, false)), 6_000, 11_000);
        assert_eq!(find(&worn), before, "all back");
    }
}
