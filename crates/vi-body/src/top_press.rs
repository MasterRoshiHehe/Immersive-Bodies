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

mod bare;
mod bare_data;
pub(crate) mod data;
pub(crate) mod fit;
mod other;
pub(crate) mod shape;
pub(crate) mod sits;
mod sag;
pub(crate) mod skin;
mod strings;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, mpsc};

use crate::cloth_marks::pointer;
use crate::face_mesh::{plain, read_words};
use crate::rva;
use crate::wardrobe_studio::read_safe;
pub(crate) use shape::Press;
use shape::{Cell, Cells, Cloth, Field, MOST_TIGHT, Mesh, Over, V};
use sits::{Now, Rest, Ways};

const PIECE_WORDS: usize = 10;
const MAX_PIECES: u32 = 64;
const HEADER: usize = 0x80;
/// Words of a piece that lead to its drawables: middle, near, far. They have one shape; the middle one has the fewest
/// points that still follow it well.
const DRAWABLES: [usize; 3] = [3, 6, 0];
/// How often her outfit is looked at.
const LOOK_MS: u64 = 200;
/// While it is being read.
const READING_MS: u64 = 40;
/// The nearest level of detail of a drawable, and where a piece's word can name one.
const LEVEL: usize = 0x50;
const REACH: usize = 0x400;
/// An outfit is read at once, and again later: its meshes may still be loading. A later reading also finds where ogc-cloth has lifted the edges to.
const PLAY_MS: [u64; 6] = [0, 300, 1_000, 2_500, 4_500, 8_000];
const MENU_MS: [u64; 7] = [0, 120, 400, 1_200, 2_200, 4_000, 8_000];
/// For so long an outfit waits for ogc-cloth to show its tops in the size set for them. Read before that, they press nothing,
/// and her breasts would go out and in again at every change.
const SIZES_MS: u64 = 1_200;
/// Edges that moved less than this since the last reading have come to rest. They are only read to a millimetre.
const EDGE_STAYS: f32 = 0.0015;

/// The smallest size of a top.
const SMALLEST: f32 = 0.5;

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

/// `names`: of the bones, for what the points hang on.
fn geometry(at: usize, names: Option<&[u32]>, out: &mut Mesh) -> Option<()> {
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
    // A mesh of which one part cannot be read is taken as made.
    if out.holds.len() == from as usize
        && let Some(holds) = names.and_then(|n| sits::holds(at, n, count))
    {
        out.holds.extend(holds);
    }
    let faces = faces(&bytes(pointer(list + 0x18)?, len)?, count)?;
    // ogc-cloth may have moved them already: where they are now is where the cloth ends.
    let (mut head, mut words) = (bytes(points, HEADER)?, read_words(points + HEADER, count)?);
    let shown = positions(&head, &words)?;
    if let Some(mut made) = other::original(points, count) {
        words = made.split_off(other::BOX);
        head.splice(HEADER - 8 * other::BOX.., made.into_iter().flat_map(u64::to_le_bytes));
    }
    out.points.extend(positions(&head, &words)?);
    out.lifted.extend(shown);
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
        let names = sits::names(model);
        for k in 0..usize::from(n) {
            geometry(pointer(list + 8 * k)?, names.as_deref(), &mut out)?;
        }
    }
    if out.lifted == out.points {
        out.lifted.clear();
    }
    (!out.faces.is_empty()).then_some(out)
}

/// The mesh of a piece, and the drawable it is from.
/// The bath towel by its points and faces, as ogc-cloth knows it (physics.txt): as in the game's files, and as worn.
fn is_towel(points: usize, faces: usize) -> bool {
    matches!((points, faces), (2406, 3283) | (2530, 3435))
}

fn mesh_of(piece: &Piece) -> Option<(Mesh, usize)> {
    let read = |at: usize| Some((drawable(at)?, at));
    DRAWABLES.iter().map(|&w| piece[w] as usize).filter(|&w| plain(w)).find_map(|word| {
        read(word).or_else(|| (0..REACH).step_by(8).filter_map(|o| pointer(word + o)).find_map(read))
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
    own: Vec<skin::OnHer>,
    /// Pieces of skin that lie on them.
    along: Vec<Arc<skin::Along>>,
    /// How many others show the same skin: none should, but her shape does not wait for them.
    others: usize,
    /// Where her bones were for this, and how many of the tops were taken as they sit on her.
    now: Option<Now>,
    sitting: usize,
    /// The drawables of the tops, each with the size it was shown in. `None` where ogc-cloth cannot show another one.
    shown: Vec<(usize, Option<f32>)>,
    /// And what the user had set on how each gets smaller.
    tunes: Vec<fit::Tune>,
    /// How many points and faces each of them has: another top can come to lie at the same address.
    meshes: Vec<(usize, usize)>,
    /// How far each of them was made to lie off her skin below the nipples ([`shape::ease_of`]).
    eases: Vec<Option<f32>>,
    /// Does its band hold her ([`shape::has_band`]), and how heavy is it ([`shape::heavy`])?
    kinds: Vec<(bool, f32, bool)>,
    /// Is it a jacket over another top? Then its size does not shape her.
    outer: Vec<bool>,
    /// Where ogc-cloth has the points of each of them, as they sit on her.
    sat: Vec<Vec<V>>,
    /// One of the tops is two cups on a string, shown smaller ([`fit::Fit::shrink`]).
    /// How far the cups of a string bikini are made smaller, 0 when none is.
    strung: f32,
    /// How often this outfit was read, with breasts of this size.
    times: usize,
    /// Regions of her skin to draw although these clothes leave them out: what they covered as made and do not in the size
    /// they are shown in, and all of her chest under tops that ogc-cloth holds.
    bare: bare::Regions,
    /// How far the edges had moved since the last reading.
    moved: f32,
    took_ms: f32,
}

/// Cloth slides on her while she moves, by millimetres from one reading to the next, and her pressed skin moves it again. So
/// each reading goes half of the way there from the last one. Cloth that is further off than this was laid anew.
const SLIDES: f32 = 0.015;

fn settle(now: &mut [V], old: &[V]) {
    if now.len() != old.len() {
        return;
    }
    for (n, o) in now.iter_mut().zip(old) {
        let off: V = std::array::from_fn(|k| n[k] - o[k]);
        if off.iter().map(|v| v * v).sum::<f32>() < SLIDES * SLIDES {
            *n = std::array::from_fn(|k| o[k] + off[k] * 0.5);
        }
    }
}

/// `body`: her bones now and as made. `before`: what was found the last time. `hers`: she and her stand-in.
fn find(pieces: &[Piece], body: Option<(Now, &Rest)>, before: Option<&Found>, hers: &[usize], people: &[usize]) -> Found {
    find_with(pieces, body, before, (hers, people), (skin::known(), skin::known_along(), skin::way_now()))
}

/// `own`, `along`: the skin of hers that is looked after, and what lies on it. `pressed`: how far it is moved now.
fn find_with(pieces: &[Piece], body: Option<(Now, &Rest)>, before: Option<&Found>, (hers, people): (&[usize], &[usize]), (mut own, along, pressed): (Vec<Arc<skin::Level>>, Vec<Arc<skin::Along>>, Vec<shape::V>)) -> Found {
    let start = std::time::Instant::now();
    let (mut out, mut tops, mut lies) = (Found { times: 1, ..Found::default() }, Vec::new(), Vec::new());
    let mut taut = Vec::new();
    let (mut as_made, mut in_size, mut held) = (Vec::new(), Vec::new(), 0);
    let points: Vec<usize> = own.iter().map(|l| l.points).collect();
    own.extend(skin::levels(pieces, &points));
    let same_size = |b: &Found| match (&b.now, &body) { (Some(a), Some((b, _))) => a.same_size(b), (None, None) => true, _ => false };
    let ways = body.as_ref().map(|(now, rest)| Ways::new(now, rest, &[]));
    let skin = ways.as_ref().and_then(|w| { let middle = own.iter().find(|l| l.middle)?; Some(sits::Skin::new(middle, w)?.pressed(middle, &pressed)) });
    let soft = crate::jiggle::config().soft_tissue > 0.0;
    let mut belly = bare::Regions::default();
    for piece in pieces {
        if is_own_skin(piece) {
            out.skin.extend(DRAWABLES.map(|w| piece[w]).iter().filter(|w| **w != 0));
            continue;
        }
        // Skin that lies on hers goes along with it. Once it has, it no longer lies on it as made, and would be a top.
        if skin::goes_along(piece, &along, soft) {
            out.along.extend(skin::along(piece, &own, &along, false));
            continue;
        }
        // What is stuck on her holds nothing.
        if soft && skin::is_stuck(piece, &own) {
            out.along.extend(skin::along(piece, &own, &along, true));
            continue;
        }
        let Some((made, at)) = mesh_of(piece) else {
            out.unread += 1;
            continue;
        };
        let size = other::size(at);
        let tune = crate::bridge::tune_of_drawable(at);
        let cut = size.map(|size| fit::Cut { size, tune });
        let points = made.points.clone();
        out.strung = out.strung.max(cut.map_or(0.0, |c| fit::Fit::new(&made.points, &made.faces, c).shrink));
        let mut made = cut.map_or_else(|| made.clone(), |c| made.sized(c));
        if cut.is_some_and(|c| fit::Fit::new(&points, &made.faces, c).shrink > 0.0) {
            taut.extend(strings::of(&made.points, &made.faces));
        }
        let lifted = std::mem::take(&mut made.lifted);
        // A bath towel presses her as any tight top does, by the shape it was made in: ogc-cloth's top band goes with her
        // skin. Where its hung cloth has got to says nothing about her breasts.
        let lifted = if is_towel(points.len(), made.faces.len()) { Vec::new() } else { lifted };
        let whole = || Mesh { lifted: lifted.clone(), ..made.clone() };
        let sits = || {
            let (now, rest) = body.as_ref()?;
            sits::sits(&whole(), &Ways::new(now, rest, &sits::brought(at)), skin.as_ref()?)
        };
        let over = shape::look(&made);
        if over.1.is_none() {
            out.along.extend(skin::along(piece, &own, &along, false));
        }
        match over {
            (Over::Skin, _) => out.skin.extend(DRAWABLES.map(|w| piece[w]).iter().filter(|w| **w != 0)),
            (_, None) => {}
            (_, Some(cloth)) => {
                let mut sat = sits();
                if let Some(m) = &mut sat {
                    let i = out.shown.len();
                    let old = before.filter(|b| b.shown.get(i) == Some(&(at, size)) && b.tunes.get(i) == Some(&tune) && same_size(b)).and_then(|b| b.sat.get(i));
                    settle(&mut m.lifted, old.map_or(&[], Vec::as_slice));
                }
                out.sat.push(sat.as_ref().map_or_else(Vec::new, |m| m.lifted.clone()));
                let sits = sat.and_then(|m| shape::look(&m).1);
                out.sitting += usize::from(sits.is_some());
                held += usize::from(!lifted.is_empty());
                out.shown.push((at, size));
            out.tunes.push(tune);
                out.outer.push(crate::bridge::item_of(at).is_some_and(|i| outer().contains(&i)));
                out.meshes.push((made.points.len(), made.faces.len()));
                // It was made once: what was found stays.
                let i = out.eases.len();
                let known = before.and_then(|b| (b.shown.get(i)?.0 == at && b.meshes.get(i) == out.meshes.last()).then(|| (b.eases[i], b.kinds[i])));
                let whole_made = || Mesh { points: points.clone(), faces: made.faces.clone(), ..Mesh::default() };
                out.kinds.push(known.map_or_else(|| (shape::has_band(&whole_made()), shape::heavy(&points, &made.faces), shape::is_open(&points, &made.faces)), |k| k.1));
                out.eases.push(known.map(|k| k.0).unwrap_or_else(|| {
                    let ease = shape::ease_of(&whole_made());
                    tell_ease(piece, ease);
                    ease
                }));
                // Only cloth that ogc-cloth moves gives way to her skin.
                let holds = if lifted.is_empty() { -1.0 } else { shape::holds(out.eases[i], out.kinds[i].0, size.unwrap_or(1.0), out.kinds[i].1, out.kinds[i].2) };
                if let Some(hem) = fit::lid(&points, &made.faces) {
                    let (front, back) = (bare::belly(hem), bare::back(hem));
                    belly = std::array::from_fn(|i| belly[i] | front[i] | back[i]);
                }
                as_made.push((points, made.faces.clone()));
                in_size.push((made.points.clone(), made.faces.clone()));
                lies.extend(body.as_ref().and_then(|(now, rest)| Some((sits::posed(&made, &Ways::new(now, rest, &sits::brought(at)))?, made.faces.clone()))));
                tops.push(sits.or_else(|| if lifted.is_empty() { None } else { shape::look(&whole()).1 }).unwrap_or(cloth));
                if let Some(top) = tops.last_mut() { top.holds = holds }
            }
        }
    }
    if soft {
        skin::press_under(&mut out.along, &own);
    }
    if out.shown.iter().any(|(_, size)| size.is_some_and(|s| s < 1.0)) {
        out.bare = bare::bare(&as_made, &in_size);
    }
    // All that could show through a gap, unless one of the tops is left as the game has it: skin would come through that.
    if out.unread == 0 && !tops.is_empty() && held == tops.len() {
        let chest = bare::chest();
        out.bare = std::array::from_fn(|i| out.bare[i] | chest[i] | belly[i]);
    }
    out.tops = tops.len();
    strings::set(taut);
    // A jacket alone is what shapes her.
    if !out.outer.contains(&false) {
        out.outer.fill(false);
    }
    let (over, tops): (Vec<_>, Vec<_>) = tops.into_iter().zip(&out.outer).partition(|t| *t.1);
    let [over, tops] = [over, tops].map(|t| t.into_iter().map(|t| t.0).collect::<Vec<Cloth>>());
    out.cells = shape::together(&tops.iter().map(|c| c.cells).collect::<Vec<_>>());
    out.cloth = Arc::new(tops);
    let mut stays: Option<Vec<skin::OnHer>> = None;
    if let Some(b) = before.filter(|b| b.tops == out.tops && b.unread == 0 && b.shown == out.shown && b.tunes == out.tunes && b.outer == out.outer && b.meshes == out.meshes) {
        // The same outfit again: what was found stays, also in another pose. Else her skin would be made anew, and
        // ogc-cloth would start over, for every way she stands. Only at first can it be wrong, while the meshes load. But
        // her pressed skin moves the cloth again, and her skin follows its edges until they stay. That ends after so many
        // readings: cloth that swings never stays, and she would be shaped anew each time it is read.
        if b.cells.is_some() && out.cells.is_some() && same_size(b) {
            out.times = b.times + 1;
            let lifted = shape::is_lifted(&b.cloth);
            let moved = if lifted && shape::is_lifted(&out.cloth) { shape::edges_moved(&b.cloth, &out.cloth) } else { 0.0 };
            out.moved = moved;
            if b.times >= PLAY_MS.len() || moved < EDGE_STAYS && (b.is_sure() || (shape::alike(&b.cloth, &out.cloth) && (lifted || !shape::is_lifted(&out.cloth)))) {
                (out.cells, out.cloth) = (b.cells, b.cloth.clone());
                stays = own.iter().map(|l| b.own.iter().find(|o| o.0.points == l.points).cloned()).collect();
            }
        }
    }
    out.patch = Arc::new(shape::cells_at(&out.cloth, shape::patch()));
    out.now = body.map(|b| b.0);
    out.own = stays.unwrap_or_else(|| own.into_iter().map(|l| skin::over_it(skin::on_her(l, &out.cloth, &lies, ways.as_ref()), &over)).collect());
    out.others = others_with(&out.skin, hers, people);
    out.took_ms = start.elapsed().as_secs_f32() * 1e3;
    out
}

impl Found {
    /// Read often enough that only another outfit, or breasts of another size, can change it.
    fn is_sure(&self) -> bool {
        self.cells.is_some() && self.times >= if shape::is_lifted(&self.cloth) { 2 } else { PLAY_MS.len() }
    }

    /// Does this have to be read again for a body like that? Once it is sure, only for breasts of another size: when she
    /// walks or lifts an arm they are elsewhere all the time.
    fn is_of_another(&self, look: &Now) -> bool {
        self.now.as_ref().is_some_and(|now| if self.is_sure() { !now.same_size(look) } else { !now.same_body(look) })
    }

    /// How tight the tops are in the size they are shown in: nothing as made, [`MOST_TIGHT`] in the smallest. `None` where
    /// they can only be shown as made.
    fn tight(&self) -> Option<f32> {
        let least = self.shown.iter().zip(&self.outer).filter(|s| !s.1).filter_map(|s| s.0.1).reduce(f32::min)?;
        Some(((1.0 - least) / (1.0 - SMALLEST)).clamp(0.0, 1.0) * MOST_TIGHT)
    }
}

/// The jackets that are worn over another top now.
static OUTER: Mutex<Vec<u32>> = Mutex::new(Vec::new());

fn outer() -> std::sync::MutexGuard<'static, Vec<u32>> {
    OUTER.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn wears_over(items: Vec<u32>) {
    *outer() = items;
}

/// How many of these people show the same skin mesh as she does.
fn others_with(skin: &[u64], hers: &[usize], people: &[usize]) -> usize {
    people.iter().filter(|p| !hers.contains(p) && pieces(**p).iter().flatten().any(|w| *w != 0 && skin.contains(w))).count()
}

#[derive(Default)]
struct Watch {
    ped: usize,
    worn: Vec<Piece>,
    since: u64,
    /// Was her soft tissue on? What is stuck on her is a top without it.
    soft: bool,
    /// How often this outfit was read.
    reads: usize,
    job: Option<mpsc::Receiver<Found>>,
    found: Option<Found>,
    /// For what the way was worked out last.
    of: Option<(Option<u32>, u32, bool)>,
    press: Press,
    /// As in [`Found`], for what she wears now.
    bare: bare::Regions,
    field: Option<Field>,
    looked: u64,
    seen: u64,
    /// Her skeleton, its bones as made and their numbers, and where they were in the last looks at her.
    skel: usize,
    rest: Arc<Rest>,
    bones: Vec<(u32, i32)>,
    looks: Vec<Now>,
    /// Looks in a row at which her breasts were of another size than in what was found.
    other: usize,
}

/// So many looks at her bones are taken together.
const LOOKS: usize = 8;

/// An outfit is being read: a menu asks again in the next frame.
pub(crate) fn is_reading() -> bool {
    WATCH.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|w| w.job.is_some())
}

/// Her and her stand-in in the wardrobe.
static WATCH: Mutex<Vec<Watch>> = Mutex::new(Vec::new());
const WATCHES: usize = 3;
/// A person not asked for in this time is gone.
const GONE_MS: u64 = 5_000;

/// On the script thread, every scan: what her top does to the breast bones now. `tight` as in [`Field::solve`], for clothes
/// that can only be shown as made: 0 for a kind that holds no breasts. `strength`: 0 switches it off. `size` of the breasts
/// with her sliders, `people` everyone around for the log. She and her stand-in in the wardrobe share one
/// skin: it follows the one who is `seen`.
/// The items of the tops that were found on her, for the small-top tool.
pub(crate) fn worn_items(ped: usize) -> Vec<u32> {
    let all = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    let found = all.iter().find(|w| w.ped == ped).and_then(|w| w.found.as_ref());
    found.map_or_else(Vec::new, |f| f.shown.iter().filter_map(|(at, _)| crate::bridge::item_of(*at)).collect())
}

pub(crate) fn tick(ped: usize, now: u64, tight: f32, strength: f32, size: f32, people: &[usize], seen: bool) -> Press {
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
    if now.saturating_sub(w.looked) >= if w.job.is_some() { READING_MS } else { LOOK_MS } || crate::jiggle::at_once() {
        w.looked = now;
        let worn = pieces(ped);
        w.look(now, crate::rva::entity_skeleton(ped), &worn);
        w.look_at_sizes(now);
        read = w.step(now, worn, &hers, people);
    }
    // Her stand-in came or left: the skin follows the other one's outfit now.
    read |= seen && w.found.is_some() && skin::whose().is_some_and(|p| p != ped);
    let of = w.of;
    let shown = w.found.as_ref().and_then(Found::tight).unwrap_or(tight);
    if let Some(n) = bare::show(ped, &w.bare) {
        tracing::info!("vi_body [top press]: {n} regions of her skin are shown that her clothes leave out as made");
    }
    let press = w.press((tight > 0.0 && strength > 0.0).then_some(shown * strength), size);
    if let Some(f) = w.found.as_ref().filter(|_| seen && (read || of != w.of)) {
        let field = w.field.as_ref();
        if read {
            skin::wear(ped, &w.worn, f.own.clone(), &f.along, field);
        } else {
            skin::aim(ped, field);
        }
    }
    if seen && w.found.is_some() {
        // Clothes do not follow this shape, so her skin takes it only with nothing over her breasts.
        let bare = w.found.as_ref().is_some_and(|f| f.tops == 0 && f.unread == 0);
        skin::sag(ped, if bare { sag::amount(crate::sag_shape::hang(ped)) } else { 0.0 });
    }
    press
}

impl Watch {
    /// Script thread: where her bones are now. With breasts of another size her clothes sit elsewhere, and are read again.
    fn look(&mut self, now: u64, skel: Option<usize>, worn: &[Piece]) {
        let Some(skel) = skel else { return };
        if skel != self.skel || self.rest.0.is_empty() {
            (self.skel, self.rest) = (skel, Arc::new(Rest::read(skel).unwrap_or_default()));
            (self.bones, self.looks) = (Vec::new(), Vec::new());
        }
        // Clothes bring bones along.
        if self.bones.is_empty() || (!worn.is_empty() && worn != self.worn) {
            (self.bones, self.looks) = (crate::pose_dump::bones(skel), Vec::new());
        }
        let Some(look) = Now::read(skel, self.bones.iter().copied()) else { return };
        if self.looks.last().is_some_and(|l| !l.same_body(&look)) {
            self.looks.clear();
        }
        if self.found.as_ref().is_some_and(|f| f.is_of_another(&look)) {
            self.other += 1;
        } else {
            self.other = 0;
        }
        self.looks.push(look);
        if self.looks.len() > LOOKS {
            self.looks.remove(0);
        }
        if self.other >= 2 && self.job.is_none() && self.reads > 0 {
            tracing::info!("vi_body [top press]: read anew: her breasts are elsewhere or of another size");
            (self.since, self.reads, self.other) = (now, 0, 0);
        }
    }

    /// Clothes that are shown in another size than they were read in are read again.
    fn look_at_sizes(&mut self, now: u64) {
        let changed = self.found.as_ref().is_some_and(|f| f.shown.iter().zip(&f.tunes).any(|((at, size), tune)| other::size(*at) != *size || crate::bridge::tune_of_drawable(*at) != *tune));
        if changed && self.job.is_none() && self.reads > 0 {
            tracing::info!("vi_body [top press]: read anew: a top is shown in another size");
            (self.since, self.reads) = (now.saturating_sub(PLAY_MS[0]), 0);
        }
    }

    /// Whether her tops are about to be shown in another size: ogc-cloth has not come to them yet.
    fn waits_for_sizes(&self, now: u64) -> bool {
        self.reads == 0
            && now.saturating_sub(self.since) < SIZES_MS
            && other::is_there()
            && self.worn.iter().filter_map(|p| DRAWABLES.iter().map(|&w| p[w] as usize).find(|&w| plain(w))).any(|at| match crate::bridge::item_of(at) {
                Some(item) => other::size(at).is_some_and(|is| (is - crate::breast_support::size_of(item).clamp(0.5, 1.3)).abs() > 0.02),
                // The list of what is what is as old as the outfit before this.
                None => crate::bridge::knows() && now.saturating_sub(self.since) < 300,
            })
    }

    /// `true` when an outfit was read.
    fn step(&mut self, now: u64, worn: Vec<Piece>, hers: &[usize], people: &[usize]) -> bool {
        // What she wears can read as nothing for a moment while it changes.
        if worn.is_empty() {
            return false;
        }
        let mut read = false;
        if worn != self.worn {
            tracing::info!("vi_body [top press]: read anew: what she wears changed, {} pieces to {}", self.worn.len(), worn.len());
            (self.worn, self.since, self.reads, self.job) = (worn, now, 0, None);
            self.bare = bare::Regions::default();
        }
        let soft = crate::jiggle::config().soft_tissue > 0.0;
        if soft != std::mem::replace(&mut self.soft, soft) {
            (self.since, self.reads, self.job) = (now, 0, None);
        }
        if let Some(rx) = &self.job {
            match rx.try_recv() {
                Ok(found) => {
                    let same = self.found.as_ref().is_some_and(|f| f.cells == found.cells && f.skin == found.skin && f.own.len() == found.own.len());
                    if !same || self.reads == 1 {
                        tracing::info!(
                            "vi_body [top press]: {} of {} pieces lie over the breasts ({} unread, {} taken as they sit on her), {} of 130 points covered, its edges moved {:.1} mm since the last look, read in {:.0} ms; \
                             {} meshes of her own body, her skin mesh is worn by {} of {} others around, reading {} of this outfit",
                            found.tops,
                            self.worn.len(),
                            found.unread,
                            found.sitting,
                            found.cells.map_or(0, |c| c.iter().flatten().filter(|c| c.height.is_some()).count()),
                            found.moved * 1e3,
                            found.took_ms,
                            found.own.len(),
                            found.others,
                            people.len(),
                            found.times,
                        );
                    }
                    let same = self.found.as_ref().is_some_and(|f| f.cells == found.cells);
                    if !same {
                        self.of = None;
                    }
                    self.bare = found.bare;
                    (self.found, self.job) = (Some(found), None);
                    read = true;
                }
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => self.job = None,
            }
        }
        let due: &[u64] = if crate::jiggle::at_once() { &MENU_MS } else { &PLAY_MS };
        let Some(&due) = due.get(self.reads) else { return read };
        if now.saturating_sub(self.since) >= due && !self.waits_for_sizes(now) {
            self.reads += 1;
            let (tx, rx) = mpsc::channel();
            let (worn, before, hers, people) = (self.worn.clone(), self.found.clone(), hers.to_vec(), people.to_vec());
            let (body, rest) = (Now::middle(&self.looks), self.rest.clone());
            let job = move || tx.send(find(&worn, body.map(|b| (b, &*rest)), before.as_ref(), &hers, &people));
            let started = std::thread::Builder::new().name("vi_body top press".into()).spawn(job);
            self.job = started.is_ok().then_some(rx);
        }
        read
    }

    /// `tight`: `None` leaves her as she is. At 0 her skin still comes up to the edges.
    fn press(&mut self, tight: Option<f32>, size: f32) -> Press {
        let step = |v: f32| if v.is_finite() { (v.max(0.0) * 40.0).round() as u32 } else { 0 };
        // ogc-cloth lifts the cloth onto her skin. Where it is not installed her skin keeps under the cloth.
        let of = (tight.map(step), step(size), !other::is_there());
        if self.of != Some(of) {
            self.of = Some(of);
            let cells = self.found.as_ref().and_then(|f| f.cells).zip(of.0);
            self.field = None;
            self.press = cells.map_or(Press::default(), |(c, tight)| {
                let (tight, size) = (tight as f32 / 40.0, of.1 as f32 / 40.0);
                // The closest of them carries her. Where nothing lifts the cloth onto her she stays as she is.
                let ease = self.found.as_ref().filter(|_| !of.2).and_then(|f| f.eases.iter().zip(&f.shown).zip(&f.outer).filter(|e| !e.1).filter_map(|((e, s), _)| Some(shape::ease_in((*e)?, s.1.unwrap_or(1.0)))).reduce(f32::min));
                // The innermost top that has its own, as it is the one on her skin.
                let bulge = self.found.as_ref().and_then(|f| f.tunes.iter().map(|t| t.bulge).find(|b| *b != 1.0)).unwrap_or(1.0);
                let mut field = Field::solve_for(&c, tight, size, ease).alone(of.2).bulging(bulge);
                if let Some(shrink) = self.found.as_ref().map(|f| f.strung).filter(|s| *s > 0.0) { field.strung(shrink) }
                if let Some(found) = &self.found {
                    match found.own.iter().find(|o| o.0.middle && o.0.places.len() == o.1.len()) {
                        Some((level, cells, bends)) => field.swell(level.spots_of(cells, bends)),
                        None => field.swell(shape::patch_spots(&found.patch)),
                    }
                }
                self.field = Some(field);
                let press = field.press(size);
                let (deep, out) = field.way.iter().flatten().fold((0.0f32, 0.0f32), |a, d| (a.0.max(-d), a.1.max(*d)));
                let way = press.way.map(|w| w.map(|v| (v * 1e4).round() / 10.0));
                tracing::info!(
                    "vi_body [top press]: tightness {tight:.2}, breasts {size:.2}x{}: skin goes {:.1} mm in and {:.1} mm out, bones go {way:?} mm",
                    if of.2 { ", kept under the cloth, for there is no ogc-cloth to lift it" } else { "" },
                    deep * size * 1e3,
                    out * size * 1e3,
                );
                press
            });
        }
        self.press
    }
}

/// How far the tops that are worn were made to lie off her skin, by every drawable of their pieces.
static EASES: Mutex<BTreeMap<usize, Option<f32>>> = Mutex::new(BTreeMap::new());

const MOST_EASES: usize = 512;

fn tell_ease(piece: &Piece, ease: Option<f32>) {
    let of = |word: usize| std::iter::once(word).chain((0..REACH).step_by(8).filter_map(move |o| pointer(word + o))).find(|&at| drawable(at).is_some());
    let mut eases = EASES.lock().unwrap_or_else(|e| e.into_inner());
    if eases.len() > MOST_EASES {
        eases.clear();
    }
    eases.extend(DRAWABLES.iter().map(|&w| piece[w] as usize).filter(|&w| plain(w)).filter_map(of).map(|at| (at, ease)));
}

/// For ogc-cloth, from any thread: how far the garment with this drawable was made to lie off her skin below the nipples,
/// in millimetres and in no size but the one it was made in. Up to 12 it is tight and carries the breasts, from 15.5 on it
/// hangs loose from them. -1: not known, or it leaves some of them bare there.
#[unsafe(no_mangle)]
pub extern "C" fn vi_body_top_ease(drawable: u64) -> f32 {
    let eases = EASES.lock().unwrap_or_else(|e| e.into_inner());
    eases.get(&(drawable as usize)).copied().flatten().map_or(-1.0, |e| e * 1e3)
}

/// For ogc-cloth: how far each point of her body mesh was moved. Null until her own mesh was found.
#[unsafe(no_mangle)]
pub extern "C" fn vi_body_top_press() -> *const skin::TopPress {
    skin::block()
}

/// For ogc-cloth: 1 when the mesh whose points are there lies on her skin and is moved with it from here. It has to leave
/// that one alone.
#[unsafe(no_mangle)]
pub extern "C" fn vi_body_moves(points: u64) -> u32 {
    skin::moves(points as usize).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use data::{SKIN, SKIN_FACES};

    /// Blocks of memory that stay where they are, as the game's.
    #[derive(Default)]
    struct Memory(Vec<Box<[u64]>>);

    /// What was said of these addresses goes with them: another test gets them next.
    impl Drop for Memory {
        fn drop(&mut self) {
            let ours = |at: usize| self.0.iter().any(|b| b.as_ptr_range().contains(&(at as *const u64)));
            if let Ok(mut shown) = other::tests::SHOWN.lock() {
                shown.retain(|&at, _| !ours(at));
            }
            if let Ok(mut made) = other::tests::MADE.lock() {
                made.retain(|&at, _| !ours(at as usize));
            }
        }
    }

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
        Mesh { faces: SKIN_FACES.iter().filter(low).map(|f| f.map(u32::from)).collect(), points, ..Mesh::default() }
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
        assert_eq!(mesh_of(&piece).map(|m| m.0.faces.len()), Some(made.faces.len()));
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
    fn a_small_top_does_not_press_them_together_from_the_sides() {
        let mut all = shell(0.003, f32::MAX);
        all.faces.retain(|f| f.iter().all(|&i| SKIN[i as usize].0[2] > 0.232 && (0.04..0.09).contains(&SKIN[i as usize].0[0].abs())));
        let cloth = shape::look(&all).1.expect("cloth");
        // How far each goes out to its side, along the chest.
        let out = |tight: f32| {
            let way = Field::solve(&cloth.cells, tight, 1.8).press(1.8).way;
            [(0, &data::TO_PARENT_L, &data::LEFT), (1, &data::TO_PARENT_R, &data::RIGHT)].map(|(s, t, p)| (0..3).map(|r| way[s][r] * t[r][0]).sum::<f32>() * p[0].0[0].signum())
        };
        let (made, small) = (out(0.0), out(2.5));
        assert!((0..2).all(|s| made[s].abs() < 1e-6 && small[s] > -0.0005), "{made:?} {small:?}");
    }

    /// A top that ends on the breasts and leaves them bare below holds them higher and further out; one that covers them, one
    /// that leaves the front bare, and a hanging one do not.
    #[test]
    fn a_top_open_below_holds_them_up_and_to_the_side() {
        let above = |off: f32, from: f32| {
            let all = shell(off, f32::MAX);
            Mesh { faces: all.faces.iter().filter(|f| f.iter().all(|&i| SKIN[i as usize].0[2] > from)).copied().collect(), ..all }
        };
        let goes = |mesh: &Mesh| {
            let cloth = shape::look(mesh).1.expect("cloth");
            let press = Field::solve(&cloth.cells, 0.0, 1.8).press(1.8);
            [(&press.way[0], &data::TO_PARENT_L), (&press.way[1], &data::TO_PARENT_R)].map(|(w, t)| std::array::from_fn::<f32, 3, _>(|k| (0..3).map(|r| w[r] * t[r][k]).sum()))
        };
        let [left, right] = goes(&above(0.003, 0.232));
        assert!((0.008..0.015).contains(&left[2]) && (0.005..0.011).contains(&(left[0] * data::LEFT[0].0[0].signum())), "{left:?}");
        assert!((left[2] - right[2]).abs() < 1e-3 && (left[0] + right[0]).abs() < 1e-3, "both alike: {left:?} {right:?}");
        for other in [shell(0.003, f32::MAX), above(0.003, 0.270), above(0.030, 0.232), shell(0.003, middle())] {
            assert_eq!(goes(&other), [[0.0; 3]; 2]);
        }
    }

    /// Where the breasts go under this top: how much goes in, and how much comes out above, at the sides, below.
    fn moves(mesh: &Mesh, tight: f32) -> (f32, [f32; 3], f32) {
        let cloth = shape::look(mesh).1.expect("cloth");
        let mut field = Field::solve(&cloth.cells, tight, 2.0);
        let cells = shape::cells_at(&[cloth], shape::patch());
        field.swell(shape::patch_spots(&cells));
        let (mut gone, mut out, mut aside) = (0.0, [0.0f32; 3], 0.0f32);
        for s in shape::patch_spots(&cells) {
            let way = field.at((s.at, s.out), s.held, s.cell) * s.area;
            let (more, _) = field.spread((s.at, s.faces), s.held, s.cell);
            aside = aside.max(more);
            let to = if s.at[2] > 0.27 { 0 } else if s.at[2] > 0.23 { 1 } else { 2 };
            if s.cell.height.is_some() { gone -= way } else { out[to] += way }
        }
        (gone, out, aside)
    }

    #[test]
    fn what_a_top_presses_away_comes_out_where_it_leaves_room() {
        let part = |low: f32, high: f32| {
            let mut m = shell(0.0005, high);
            m.faces.retain(|f| f.iter().all(|i| SKIN[*i as usize].0[2] > low));
            m
        };
        // The lower half, the upper half, a band in the middle.
        let (gone, [up, _, down], _) = moves(&part(0.0, 0.26), 2.5);
        assert!(gone > 0.0 && up > down * 5.0, "up over a low top: {gone} {up} {down}");
        let (_, [up, _, down], _) = moves(&part(0.24, 1.0), 2.5);
        assert!(down > up * 2.0, "down under a high one: {up} {down}");
        let (_, [up, beside, down], _) = moves(&part(0.255, 0.285), 2.5);
        let down = beside + down;
        assert!(up > 0.0 && down > 0.0 && up < down * 4.0 && down < up * 4.0, "both ways: {up} {down}");
        // Down to the fold there is only the round underside left, which stays as it is.
        let (_, [up, _, down], _) = moves(&part(0.225, 0.275), 2.5);
        assert!(up > 0.0 && down.abs() < up * 0.2, "round below: {up} {down}");
        // The less room, the higher; and the more is pressed away.
        let sum = |m: &Mesh, tight: f32| { let (_, out, _) = moves(m, tight); out.iter().sum::<f32>() };
        assert!(sum(&part(0.0, 0.26), 2.5) > sum(&part(0.0, 0.26), 1.0));
        assert!(sum(&part(0.0, 0.26), 0.0).abs() < 1e-6);
        // Nothing is bare: it goes to the sides under the cloth.
        let (_, out, aside) = moves(&part(0.0, 1.0), 2.5);
        assert!(aside > 0.001 && out.iter().sum::<f32>().abs() < 1e-5, "{aside} {out:?}");
    }

    #[test]
    fn the_roll_goes_on_past_a_strap_and_a_turned_in_rim_is_no_cloth() {
        let (low, tight, size) = (shell(0.003, middle()), 2.0, 2.0);
        let over = |z: f32| SKIN.iter().filter(|p| p.0[0] > 0.0).min_by(|a, b| {
            let far = |p: &(V, V)| (p.0[0] - 0.09).abs() + (p.0[2] - z).abs();
            far(a).total_cmp(&far(b))
        }).unwrap();
        // How far the skin comes out 2 cm over the edge.
        let at = over(middle() + 0.02);
        let way = |mesh: &Mesh| {
            let cloth = shape::look(mesh).1.expect("cloth");
            let mut field = Field::solve(&cloth.cells, tight, size);
            let cloth = [cloth];
            field.swell(shape::patch_spots(&shape::cells_at(&cloth, shape::patch())));
            let cell = shape::cells_at(&cloth, &[*at])[0];
            (field.at(*at, shape::held(at.0).expect("her breast"), cell), cell.line)
        };
        let (plain, none) = way(&low);
        assert!(plain > 0.003 && none == 0.0, "{plain} {none}");

        // A strap of 8 mm straight up over that place.
        let mut strap = low.clone();
        let first = strap.points.len() as u32;
        for i in 0..20 {
            let up = i as f32 * 0.004 - 0.02;
            // Along the skin there, 3 mm over it.
            let n = at.1;
            let along = [0.0, -n[2], n[1]];
            let side = [1.0, 0.0, -n[0] / n[2].abs().max(0.2) * n[2].signum()];
            for s in [-0.004f32, 0.004] {
                strap.points.push(std::array::from_fn(|k| at.0[k] + n[k] * 0.003 + along[k] * up * n[1].signum() + side[k] * s * f32::from(k == 0)));
            }
            if i > 0 {
                let b = first + 2 * i;
                strap.faces.extend([[b - 2, b - 1, b], [b - 1, b + 1, b]]);
            }
        }
        let (under, line) = way(&strap);
        assert!(line > 0.5, "the strap lies there: {line}");
        assert!(under > plain * 0.5, "{under} under the strap, {plain} without it");

        // The rim of a cup turns in towards her, 3 cm deep.
        let mut rim = low.clone();
        let mut ends = std::collections::HashMap::new();
        for f in &low.faces {
            for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                *ends.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        for (&(a, b), _) in ends.iter().filter(|(_, n)| **n == 1) {
            let first = rim.points.len() as u32;
            for i in [a, b] {
                let (p, n) = SKIN[i as usize];
                rim.points.push(std::array::from_fn(|k| p[k] - n[k] * 0.03));
            }
            rim.faces.extend([[a, b, first], [b, first + 1, first]]);
        }
        let (with, _) = way(&rim);
        assert!((with - plain).abs() < 0.002, "{with} {plain}");
    }

    #[test]
    fn what_she_changes_into_is_found_by_itself() {
        let _one = crate::bridge::tests::only_one();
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
        w.step(1_000, pieces(her), &[her], &people);
        assert!(w.job.is_some(), "at once");
        while w.job.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            w.step(1_050, pieces(her), &[her], &people);
        }
        assert!(w.found.is_some());
        run(&mut w, 1_150, 1_650);
        let found = w.found.clone().expect("read");
        assert_eq!((found.tops, found.unread, found.others), (1, 0, 1));
        assert_ne!(w.press(Some(1.0), 1.8), Press::default());
        assert_eq!(w.press(None, 1.8), Press::default(), "switched off");
        run(&mut w, 2_800, 12_000);
        assert_eq!(w.reads, PLAY_MS.len(), "then it rests");
        m.wear(her, &[skin]);
        run(&mut w, 20_000, 1_500);
        assert_eq!((w.press(Some(1.0), 1.8), w.found.as_ref().unwrap().tops), (Press::default(), 0), "taken off");
    }

    #[test]
    fn skin_that_went_along_with_hers_is_no_top() {
        let mut m = Memory::default();
        // As it is in memory once it was pressed: off the skin it lay on.
        let (skin, piece) = (m.drawable(&shell(0.0, f32::MAX)), m.drawable(&shell(0.003, middle())));
        let her = m.person();
        m.wear(her, &[skin, piece]);
        let worn = pieces(her);
        let tops = |along| find_with(&worn, None, None, (&[her], &[her]), (Vec::new(), along, Vec::new())).tops;
        assert_eq!(tops(Vec::new()), 1, "what is not known reads as cloth");
        assert_eq!(tops(vec![skin::along_test(&worn[1])]), 0);
    }

    #[test]
    fn a_top_shown_smaller_is_read_again_and_presses_more() {
        let _one = crate::bridge::tests::only_one();
        let mut m = Memory::default();
        let (skin, top) = (m.drawable(&shell(0.0, f32::MAX)), m.drawable(&shell(0.003, 0.30)));
        let her = m.person();
        m.wear(her, &[skin, top]);
        let mut w = Watch { ped: her, since: 1_000, ..Watch::default() };
        let run = |w: &mut Watch, from: u64| {
            for now in (from..from + 1_500).step_by(50) {
                w.look_at_sizes(now);
                w.step(now, pieces(her), &[her], &[her]);
                // The reading is on its own thread: wait for it, also on a busy machine.
                while w.job.is_some() {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    w.step(now, pieces(her), &[her], &[her]);
                }
            }
            let f = w.found.as_ref().expect("read");
            (f.tight(), f.cells.unwrap().iter().flatten().filter(|c| c.height.is_some()).count())
        };
        let (none, all) = run(&mut w, 1_000);
        assert_eq!(none, None, "without ogc-cloth it can only be shown as made");
        let show = |size: f32| other::tests::SHOWN.lock().unwrap().insert(top, size);
        show(1.0);
        assert_eq!(run(&mut w, 20_000), (Some(0.0), all));
        w.press(Some(0.0), 1.8);
        assert!(w.field.is_some(), "the skin still comes up to the edges");
        show(0.5);
        let (tight, small) = run(&mut w, 40_000);
        assert_eq!(tight, Some(MOST_TIGHT));
        assert!(small * 10 < all * 9, "{small} of {all}");

        // ogc-cloth moved the points: they are taken as the game made them.
        let list = pointer(top + LEVEL).unwrap();
        let geometry = pointer(pointer(pointer(pointer(list).unwrap()).unwrap() + 8).unwrap()).unwrap();
        let points = pointer(pointer(geometry + 8).unwrap() + 0x18).unwrap();
        let made = drawable(top).unwrap();
        let was = read_words(points + 0x60, 4 + made.points.len()).unwrap();
        other::tests::MADE.lock().unwrap().insert(points as u64, was);
        m.put(points + HEADER, 0u64);
        m.put(points + 0x60, [5.0f32; 3]);
        let moved = drawable(top).unwrap();
        assert!(moved.points == made.points && moved.lifted.len() == made.points.len() && moved.lifted != made.points);
    }

    #[test]
    fn an_outfit_is_read_once_its_tops_have_their_size() {
        let _one = crate::bridge::tests::only_one();
        let mut m = Memory::default();
        let (skin, top) = (m.drawable(&shell(0.0, f32::MAX)), m.drawable(&shell(0.003, 0.30)));
        let her = m.person();
        m.wear(her, &[skin, top]);
        let piece = crate::wardrobe_naked::WornPiece { item: 0xF0A1, variant: 0, slot: 0xB717_4333 };
        crate::breast_support::set_top_size(&piece, Some(0.5));
        crate::bridge::tests::say(&[(top, 0xF0A1), (skin, 0xF0A2)]);
        let show = |size: f32| other::tests::SHOWN.lock().unwrap().insert(top, size);
        show(1.0);
        let begins = |w: &mut Watch, now| {
            w.step(now, pieces(her), &[her], &[her]);
            w.job.is_some()
        };
        let mut w = Watch { ped: her, ..Watch::default() };
        assert!(!begins(&mut w, 1_000) && !begins(&mut w, 1_400), "still as made");
        show(0.5);
        assert!(begins(&mut w, 1_440), "now it is right");
        show(1.0);
        let mut w = Watch { ped: her, ..Watch::default() };
        assert!(!begins(&mut w, 1_000) && begins(&mut w, 1_000 + SIZES_MS), "not for ever");
        crate::breast_support::clear(0xF0A1);
        crate::breast_support::set_top_size(&piece, None);
        crate::bridge::tests::say(&[]);
    }

    #[test]
    fn once_ogc_cloth_has_lifted_a_top_her_skin_rises_at_its_new_edge() {
        let mut m = Memory::default();
        let (skin, top) = (m.drawable(&shell(0.0, f32::MAX)), m.drawable(&shell(0.003, middle())));
        let her = m.person();
        m.wear(her, &[skin, top]);
        let read = |before: Option<&Found>| find(&pieces(her), None, before, &[her], &[her]);
        // The way to the edge from a place on the skin over it.
        let at = SKIN.iter().filter(|p| p.0[0] > 0.0).min_by(|a, b| {
            let far = |p: &(V, V)| (p.0[0] - 0.09).abs() + (p.0[2] - middle() - 0.03).abs();
            far(a).total_cmp(&far(b))
        }).unwrap();
        let edge = |f: &Found| shape::cells_at(&f.cloth, &[*at])[0];
        let made = read(None);

        let geometry = pointer(pointer(pointer(pointer(pointer(top + LEVEL).unwrap()).unwrap()).unwrap() + 8).unwrap()).unwrap();
        let points = pointer(pointer(geometry + 8).unwrap() + 0x18).unwrap();
        let was = read_words(points + 0x60, 4 + drawable(top).unwrap().points.len()).unwrap();
        other::tests::MADE.lock().unwrap().insert(points as u64, was);
        // It lifts all of it by so much. The box begins with the way up.
        let base = read_safe::<f32>(points + 0x60).unwrap();
        let mut lift = |by: f32| m.put(points + 0x60, base + by);
        lift(0.012);
        let lifted = read(Some(&made));
        assert!(edge(&lifted).height.is_none() && edge(&lifted).edge < edge(&made).edge - 0.003, "{:?} {:?}", edge(&made), edge(&lifted));
        assert!((edge(&lifted).rim - edge(&made).rim).abs() < 0.002, "the skin goes no higher for it");
        // A little more or less is how she breathes.
        lift(0.0123);
        let same = read(Some(&lifted));
        assert!(Arc::ptr_eq(&same.cloth, &lifted.cloth), "{}", same.moved);
        // Her pressed skin moves the cloth again: her skin follows it to where it comes to rest.
        lift(0.020);
        let rests = read(Some(&lifted));
        assert!(edge(&rests).edge < edge(&lifted).edge - 0.003 && rests.moved > 0.004, "{:?} {:?} {}", edge(&lifted), edge(&rests), rests.moved);
        assert!(Arc::ptr_eq(&read(Some(&rests)).cloth, &rests.cloth));
        // Read so many times, she is not shaped anew however the top swings.
        let mut settled = lifted.clone();
        settled.times = PLAY_MS.len();
        assert!(Arc::ptr_eq(&read(Some(&settled)).cloth, &lifted.cloth));
    }

    #[test]
    fn once_it_is_sure_only_breasts_of_another_size_are_read_again() {
        let mut m = Memory::default();
        let (skin, top) = (m.drawable(&shell(0.0, f32::MAX)), m.drawable(&shell(0.003, middle())));
        let her = m.person();
        m.wear(her, &[skin, top]);
        let mut found: Option<Found> = None;
        for _ in 0..PLAY_MS.len() {
            assert!(!found.as_ref().is_some_and(Found::is_sure));
            found = Some(find(&pieces(her), None, found.as_ref(), &[her], &[her]));
        }
        let mut found = found.unwrap();
        assert!(found.is_sure());
        for size in [1.0, 2.3] {
            found.now = Some(Now::like(size, 0.0));
            // An arm up, a step, and the 2 % the game itself changes them by.
            assert!(!found.is_of_another(&Now::like(size, 0.03)) && !found.is_of_another(&Now::like(size * 1.02, -0.03)));
            assert!(found.is_of_another(&Now::like(size * 1.08, 0.0)), "{size}");
        }
        found.times = 1;
        assert!(found.is_of_another(&Now::like(2.3, 0.03)), "not sure yet");
        // Another top at the same address is no longer the same outfit.
        (found.now, found.times) = (None, 9);
        found.meshes[0].0 += 1;
        assert_eq!(find(&pieces(her), None, Some(&found), &[her], &[her]).times, 1);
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
                tick(her, now, 1.0, 1.0, 1.8, &[her], true);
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
