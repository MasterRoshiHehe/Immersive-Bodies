//! Tops shape the breasts: pressed in under the cloth, lifted and pushed together, out over its edges.
//!
//! Works with any garment, also one a mod adds. When her outfit changes, the meshes she wears are read from the game's
//! memory and compared with her skin as made ([`shape`]), on a thread of its own. Garments and body are made in one
//! space and at one size, so no pose is needed and nothing of this runs in every frame: `jiggle` only adds the finished
//! way to the breast bones.
//!
//! The skin itself is reshaped once for each change of clothes ([`skin`]), in a copy of the body mesh that only she has.
//! ogc-cloth asks for the skin's way with [`vi_body_top_press`].
//!
//! How the game lays out a mesh is from vicerpf's docs/FORMAT.md (MIT), JUNKYARD's part.py and ogc-cloth (GPL-3).

mod data;
pub(crate) mod shape;
pub(crate) mod skin;

use std::sync::{Arc, Mutex, mpsc};

use crate::cloth_marks::pointer;
use crate::face_mesh::{plain, read_words};
use crate::rva;
use crate::wardrobe_studio::read_safe;
pub(crate) use shape::Press;
use shape::{Cell, Cells, Cloth, Field, Mesh, Over, V};

const PIECE_WORDS: usize = 10;
const MAX_PIECES: u32 = 64;
const HEADER: usize = 0x80;
/// Words of a piece that lead to its drawables: middle, near, far. They have one shape; the middle one has the fewest
/// points that still follow it well.
const DRAWABLES: [usize; 3] = [3, 6, 0];
/// How often her outfit is looked at.
const LOOK_MS: u64 = 200;
/// The nearest level of detail of a drawable, and where a piece's word can name one.
const LEVEL: usize = 0x50;
const REACH: usize = 0x400;
/// An outfit is read once it has been the same for this long, and again later: its meshes may still be loading.
const STEADY_MS: u64 = 400;
const AGAIN_MS: [u64; 2] = [2_500, 8_000];

type Piece = [u64; PIECE_WORDS];

fn pieces(ped: usize) -> Vec<Piece> {
    let list = || {
        let look = pointer(pointer(ped + rva::ENT_DRAW_HANDLER_OFF)? + rva::DRAW_HANDLER_VAR_COMP_OFF)?;
        let count = read_safe::<u32>(look + 0x28).filter(|&n| n > 0 && n <= MAX_PIECES)?;
        read_words(pointer(look + 0x30)?, count as usize * PIECE_WORDS)
    };
    list().unwrap_or_default().chunks_exact(PIECE_WORDS).filter_map(|p| p.try_into().ok()).collect()
}

fn bytes(at: usize, len: usize) -> Option<Vec<u8>> {
    let mut b: Vec<u8> = read_words(at, len.div_ceil(8))?.into_iter().flat_map(u64::to_le_bytes).collect();
    b.truncate(len);
    Some(b)
}

/// Positions of a vertex buffer: 24, 24 and 16 bits in a box that its header gives.
fn positions(head: &[u8], words: &[u64]) -> Option<Vec<V>> {
    let word = |o: usize| head.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let three = |o: usize| Some([word(o)?, word(o + 4)?, word(o + 8)?].map(f32::from_bits));
    let (base, step) = (three(0x60)?, three(0x70)?);
    let axes = [[2, 1, 0], [2, 0, 1], [0, 1, 2]].get(word(0x6C)? as usize).copied()?;
    if !base.iter().chain(&step).all(|v| v.is_finite() && v.abs() < 100.0) {
        return None;
    }
    Some(words.iter().map(|q| {
        let f = [q >> 8 & 0xFF_FFFF, (q >> 32 & 0xFFFF) << 8 | q & 0xFF, q >> 48];
        let mut p = [0.0; 3];
        (0..3).for_each(|k| p[axes[k]] = f[k] as f32 * step[k] + base[k]);
        p
    }).collect())
}

/// Faces of a list of meshlets: groups of at most 128 points, a list of faces with 7-bit numbers into the group, and
/// the points of all groups.
fn faces(b: &[u8], points: usize) -> Option<Vec<[u32; 3]>> {
    let half = |o: usize| b.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let word = |o: usize| b.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let (groups, tris, refs) = (half(0)? as usize, word(4)? as usize, word(8)? as usize);
    let list = 12 + 16 * groups;
    let names = list.checked_add(tris.checked_mul(4)?)?;
    let end = |size: usize| refs.checked_mul(size).and_then(|n| names.checked_add(n)).is_some_and(|n| n <= b.len());
    if !end(2) {
        return None;
    }
    let wide = end(4) && (0..refs).all(|i| word(names + 4 * i).is_some_and(|v| (v as usize) < points));
    let point = |i: usize| {
        let v = if wide { word(names + 4 * i)? } else { u32::from(half(names + 2 * i)?) };
        (i < refs && (v as usize) < points).then_some(v)
    };
    // First point and first face of every group are 16-bit and run over.
    let (mut first, mut at) = (Vec::with_capacity(groups), (0usize, 0usize));
    for g in 0..groups {
        let next = |last: usize, low: u16| last + (low as usize).wrapping_sub(last) % 0x1_0000;
        at = (next(at.0, half(12 + 16 * g + 4)?), next(at.1, half(12 + 16 * g + 6)?));
        first.push(at);
    }
    let (mut out, mut g) = (Vec::with_capacity(tris), 0);
    for t in 0..tris {
        while g + 1 < groups && first[g + 1].1 <= t {
            g += 1;
        }
        let (v, f) = (word(list + 4 * t)? as usize, first.get(g)?.0);
        out.push([point(f + (v & 127))?, point(f + (v >> 7 & 127))?, point(f + (v >> 14 & 127))?]);
    }
    Some(out)
}

fn geometry(at: usize, out: &mut Mesh) -> Option<()> {
    let buffer = pointer(at + 8)?;
    let points = pointer(buffer + 0x18)?;
    let declaration = pointer(buffer + 0x40)?;
    let count = (read_safe::<u32>(declaration + 0x138)? >> 10) as usize;
    let first = read_safe::<u32>(declaration)? as usize == HEADER && read_safe::<u8>(declaration + 0xD0)? == 8;
    let list = pointer(pointer(at + 0x40)?)?;
    let len = read_safe::<u32>(list + 8)? as usize * (read_safe::<u16>(list + 0xC)? & 0xFFF) as usize;
    if !first || !(1..=0x1_0000).contains(&count) || !(12..=16 << 20).contains(&len) {
        return None;
    }
    let from = out.points.len() as u32;
    let faces = faces(&bytes(pointer(list + 0x18)?, len)?, count)?;
    out.points.extend(positions(&bytes(points, HEADER)?, &read_words(points + HEADER, count)?)?);
    out.faces.extend(faces.into_iter().map(|f| f.map(|i| i + from)));
    Some(())
}

/// The nearest level of the drawable at `at`, all its meshes together.
fn drawable(at: usize) -> Option<Mesh> {
    let list = pointer(at + LEVEL)?;
    let models = read_safe::<u16>(list + 8).filter(|&n| n > 0 && n <= 64)?;
    let first = pointer(list)?;
    let mut out = Mesh::default();
    for i in 0..usize::from(models) {
        let model = pointer(first + 8 * i)?;
        let (list, n) = (pointer(model + 8)?, read_safe::<u16>(model + 0x36).filter(|&n| n > 0 && n <= 256)?);
        for k in 0..usize::from(n) {
            geometry(pointer(list + 8 * k)?, &mut out)?;
        }
    }
    (!out.faces.is_empty()).then_some(out)
}

fn mesh_of(piece: &Piece) -> Option<Mesh> {
    DRAWABLES.iter().map(|&w| piece[w] as usize).filter(|&w| plain(w)).find_map(|word| {
        drawable(word).or_else(|| (0..REACH).step_by(8).filter_map(|o| pointer(word + o)).find_map(drawable))
    })
}

/// Does this piece show the body mesh that is hers alone? It may hold our shape, so it is not measured again.
fn is_own_skin(piece: &Piece) -> bool {
    !skin::levels(std::slice::from_ref(piece), &[]).is_empty()
}

/// What was found over her breasts.
#[derive(Clone, Default)]
struct Found {
    cells: Option<Cells>,
    /// How many of the pieces are cloth over the breasts, and how many could not be read.
    tops: usize,
    unread: usize,
    cloth: Arc<Vec<Cloth>>,
    /// What lies over [`shape::patch`].
    patch: Arc<Vec<Cell>>,
    /// Words of the pieces that are her skin.
    skin: Vec<u64>,
    /// The meshes of hers alone, with what lies over each of their places.
    own: Vec<(Arc<skin::Level>, Vec<Cell>)>,
    /// Others who show the same skin.
    others: Vec<usize>,
    took_ms: f32,
}

/// `before`: what was found the last time. `hers`: she and her stand-in.
fn find(pieces: &[Piece], before: Option<&Found>, hers: &[usize], people: &[usize]) -> Found {
    let start = std::time::Instant::now();
    let (mut out, mut tops) = (Found::default(), Vec::new());
    for piece in pieces {
        if is_own_skin(piece) {
            out.skin.extend(DRAWABLES.map(|w| piece[w]).iter().filter(|w| **w != 0));
            continue;
        }
        match mesh_of(piece).as_ref().map(shape::look) {
            None => out.unread += 1,
            Some((Over::Skin, _)) => out.skin.extend(DRAWABLES.map(|w| piece[w]).iter().filter(|w| **w != 0)),
            Some((_, cloth)) => tops.extend(cloth),
        }
    }
    out.tops = tops.len();
    out.cells = shape::together(&tops.iter().map(|c| c.cells).collect::<Vec<_>>());
    out.cloth = Arc::new(tops);
    if let Some(b) = before.filter(|b| b.tops == out.tops && b.unread == 0) {
        // The same outfit again: the first reading stays.
        if let (Some(old), Some(new)) = (&b.cells, &out.cells)
            && shape::alike(old, new)
        {
            (out.cells, out.cloth) = (b.cells, b.cloth.clone());
        }
    }
    out.patch = Arc::new(shape::cells_at(&out.cloth, shape::patch()));
    let mut own = skin::known();
    let points: Vec<usize> = own.iter().map(|l| l.points).collect();
    own.extend(skin::levels(pieces, &points));
    out.own = own.into_iter().map(|l| (l.clone(), shape::cells_at(&out.cloth, &l.places))).collect();
    out.others = others_with(&out.skin, hers, people);
    out.took_ms = start.elapsed().as_secs_f32() * 1e3;
    out
}

/// Which of these people show the same skin mesh as she does.
fn others_with(skin: &[u64], hers: &[usize], people: &[usize]) -> Vec<usize> {
    people.iter().copied().filter(|p| !hers.contains(p) && pieces(*p).iter().flatten().any(|w| *w != 0 && skin.contains(w))).collect()
}

#[derive(Default)]
struct Watch {
    ped: usize,
    worn: Vec<Piece>,
    since: u64,
    /// How often this outfit was read.
    reads: usize,
    job: Option<mpsc::Receiver<Found>>,
    found: Option<Found>,
    /// For what the way was worked out last.
    of: Option<(u32, u32)>,
    press: Press,
    field: Option<Field>,
    looked: u64,
    seen: u64,
}

/// Her and her stand-in in the wardrobe.
static WATCH: Mutex<Vec<Watch>> = Mutex::new(Vec::new());
const WATCHES: usize = 3;
/// A person not asked for in this time is gone.
const GONE_MS: u64 = 5_000;

/// On the script thread, every scan: what her top does to the breast bones now. `tight` as in [`Field::solve`], `size`
/// of the breasts with her sliders, `people` everyone around for the log.
pub(crate) fn tick(ped: usize, now: u64, tight: f32, size: f32, people: &[usize]) -> Press {
    let mut all = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|w| w.ped == ped || now.saturating_sub(w.seen) < GONE_MS);
    if !all.iter().any(|w| w.ped == ped) {
        if all.len() >= WATCHES {
            return Press::default();
        }
        all.push(Watch { ped, since: now, ..Watch::default() });
    }
    let hers: Vec<usize> = all.iter().map(|w| w.ped).collect();
    let Some(w) = all.iter_mut().find(|w| w.ped == ped) else { return Press::default() };
    w.seen = now;
    let mut read = false;
    if now.saturating_sub(w.looked) >= LOOK_MS {
        w.looked = now;
        read = w.step(now, pieces(ped), &hers, people);
        // Her stand-in left: the skin follows her own outfit again.
        read |= w.found.is_some() && skin::whose().is_some_and(|p| !hers.contains(&p));
    }
    let of = w.of;
    let press = w.press(tight, size);
    if let Some(f) = w.found.as_ref().filter(|_| read || of != w.of) {
        let field = w.field.as_ref().filter(|_| f.others.is_empty());
        if read {
            skin::wear(ped, &w.worn, f.own.clone(), field, now);
        } else {
            skin::aim(ped, field, now);
        }
    }
    press
}

impl Watch {
    /// `true` when an outfit was read.
    fn step(&mut self, now: u64, worn: Vec<Piece>, hers: &[usize], people: &[usize]) -> bool {
        // What she wears can read as nothing for a moment while it changes.
        if worn.is_empty() {
            return false;
        }
        let mut read = false;
        if worn != self.worn {
            (self.worn, self.since, self.reads, self.job) = (worn, now, 0, None);
        }
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(found) => {
                    let same = self.found.as_ref().is_some_and(|f| f.cells == found.cells && f.skin == found.skin && f.own.len() == found.own.len());
                    if !same || self.reads == 1 {
                        tracing::info!(
                            "vi_body [top press]: {} of {} pieces lie over the breasts ({} unread), {} of 130 points covered, read in {:.0} ms; \
                             {} meshes of her own body, her skin mesh is worn by {} of {} others around",
                            found.tops,
                            self.worn.len(),
                            found.unread,
                            found.cells.map_or(0, |c| c.iter().flatten().filter(|c| c.height.is_some()).count()),
                            found.took_ms,
                            found.own.len(),
                            found.others.len(),
                            people.len(),
                        );
                        if let Some(&other) = found.others.first() {
                            let worn = crate::wardrobe_naked::worn_pieces(other);
                            let trunks: Vec<_> = worn.iter().filter(|p| rva::LUCIA_BODYUPPERS.contains(&p.item)).map(|p| format!("{:08x}", p.item)).collect();
                            tracing::warn!("vi_body [top press]: her skin stays as it is, someone else shows it too: body {trunks:?}, {} things worn", worn.len());
                        }
                    }
                    let same = self.found.as_ref().is_some_and(|f| f.cells == found.cells);
                    if !same {
                        self.of = None;
                    }
                    (self.found, self.job) = (Some(found), None);
                    read = true;
                }
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => self.job = None,
            }
        }
        let due = match self.reads {
            0 => STEADY_MS,
            n if n <= AGAIN_MS.len() => AGAIN_MS[n - 1],
            _ => return read,
        };
        if now.saturating_sub(self.since) >= due {
            self.reads += 1;
            let (tx, rx) = mpsc::channel();
            let (worn, before, hers, people) = (self.worn.clone(), self.found.clone(), hers.to_vec(), people.to_vec());
            let job = move || tx.send(find(&worn, before.as_ref(), &hers, &people));
            let started = std::thread::Builder::new().name("vi_body top press".into()).spawn(job);
            self.job = started.is_ok().then_some(rx);
        }
        read
    }

    fn press(&mut self, tight: f32, size: f32) -> Press {
        let step = |v: f32| if v.is_finite() { (v.max(0.0) * 40.0).round() as u32 } else { 0 };
        let of = (step(tight), step(size));
        if self.of != Some(of) {
            self.of = Some(of);
            let cells = self.found.as_ref().and_then(|f| f.cells).filter(|_| of.0 > 0);
            self.field = None;
            self.press = cells.map_or(Press::default(), |c| {
                let (tight, size) = (of.0 as f32 / 40.0, of.1 as f32 / 40.0);
                let mut field = Field::solve(&c, tight, size);
                field.swell(self.found.as_ref().map_or(&[], |f| &f.patch));
                self.field = Some(field);
                let press = field.press(size);
                let (deep, out) = field.way.iter().flatten().fold((0.0f32, 0.0f32), |a, d| (a.0.max(-d), a.1.max(*d)));
                let way = press.way.map(|w| w.map(|v| (v * 1e4).round() / 10.0));
                tracing::info!(
                    "vi_body [top press]: tightness {tight:.2}, breasts {size:.2}x: skin goes {:.1} mm in and {:.1} mm out, bones go {way:?} mm",
                    deep * size * 1e3,
                    out * size * 1e3,
                );
                press
            });
        }
        self.press
    }
}

/// For ogc-cloth: how far each point of her body mesh was moved. Null until her own mesh was found.
#[unsafe(no_mangle)]
pub extern "C" fn vi_body_top_press() -> *const skin::TopPress {
    skin::block()
}

#[cfg(test)]
mod tests {
    use super::*;
    use data::{SKIN, SKIN_FACES};

    /// Blocks of memory that stay where they are, as the game's.
    #[derive(Default)]
    struct Memory(Vec<Box<[u64]>>);

    impl Memory {
        fn block(&mut self, len: usize) -> usize {
            self.0.push(vec![0u64; len.div_ceil(8) + 2].into());
            self.0.last().unwrap().as_ptr() as usize
        }

        fn put<T>(&mut self, at: usize, v: T) {
            assert!(self.0.iter().any(|b| (b.as_ptr() as usize..b.as_ptr() as usize + b.len() * 8).contains(&at)));
            unsafe { (at as *mut T).write_unaligned(v) }
        }

        /// The mesh as the game keeps it: one geometry, groups of 40 faces, every face with points of its own.
        fn drawable(&mut self, mesh: &Mesh) -> usize {
            let [at, list, model, geoms, geom, buffer, decl, l1, l2] = [0x100, 0x20, 0x80, 0x10, 0x80, 0x80, 0x140, 0x10, 0x40].map(|n| self.block(n));
            let models = self.block(8);
            self.put(at + LEVEL, list);
            self.put(list, models);
            self.put(list + 8, 1u16);
            self.put(models, model);
            self.put(model + 8, geoms);
            self.put(model + 0x36, 1u16);
            self.put(geoms, geom);
            self.put(geom + 8, buffer);
            self.put(geom + 0x40, l1);
            self.put(l1, l2);
            self.put(buffer + 0x40, decl);
            self.put(decl, HEADER as u32);
            self.put(decl + 0xD0, 8u8);
            self.put(decl + 0x138, (mesh.points.len() as u32) << 10);
            let points = self.block(HEADER + 8 * mesh.points.len());
            self.put(buffer + 0x18, points);
            // Axes in the file: z, y, x.
            let (base, step) = ([-1.0f32; 3], 2.0f32 / 65535.0);
            self.put(points + 0x60, base);
            self.put(points + 0x6C, 0u32);
            for (i, p) in mesh.points.iter().enumerate() {
                let fine = |k: usize| (((p[k] - base[k]) / step * 256.0).round() as u64).min(0xFF_FFFF);
                let (a, b, c) = (fine(2), fine(1), ((p[0] - base[0]) / step).round() as u64);
                self.put(points + HEADER + 8 * i, b >> 8 << 32 | b & 0xFF | a << 8 | c << 48);
            }
            self.put(points + 0x70, [step / 256.0, step / 256.0, step]);
            let groups = mesh.faces.chunks(40);
            let mut b = Vec::new();
            b.extend((groups.len() as u16).to_le_bytes());
            b.extend(0u16.to_le_bytes());
            b.extend((mesh.faces.len() as u32).to_le_bytes());
            b.extend((mesh.faces.len() as u32 * 3).to_le_bytes());
            for g in 0..groups.len() {
                b.extend([0u8; 4]);
                b.extend(((g * 120) as u16).to_le_bytes());
                b.extend(((g * 40) as u16).to_le_bytes());
                b.extend([0u8; 8]);
            }
            for g in mesh.faces.chunks(40) {
                b.extend((0..g.len() as u32).flat_map(|i| (3 * i | (3 * i + 1) << 7 | (3 * i + 2) << 14).to_le_bytes()));
            }
            b.extend(mesh.faces.iter().flatten().flat_map(|&i| (i as u16).to_le_bytes()));
            let bytes = self.block(b.len());
            for (i, v) in b.iter().enumerate() {
                self.put(bytes + i, *v);
            }
            self.put(l2 + 8, b.len() as u32);
            self.put(l2 + 0xC, 1u16);
            self.put(l2 + 0x18, bytes);
            at
        }

        fn person(&mut self) -> usize {
            let (ped, draw, look) = (self.block(rva::ENT_DRAW_HANDLER_OFF + 8), self.block(rva::DRAW_HANDLER_VAR_COMP_OFF + 8), self.block(0x40));
            self.put(ped + rva::ENT_DRAW_HANDLER_OFF, draw);
            self.put(draw + rva::DRAW_HANDLER_VAR_COMP_OFF, look);
            ped
        }

        fn wear(&mut self, ped: usize, drawables: &[usize]) {
            let look = pointer(pointer(ped + rva::ENT_DRAW_HANDLER_OFF).unwrap() + rva::DRAW_HANDLER_VAR_COMP_OFF).unwrap();
            let list = self.block(drawables.len() * PIECE_WORDS * 8);
            for (i, d) in drawables.iter().enumerate() {
                self.put(list + i * PIECE_WORDS * 8 + 0x18, *d);
            }
            self.put(look + 0x30, list);
            self.put(look + 0x28, drawables.len() as u32);
        }
    }

    /// Her skin around the breasts, `off` metres above it, below the height `top`.
    fn shell(off: f32, top: f32) -> Mesh {
        let points = SKIN.iter().map(|(p, n)| [0, 1, 2].map(|k| p[k] + n[k] * off)).collect::<Vec<V>>();
        let low = |f: &&[u16; 3]| f.iter().all(|&i| SKIN[i as usize].0[2] < top);
        Mesh { faces: SKIN_FACES.iter().filter(low).map(|f| f.map(u32::from)).collect(), points }
    }

    fn middle() -> f32 {
        data::LEFT.iter().map(|p| p.0[2]).sum::<f32>() / data::LEFT.len() as f32
    }

    #[test]
    fn a_mesh_is_read_from_memory_as_it_was_made() {
        let mut m = Memory::default();
        let made = shell(0.004, f32::MAX);
        let at = m.drawable(&made);
        let read = drawable(at).expect("reads");
        assert_eq!(read.faces, made.faces);
        let off = read.points.iter().zip(&made.points).flat_map(|(a, b)| (0..3).map(move |k| (a[k] - b[k]).abs())).fold(0.0, f32::max);
        assert!(off < 5e-5, "{off}");
        // Also through a record that names the drawable, and not at all where there is none.
        let record = m.block(REACH);
        m.put(record + 0x88, at);
        let mut piece = [0u64; PIECE_WORDS];
        piece[0] = record as u64;
        assert_eq!(mesh_of(&piece).map(|m| m.faces.len()), Some(made.faces.len()));
        piece[0] = m.block(REACH) as u64;
        assert!(mesh_of(&piece).is_none() && mesh_of(&[0; PIECE_WORDS]).is_none() && mesh_of(&[7; PIECE_WORDS]).is_none());
    }

    #[test]
    fn broken_lists_of_faces_are_refused() {
        for b in [vec![], vec![0; 12], vec![0xFF; 64], vec![1, 0, 0, 0, 9, 0, 0, 0, 9, 0, 0, 0]] {
            assert!(faces(&b, 10).is_none_or(|f| f.is_empty()), "{b:?}");
        }
    }

    #[test]
    fn a_low_top_presses_in_under_its_cloth_and_out_over_its_edge() {
        let Over::Cloth(c) = shape::cells(&shell(0.003, middle())) else { panic!("cloth") };
        let field = Field::solve(&c, 1.0, 1.8);
        for (cells, way) in c.iter().zip(&field.way) {
            for (c, d) in cells.iter().zip(way) {
                assert!((-0.025..=0.014).contains(&(d * 1.8)) && (c.height.is_none() || *d < 0.004), "{c:?} {d}");
            }
        }
        assert!(field.way.iter().flatten().any(|d| *d < -0.003) && field.way.iter().flatten().any(|d| *d > 0.001));
        assert_eq!(shape::cells(&shell(0.0, f32::MAX)), Over::Skin);
        let mut skirt = shell(0.003, f32::MAX);
        skirt.points.iter_mut().for_each(|p| p[2] -= 0.4);
        assert_eq!(shape::cells(&skirt), Over::Nothing);
        assert_eq!(Field::solve(&c, 0.0, 1.8).press(1.8), Press::default());
    }

    #[test]
    fn what_she_changes_into_is_found_by_itself() {
        let mut m = Memory::default();
        let (skin, top) = (m.drawable(&shell(0.0, f32::MAX)), m.drawable(&shell(0.003, middle())));
        let (her, other) = (m.person(), m.person());
        m.wear(her, &[skin, top]);
        m.wear(other, &[skin]);
        let people = [her, other];
        let mut w = Watch { ped: her, since: 1_000, ..Watch::default() };
        let run = |w: &mut Watch, from: u64, ms: u64| {
            for now in (from..from + ms).step_by(50) {
                w.step(now, pieces(her), &[her], &people);
                // The reading is on its own thread: give it time on a busy machine too.
                std::thread::sleep(std::time::Duration::from_millis(if w.job.is_some() { 20 } else { 1 }));
            }
        };
        run(&mut w, 1_000, 300);
        assert!(w.job.is_none() && w.found.is_none(), "not while she changes");
        run(&mut w, 1_300, 1_500);
        let found = w.found.clone().expect("read");
        assert_eq!((found.tops, found.unread, found.others), (1, 0, vec![other]));
        assert_ne!(w.press(1.0, 1.8), Press::default());
        assert_eq!(w.press(0.0, 1.8), Press::default(), "switched off");
        run(&mut w, 2_800, 12_000);
        assert_eq!(w.reads, 1 + AGAIN_MS.len(), "then it rests");
        m.wear(her, &[skin]);
        run(&mut w, 20_000, 1_500);
        assert_eq!((w.press(1.0, 1.8), w.found.as_ref().unwrap().tops), (Press::default(), 0), "taken off");
    }

    /// Run with `--ignored --nocapture`: what a frame, a scan and a change of clothes cost.
    #[test]
    #[ignore]
    fn timing() {
        let mut m = Memory::default();
        let (skin, top) = (m.drawable(&shell(0.0, f32::MAX)), m.drawable(&shell(0.003, middle())));
        let her = m.person();
        m.wear(her, &[skin; 12].iter().chain(&[top]).copied().collect::<Vec<_>>());
        let mut now = 0;
        let mut scans = |n: u64| {
            let t = std::time::Instant::now();
            for _ in 0..n {
                now += 10;
                tick(her, now, 1.0, 1.8, &[her]);
            }
            t.elapsed().as_secs_f64() * 1e6 / n as f64
        };
        scans(100);
        std::thread::sleep(std::time::Duration::from_millis(300));
        scans(2_000);
        std::thread::sleep(std::time::Duration::from_millis(300));
        println!("TIMING scan with nothing new: {:.2} us", scans(20_000));
    }
}
