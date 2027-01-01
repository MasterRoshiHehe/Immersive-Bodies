//! Her own body mesh, reshaped when she changes tops.
//!
//! Many people share the mesh of her trunk, and only she may change. So `body_details` gives her pieces the name of
//! another mesh ([`own_model`]), whose files in `mods\stream\top_press` are copies of the same body. The copies carry a
//! mark in their points ([`MARK`]), and only a mesh with that mark is ever written to.
//!
//! The rules of `face_mesh` for writing are kept: nothing while the played character changes or the game loads, nor for
//! 8 s after it, and right before a write the mesh must still be there and hold what was left in it.
//!
//! The script thread only copies finished shapes into the mesh. What they look like is worked out by [`work_out`] on a
//! thread of its own: that takes some milliseconds for each.

mod along;
mod aside;
mod fat;
mod stuck;
pub(crate) mod soft;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering, fence};
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use super::shape::{self, Cell, Field, Held, V, ease};
use super::{DRAWABLES, HEADER, Piece, REACH};
use crate::cloth_marks::pointer;
use crate::face_mesh::{self, QUIET_MS, Renderer, plain, read_words, switch_busy, write_words};
use crate::rva;
use crate::wardrobe_studio::read_safe;
pub use along::{Along, find as along, goes_along};
pub use stuck::{is_stuck, press_under};
#[cfg(test)]
pub use along::tests::looked_after as along_test;

/// `hand_fr1_000_nude_cull`, the trunk, arms and hands of most women, and `hand_fr1_000_full`, a mesh of the game that
/// no clothes entry names.
const SHARED: u64 = 0x7818_9D04_8620_5147;
const OWN: u64 = 0x75B9_3D9E_79C5_132C;
const FILES: [&str; 3] = ["hand_fr1_000_full.zdd", "hand_fr1_000_full+hi.zdd", "hand_fr1_000_full+lo.zdd"];
/// The lowest bytes of the first points of our copies: less than 0.02 mm.
const MARK: [u8; 8] = *b"TopPress";
/// The word of a piece that leads to the middle drawable, and its nearest level.
const MIDDLE: (usize, usize) = (DRAWABLES[0], 0);
/// Levels of detail of a drawable.
const LEVELS: [usize; 4] = [0x50, 0x58, 0x60, 0x68];

/// A change of shape takes this long, in steps of this much.
const EASE_MS: f32 = 350.0;
const WRITE_MS: u64 = 30;
/// It eases in over so many shapes, worked out on a thread of their own. No more than a few wait there to be written.
const STEPS: u32 = 11;
const AHEAD: usize = 3;
const CHECK_MS: u64 = 1_000;
const RETRY_MS: u64 = 2_000;
/// The renderer draws from its own copy, which for a mesh that was just loaded can be made after ours was shown.
const AGAIN_MS: [u64; 3] = [1_000, 3_000, 8_000];
/// The roll beside the cloth leans over it by this share of its height, within this way of the edge.
const LEAN: f32 = 0.10;
const LEANS: f32 = 0.040;
/// Over this way from the edge the skin takes on its own way out.
const FLOWS: f32 = 0.020;
/// Skin that can come out beside a cup can be pressed in there too, by this share.
const SOFT_BESIDE: f32 = 0.6;
/// How far the bulge is evened out.
const EVEN: f32 = 0.020;
/// A small top presses her in by centimetres: under it her skin is evened out so many times as long, or she would be hollow
/// where she is pressed the most.
const SMOOTH: usize = 8;
/// And bare skin so many times.
const BARE_SMOOTH: usize = 4;
/// Points of one breast area in one mesh.
const MOST: usize = 8_192;

/// A mesh of hers, what lies over each of its places, and how that mesh goes with her bones.
pub type OnHer = (Arc<Level>, Vec<Cell>, Arc<Bends>);

/// [`super::sits::bends`] of a mesh, and the way in it that takes each place out by one as she stands now. Both can be empty.
#[derive(Default)]
pub struct Bends {
    of: Vec<[V; 3]>,
    outs: Vec<V>,
    /// The way in the mesh that takes each place to where the breasts meet, and where it is from there.
    meets: Vec<V>,
    asides: Vec<super::sits::Aside>,
    /// The way each place faces as she stands. Empty as the others.
    faces: Vec<V>,
    /// What a jacket over her top lies over. Its size does not shape her: the top below it does.
    over: Vec<Cell>,
}

/// What lies over each place with the jacket over her top.
fn with_over(cells: &[Cell], bends: &Bends) -> Arc<Vec<Cell>> {
    Arc::new(if bends.over.len() == cells.len() { cells.iter().zip(&bends.over).map(|(c, o)| shape::under_both(*c, *o)).collect() } else { cells.to_vec() })
}

/// Pressed together the breasts meet in the middle and stand against each other like a wall, from the chest to where they
/// turn to the front. No place goes further for it than this, as shown, and under cloth no further than the cloth has room
/// and this.
const MEETS_MOST: f32 = 0.065;
const MEETS_UNDER: f32 = 0.045;
/// Skin that turned down from the middle by this many degrees still goes there all the way, and ever less over the next ones.
/// Only on the inner side of a breast: up to this far from the middle (as made), and ever less over the next.
const CORNER: f32 = 60.0;
const CORNER_OVER: f32 = 30.0;
const CORNER_ASIDE: f32 = 0.070;
const CORNER_OVER_ASIDE: f32 = 0.030;
/// Bare skin goes the whole way from this far from the edge.
const MEETS_FROM: f32 = 0.030;
/// As far as this around the middle skin belongs to both breasts.
const BETWEEN: f32 = 0.060;
/// How steep her skin gets next to skin that stays, and how far a place right beside it may go.
const STEEP: f32 = 0.4;
const STEP: f32 = 0.003;
const STRETCHES: f32 = 2.0;
/// They touch: neither goes further over the middle than this. Skin that comes closer than this turns into the wall in a
/// round way.
const TOUCH: f32 = 0.0005;
const TOUCH_ROUND: f32 = 0.010;

/// Where skin goes that would stand this far on its own side of the middle, or on the other side: no further than the middle.
fn touches(at: f32) -> f32 {
    if at >= TOUCH_ROUND { at } else { (at + TOUCH_ROUND).max(0.0).powi(2) / (4.0 * TOUCH_ROUND) }
}

/// See [`Bends::faces`].
fn faces_of(level: &Level, asides: &[super::sits::Aside]) -> Vec<V> {
    let mut out = vec![[0.0f32; 3]; asides.len()];
    for f in level.faces.iter().filter(|f| f.iter().all(|&i| (i as usize) < asides.len().min(level.core))) {
        let n = face_normal(f.map(|i| asides[i as usize].at));
        f.iter().for_each(|&i| out[i as usize] = std::array::from_fn(|k| out[i as usize][k] + n[k]));
    }
    // The faces of her mesh turn one way or the other, all of them alike.
    let alike: f32 = out.iter().zip(&level.places).map(|(n, p)| dot(unit(*n), p.1)).sum();
    let mut one: [Vec<f32>; 3] = std::array::from_fn(|k| out.iter().map(|n| unit(*n)[k] * alike.signum()).collect());
    one.iter_mut().for_each(|v| level.even(v, level.rounds, |_, v| v));
    (0..out.len()).map(|i| unit([one[0][i], one[1][i], one[2][i]])).collect()
}

/// How much of the way to the middle skin goes that faces it, 0..1: all that does, and at the bottom also what faces down
/// and to the middle, or the wall would end where a breast turns under.
fn to_the_wall(at: V, faces: V) -> f32 {
    let (aside, down) = (-faces[0] * at[0].signum(), -faces[2]);
    let turned = down.max(0.0).atan2(aside).to_degrees();
    let corner = ease(((aside.max(0.0).hypot(down) - 0.15) / 0.45).max(0.0)) * (1.0 - ease((turned - CORNER) / CORNER_OVER))
        * (1.0 - ease((at[0].abs() - CORNER_ASIDE) / CORNER_OVER_ASIDE));
    shape::inner(at, faces).max(if down > 0.0 { corner } else { 0.0 })
}

/// See [`Bends::meets`].
fn meets(level: &Level, cells: &[Cell], asides: &[super::sits::Aside], faces: &[V]) -> Vec<V> {
    let mut way: Vec<f32> = asides.iter().zip(cells).enumerate().map(|(i, (a, c))| {
        let at = level.places[i].0;
        let off = (a.at[0] * at[0].signum()).max(0.0) + TOUCH_ROUND;
        let under = MEETS_UNDER + c.height.map_or(0.0, |h| h.max(0.0));
        let most = if c.height.is_some() { under } else { under + (MEETS_MOST - under).max(0.0) * ease(c.edge / MEETS_FROM) };
        // Close by it goes all the way, further off ever less of it.
        off.min(most * (1.0 - (-off * 1.5 / most).exp())) * to_the_wall(at, faces[i])
    }).collect();
    level.even(&mut way, level.rounds, |_, v| v);
    way.iter().zip(asides).enumerate().map(|(i, (w, a))| a.to.map(|v| -v * w * level.places[i].0[0].signum())).collect()
}

/// What lies over a mesh of hers: `cloth` as it sits on her, `lies` the same clothes where they are now.
pub fn on_her(level: Arc<Level>, cloth: &[shape::Cloth], lies: &[shape::Lies], ways: Option<&super::sits::Ways>) -> OnHer {
    let mut cells = shape::cells_at(cloth, &level.places);
    let of = ways.and_then(|w| super::sits::bends(&level, w)).unwrap_or_default();
    let mut outs = Vec::new();
    if let Some(under) = ways.filter(|_| !lies.is_empty()).and_then(|w| super::sits::under(&level, w, &of, lies)) {
        cells.iter_mut().zip(&under.0).for_each(|(c, u)| (c.cover, c.grows) = (u.0, u.1));
        outs = under.0.into_iter().map(|u| u.2).collect();
    }
    let asides = ways.and_then(|w| super::sits::asides(&level, w)).unwrap_or_default();
    let faces = faces_of(&level, &asides);
    let meets = meets(&level, &cells, &asides, &faces);
    (level, cells, Arc::new(Bends { of, outs, meets, asides, faces, over: Vec::new() }))
}

/// With what is worn over her top.
pub fn over_it((level, cells, bends): OnHer, over: &[shape::Cloth]) -> OnHer {
    if over.is_empty() { return (level, cells, bends) }
    let mut lies = shape::cells_at(over, &level.places);
    lies.iter_mut().zip(&cells).for_each(|(o, c)| (o.cover, o.grows) = (c.cover, c.grows));
    let bends = Arc::try_unwrap(bends).unwrap_or_default();
    (level, cells, Arc::new(Bends { over: lies, ..bends }))
}

/// Which mesh her piece gets in place of `model`. `None`: leave it.
pub fn own_model(model: u64) -> Option<u64> {
    static THERE: OnceLock<bool> = OnceLock::new();
    let there = || {
        let dir = crate::state::store_root().parent().map(|mods| mods.join("stream").join("top_press"));
        let there = dir.is_some_and(|dir| FILES.iter().all(|f| dir.join(f).is_file()));
        tracing::info!("vi_body [top press]: her own body mesh is {}", if there { "installed" } else { "not installed, her skin stays as it is" });
        there
    };
    (model == SHARED && *THERE.get_or_init(there)).then_some(OWN)
}

/// Is this mesh ours to change? `words`: its packed points.
pub fn marked(words: &[u64]) -> bool {
    words.len() > MARK.len() && MARK.iter().zip(words).all(|(m, w)| *m == *w as u8)
}

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(a: V) -> V {
    let l = dot(a, a).sqrt();
    if l > 1e-12 { a.map(|v| v / l) } else { [0.0; 3] }
}

/// The largest number in each packed field.
const MOST_OF: V = [16_777_215.0, 16_777_215.0, 65_535.0];

/// Where the axes of the packed fields go, and the box.
#[derive(Clone, Copy, Debug)]
struct Packing {
    axes: [usize; 3],
    base: V,
    step: V,
}

impl Packing {
    fn read(at: usize) -> Option<Self> {
        let h = read_safe::<[u32; HEADER / 4]>(at)?;
        let three = |i: usize| [h[i], h[i + 1], h[i + 2]].map(f32::from_bits);
        let axes = [[2, 1, 0], [2, 0, 1], [0, 1, 2]].get(h[0x1B] as usize).copied()?;
        let p = Self { axes, base: three(0x18), step: three(0x1C) };
        (p.base.iter().all(|v| v.is_finite()) && p.step.iter().all(|v| v.is_finite() && *v > 0.0)).then_some(p)
    }

    /// From the four words of a box, +0x60 to +0x80.
    fn of(words: &[u64]) -> Option<Self> {
        let h: Vec<u32> = words.iter().flat_map(|w| [*w as u32, (*w >> 32) as u32]).collect();
        let three = |i: usize| Some([*h.get(i)?, *h.get(i + 1)?, *h.get(i + 2)?].map(f32::from_bits));
        let axes = [[2, 1, 0], [2, 0, 1], [0, 1, 2]].get(*h.get(3)? as usize).copied()?;
        let p = Self { axes, base: three(0)?, step: three(4)? };
        (p.base.iter().all(|v| v.is_finite()) && p.step.iter().all(|v| v.is_finite() && *v > 0.0)).then_some(p)
    }

    /// The same box, larger by this much on every side.
    fn with_room(&self, room: f32) -> Self {
        Self { base: self.base.map(|b| b - room), step: std::array::from_fn(|k| self.step[k] + 2.0 * room / MOST_OF[k]), ..*self }
    }

    /// The words of this box, the rest as in `own`.
    fn boxed(&self, own: &[u64]) -> Vec<u64> {
        let mut h: Vec<u32> = own.iter().flat_map(|w| [*w as u32, (*w >> 32) as u32]).collect();
        (0..3).for_each(|k| (h[k], h[4 + k]) = (self.base[k].to_bits(), self.step[k].to_bits()));
        h.chunks_exact(2).map(|w| u64::from(w[0]) | u64::from(w[1]) << 32).collect()
    }

    /// The word of a point in this box.
    fn word(&self, at: V) -> u64 {
        // `base` goes by the packed fields, as `step` does.
        self.moved(0, std::array::from_fn(|c| at[c] - self.axes.iter().position(|a| *a == c).map_or(0.0, |k| self.base[k])))
    }

    /// The word of a point that lies `way` from where `word` is.
    fn moved(&self, word: u64, way: V) -> u64 {
        let f = [word >> 8 & 0xFF_FFFF, (word >> 32 & 0xFFFF) << 8 | word & 0xFF, word >> 48];
        let [a, b, c] = std::array::from_fn(|k| {
            (f[k] as f64 + f64::from(way[self.axes[k]]) / f64::from(self.step[k])).round().clamp(0.0, f64::from(MOST_OF[k])) as u64
        });
        b & 0xFF | a << 8 | (b >> 8) << 32 | c << 48
    }
}

/// Normals: two 10-bit numbers of an octahedron.
fn normal(w: u32) -> V {
    let f = |v: u32| (v & 1023) as f32 / 1023.0 * 2.0 - 1.0;
    let (x, y) = (f(w), f(w >> 10));
    let z = 1.0 - x.abs() - y.abs();
    let (x, y) = if z < 0.0 { ((1.0 - y.abs()).copysign(x), (1.0 - x.abs()).copysign(y)) } else { (x, y) };
    unit([x, y, z])
}

/// The two axes across a normal from which the game counts the angle of its tangent (Duff et al. 2017).
fn axes_of(n: V) -> [V; 2] {
    let s = if n[2] >= 0.0 { 1.0 } else { -1.0 };
    let q = -1.0 / (s + n[2]);
    let b = n[0] * n[1] * q;
    [[1.0 + s * n[0] * n[0] * q, s * b, -s * n[0]], [b, s + n[1] * n[1] * q, -n[1]]]
}

/// The way of the skin's picture that a normal's word holds beside the normal: bits 20 to 29, the angle in its axes. The
/// fine relief of the skin is lit by it.
fn tangent(w: u32) -> V {
    let [x, y] = axes_of(normal(w));
    let (sin, cos) = ((w >> 20 & 1023) as f32 / -1023.0 * std::f32::consts::TAU).sin_cos();
    std::array::from_fn(|k| x[k] * cos + y[k] * sin)
}

/// The other way of the picture, across the tangent.
fn across(w: u32) -> V {
    let side = if w >> 30 & 1 == 1 { 1.0 } else { -1.0 };
    cross(normal(w), tangent(w)).map(|v| v * side)
}

/// The word with the normal `n` and the tangent `t`. The axes differ from normal to normal, so the angle has to be
/// counted again, or the relief is lit from anywhere.
fn pack_normal(old: u32, n: V, t: V) -> u32 {
    // A few words lack the top bit that all others have, and mean something else.
    if old >> 31 == 0 {
        return old;
    }
    let s = (n[0].abs() + n[1].abs() + n[2].abs()).max(1e-12);
    let [x, y, z] = n.map(|v| v / s);
    let (x, y) = if z < 0.0 { ((1.0 - y.abs()).copysign(x), (1.0 - x.abs()).copysign(y)) } else { (x, y) };
    let f = |v: f32| ((v * 0.5 + 0.5) * 1023.0).round().clamp(0.0, 1023.0) as u32;
    let word = f(x) | f(y) << 10;
    let [a, b] = axes_of(normal(word));
    let turn = (dot(t, b).atan2(dot(t, a)) / -std::f32::consts::TAU).rem_euclid(1.0);
    old & 0xC000_0000 | word | ((turn * 1023.0).round() as u32).min(1023) << 20
}

/// Tangents of another picture: three 10-bit numbers and a side.
fn tangent_of(w: u32) -> V {
    std::array::from_fn(|k| (w >> (10 * k) & 1023) as f32 / 1023.0 * 2.0 - 1.0)
}

fn pack_tangent(old: u32, n: V, t: V) -> u32 {
    let along = dot(n, t);
    let t = unit(std::array::from_fn(|k| t[k] - n[k] * along));
    if t == [0.0; 3] {
        return old;
    }
    let f = |v: f32| ((v * 0.5 + 0.5) * 1023.0).round() as u32;
    old & 0xC000_0000 | f(t[0]) | f(t[1]) << 10 | f(t[2]) << 20
}

fn from_half(h: u16) -> f32 {
    let (e, m) = (i32::from(h >> 10 & 31), f32::from(h & 1023));
    let v = if e == 0 { m * 2.0f32.powi(-24) } else { (1.0 + m / 1024.0) * 2.0f32.powi(e - 15) };
    if h >> 15 == 1 { -v } else { v }
}

/// For what a stream of slopes can hold: up to 65504, and nothing below 6e-5.
fn to_half(v: f32) -> u16 {
    let a = v.abs().min(65504.0);
    if !(a >= 6.2e-5) {
        return 0;
    }
    let bits = a.to_bits() + 0x1000;
    let h = ((bits >> 13) - (112 << 10)).min(0x7BFF) as u16;
    if v < 0.0 { h | 0x8000 } else { h }
}

/// Stream 33 of a point: how fast the weights of its bones but the first change along the skin, by its tangent and
/// against [`across`], times two. A half float for the size, and bytes around 128 of which the largest is 127. The game
/// finds the normals of skin that its bones stretch with it, so where the skin is bent or drawn out it has to follow, or
/// breasts of twice the size are full of dents. `to`: what became of the tangent and of the way across it.
fn pack_slopes(own: &[u32], before: u32, after: u32, to: [V; 2]) -> [u32; 4] {
    let mut out = [0u32; 4];
    out[..own.len()].copy_from_slice(own);
    let byte = |i: usize| (own[i / 4] >> (8 * (i % 4))) as u8;
    let size = from_half(own[0] as u16);
    if before >> 31 == 0 || size == 0.0 || !size.is_finite() {
        return out;
    }
    let (aa, ab, bb) = (dot(to[0], to[0]), dot(to[0], to[1]), dot(to[1], to[1]));
    let det = aa * bb - ab * ab;
    if !(det > 1e-3) {
        return out;
    }
    // The new ways, by the old ones that lead there.
    let by = [tangent(after), across(after)].map(|x| {
        let (a, b) = (dot(to[0], x), dot(to[1], x));
        [(a * bb - b * ab) / det, (b * aa - a * ab) / det]
    });
    let mut new = [0.0f32; 14];
    let pairs = (own.len() * 4 - 2) / 2;
    for i in 0..pairs {
        let old = [0, 1].map(|k| (f32::from(byte(2 + 2 * i + k)) - 128.0) / 127.0 * size);
        (new[2 * i], new[2 * i + 1]) = (by[0][0] * old[0] - by[0][1] * old[1], by[1][1] * old[1] - by[1][0] * old[0]);
    }
    let most = new.iter().fold(0.0f32, |a, v| a.max(v.abs()));
    let half = to_half(most);
    out[0] = u32::from(half);
    out[1..own.len()].fill(0);
    for (i, v) in new[..2 * pairs].iter().enumerate() {
        let b = if half == 0 { 128.0 } else { (v / most * 127.0 + 128.0).round() };
        out[(i + 2) / 4] |= (b as u32 & 255) << (8 * ((i + 2) % 4));
    }
    out
}

/// A run of words of a stream: where it starts, and what the game had there.
#[derive(Clone)]
struct Run {
    at: usize,
    own: Vec<u32>,
}

/// A vertex buffer: how many points, and where each stream starts in it. `slopes` with its words for each point.
struct Buffers {
    points: usize,
    count: usize,
    normals: usize,
    tangents: Option<usize>,
    slopes: Option<(usize, usize)>,
    packing: Packing,
}

impl Buffers {
    fn of(geometry: usize) -> Option<Self> {
        let buffer = pointer(geometry + 8)?;
        let points = pointer(buffer + 0x18)?;
        let declaration = pointer(buffer + 0x40)?;
        let count = (read_safe::<u32>(declaration + 0x138)? >> 10) as usize;
        let whole = read_safe::<u32>(buffer + 8)? as usize * (read_safe::<u16>(buffer + 0xC)? & 0xFFF) as usize;
        if !(1..=0x1_0000).contains(&count) {
            return None;
        }
        // Offset of a stream with elements of this size and format.
        let stream = |slot: usize, size: u8, format: u8| {
            let at = read_safe::<u32>(declaration + 4 * slot)? as usize;
            let fits = read_safe::<u8>(declaration + 0xD0 + slot)? == size && read_safe::<u8>(declaration + 0x104 + slot)? == format;
            (fits && at >= HEADER && at + count * size as usize <= whole).then_some(at)
        };
        if stream(0, 8, 0x10)? != HEADER {
            return None;
        }
        Some(Self {
            points,
            count,
            normals: stream(4, 4, 0x29)?,
            tangents: stream(10, 4, 0x18),
            slopes: stream(33, 16, 0x2).map(|at| (4, at)).or_else(|| stream(33, 8, 0xA).map(|at| (2, at))),
            packing: Packing::read(points)?,
        })
    }

    /// End of what is shown to the renderer after a write.
    fn len(&self) -> usize {
        (self.normals.max(self.tangents.unwrap_or(0)) + 4 * self.count).max(self.slopes.map_or(0, |(n, at)| at + 4 * n * self.count))
    }
}

/// What her skin does at a place: how its normal turns, and what a way along it gains, row by row.
type Bent = [f32; 12];

/// One vertex buffer of her own body: what never changes about it.
pub struct Level {
    /// The word of a piece that leads here, and the way on.
    word: usize,
    geometry: usize,
    pub points: usize,
    count: usize,
    /// End of what is shown to the renderer after a write.
    len: usize,
    /// The word of the piece that leads here, and the level of detail.
    kind: (usize, usize),
    /// The middle drawable's nearest level: the one ogc-cloth reads.
    pub middle: bool,
    packing: Packing,
    /// The moving part of the buffer: from the first to the last point near a breast.
    first: usize,
    own: Vec<u64>,
    normals: Run,
    tangents: Option<Run>,
    /// Two or four words for each point, see [`pack_slopes`].
    slopes: Option<(usize, Run)>,
    /// Points near the breasts, those in one place together. `spots`: the points of `own` in each place.
    /// Places past `core` are no top's: only the fat under the skin moves them, see [`shape::chest`].
    pub places: Vec<(V, V)>,
    pub core: usize,
    /// The places of her skin near the breasts and further around, with the bones they hang on. Only in the middle one.
    pub hang: Option<Vec<(V, super::sits::Hold)>>,
    /// The faces between those.
    pub around: Vec<[u32; 3]>,
    /// The bones that each of `places` hangs on.
    pub holds: Option<Vec<super::sits::Hold>>,
    held: Vec<Held>,
    spots: Vec<Vec<u32>>,
    /// Faces that move, as numbers of places, and of points that never move after them.
    faces: Vec<[u32; 3]>,
    fixed: Vec<V>,
    /// How far it is from each place to the nearest of those.
    stays: Vec<f32>,
    /// Of the first `core` places alone; `near` has them all.
    neighbours: Vec<Vec<u32>>,
    near: Vec<Vec<u32>>,
    /// Where the mesh is fine, places further around each: evened out by its neighbours alone it would hardly change there.
    further: Vec<(f32, Vec<u32>)>,
    /// Rounds of evening out that reach [`EVEN`] in this mesh, and the way out of each place, evened out alike: a bulge
    /// of some centimetres would make a wrinkle of every bump of the skin.
    pub rounds: usize,
    out: Vec<V>,
    /// The area of skin that goes with each place.
    areas: Vec<f32>,
}

impl Level {
    /// `None`: not a mesh of hers, or nothing of it is near the breasts.
    fn read(word: usize, (model, geometry): (usize, usize), kind: (usize, usize)) -> Option<Level> {
        let b = Buffers::of(geometry)?;
        let len = b.len();
        let Buffers { points, count, normals, tangents, slopes, packing } = b;
        if count <= MARK.len() || !marked(&read_words(points + HEADER, MARK.len() + 1)?) {
            return None;
        }
        let mut mesh = shape::Mesh::default();
        super::geometry(geometry, None, &mut mesh)?;
        let words = read_words(points + HEADER, count)?;

        // Points in one place are one: textures have seams, the skin has none.
        let mut place: HashMap<u64, u32> = HashMap::new();
        let (mut at, mut of) = (Vec::new(), Vec::with_capacity(count));
        for (i, w) in words.iter().enumerate() {
            of.push(*place.entry(*w).or_insert_with(|| {
                at.push(mesh.points[i]);
                at.len() as u32 - 1
            }));
        }
        let mut faces: Vec<[u32; 3]> = mesh.faces.iter().map(|f| f.map(|i| of[i as usize])).collect();
        faces.retain(|[a, b, c]| a != b && b != c && a != c);
        let whole = if kind == MIDDLE { faces.clone() } else { Vec::new() };
        let mut facing = vec![[0.0f32; 3]; at.len()];
        for f in &faces {
            let n = face_normal(f.map(|i| at[i as usize]));
            f.iter().for_each(|&i| (0..3).for_each(|k| facing[i as usize][k] += n[k]));
        }
        // Which side of a face is out is taken from the mesh's own normals.
        let shown = read_u32(points + normals, count)?;
        let same: f32 = (0..count).map(|i| dot(normal(shown[i]), unit(facing[of[i] as usize]))).sum();
        if same < 0.0 {
            facing.iter_mut().for_each(|n| *n = n.map(|v| -v));
            faces.iter_mut().for_each(|f| f.swap(0, 1));
        }

        let holds: Vec<Option<Held>> = at.iter().map(|&p| shape::held(p)).collect();
        let mut number = vec![u32::MAX; at.len()];
        let (mut places, mut held) = (Vec::new(), Vec::new());
        for (i, h) in holds.iter().enumerate() {
            if let Some(h) = h {
                number[i] = places.len() as u32;
                places.push((at[i], unit(facing[i])));
                held.push(*h);
            }
        }
        let core = places.len();
        if core == 0 {
            return None;
        }
        for (i, p) in at.iter().enumerate().filter(|(i, p)| holds[*i].is_none() && shape::chest(**p) > 0.01) {
            number[i] = places.len() as u32;
            places.push((*p, unit(facing[i])));
            held.push(Held { side: usize::from(p[0] > 0.0), gives: 0.0, swells: 0.0 });
        }
        let moving = places.len();
        if moving > MOST {
            return None;
        }
        faces.retain(|f| f.iter().any(|&i| (number[i as usize] as usize) < moving));
        // The points around the moving ones turn with the faces they share: they come along, but stay in place.
        let mut fixed = Vec::new();
        for &i in faces.iter().flatten() {
            if number[i as usize] == u32::MAX {
                number[i as usize] = (moving + fixed.len()) as u32;
                fixed.push(at[i as usize]);
            }
        }
        faces.iter_mut().for_each(|f| *f = f.map(|i| number[i as usize]));
        // To a top all that is past the core stays.
        let still: Vec<V> = fixed.iter().copied().chain(places[core..].iter().map(|p| p.0)).collect();
        let stays = places.iter().map(|p| still.iter().map(|f| { let d = sub(p.0, *f); dot(d, d) }).fold(f32::MAX, f32::min).sqrt()).collect();
        let mut near = vec![Vec::new(); moving];
        for f in &faces {
            for k in 0..3 {
                for (a, b) in [(f[k], f[(k + 1) % 3]), (f[(k + 1) % 3], f[k])] {
                    if (a as usize) < moving && (b as usize) < moving && !near[a as usize].contains(&b) {
                        near[a as usize].push(b);
                    }
                }
            }
        }
        let mut neighbours = near.clone();
        neighbours[core..].iter_mut().for_each(Vec::clear);
        neighbours.iter_mut().for_each(|n| n.retain(|k| (*k as usize) < core));
        let lines = || neighbours.iter().enumerate().flat_map(|(i, n)| n.iter().map(move |&k| (i, k as usize)));
        let long: f32 = lines().map(|(i, k)| { let l = sub(places[i].0, places[k].0); dot(l, l).sqrt() }).sum::<f32>() / lines().count().max(1) as f32;
        let rounds = ((EVEN / long.max(1e-3)).powi(2) as usize).clamp(2, 60);
        let mut further = further(&places[..core], &neighbours[..core]);
        further.resize(moving, (0.0, Vec::new()));
        let mut out: Vec<V> = places.iter().map(|p| p.1).collect();
        for _ in 0..rounds {
            let old = out.clone();
            for (o, near) in out.iter_mut().zip(&neighbours).take(core) {
                *o = unit(near.iter().fold(*o, |a, &k| std::array::from_fn(|c| a[c] + old[k as usize][c])));
            }
        }
        let mine: Vec<usize> = (0..count).filter(|&i| (number[of[i] as usize] as usize) < moving).collect();
        let (first, last) = (*mine.first()?, *mine.last()?);
        if first < MARK.len() || mine.len() > MOST {
            return None;
        }
        let mut spots = vec![Vec::new(); moving];
        mine.iter().for_each(|&i| spots[number[of[i] as usize] as usize].push((i - first) as u32));
        let all = super::sits::names(model).and_then(|names| super::sits::holds(geometry, &names, count));
        let holds = all.as_ref().map(|h| spots.iter().map(|s| h[first + s[0] as usize]).collect());
        let mut numbered = vec![u32::MAX; at.len()];
        let hang: Option<Vec<_>> = all.filter(|_| kind == MIDDLE).map(|h| {
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            places[..core].iter().for_each(|p| (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p.0[k] - super::sits::WIDER), hi[k].max(p.0[k] + super::sits::WIDER))));
            let mut n = 0;
            (0..count).filter(|&i| {
                let (o, p) = (of[i] as usize, at[of[i] as usize]);
                let new = numbered[o] == u32::MAX && (0..3).all(|k| (lo[k]..hi[k]).contains(&p[k]));
                if new {
                    numbered[o] = n;
                    n += 1;
                }
                new
            }).map(|i| (at[of[i] as usize], h[i])).collect()
        });
        let around = whole.into_iter().map(|f| f.map(|i| numbered[i as usize])).filter(|f| f.iter().all(|i| *i != u32::MAX)).collect();
        let run = |from: usize| Some(Run { at: from + 4 * first, own: read_u32(points + from + 4 * first, last + 1 - first)? });
        let mut level = Level {
            word,
            geometry,
            points,
            count,
            len,
            kind,
            middle: kind == MIDDLE,
            packing,
            first,
            own: words[first..=last].to_vec(),
            normals: run(normals)?,
            tangents: tangents.and_then(run),
            slopes: slopes.and_then(|(n, from)| {
                let at = from + 4 * n * first;
                Some((n, Run { at, own: read_u32(points + at, n * (last + 1 - first))? }))
            }),
            places,
            core,
            hang,
            around,
            holds,
            held,
            spots,
            faces,
            stays,
            fixed,
            neighbours,
            near,
            further,
            rounds,
            out,
            areas: Vec::new(),
        };
        level.areas = level.area_of_each();
        // How much the skin gives is known at 130 points only, and jumps between them.
        let mut gives: Vec<f32> = level.held.iter().map(|h| h.gives.max(h.swells * SOFT_BESIDE)).collect();
        let mut swells: Vec<f32> = level.held.iter().map(|h| h.swells).collect();
        level.even(&mut gives, level.rounds * 2, |_, v| v);
        level.even(&mut swells, level.rounds, |_, v| v);
        level.held.iter_mut().zip(gives.iter().zip(&swells)).for_each(|(h, (g, s))| (h.gives, h.swells) = (*g, *s));
        Some(level)
    }

    fn area_of_each(&self) -> Vec<f32> {
        let mut out = vec![0.0; self.places.len()];
        for f in self.faces.iter().filter(|f| f.iter().all(|&i| (i as usize) < self.places.len())) {
            let n = face_normal(f.map(|i| self.places[i as usize].0));
            // What a top reckons with ends at its core.
            let ends = f.iter().any(|&i| i as usize >= self.core);
            f.iter().filter(|&&i| !ends || i as usize >= self.core).for_each(|&i| out[i as usize] += dot(n, n).sqrt() / 6.0);
        }
        out
    }

    /// The way each place goes when it goes out by one.
    pub fn outs(&self) -> &[V] {
        &self.out
    }

    /// Faces that move, by numbers of places. Numbers past them are points that never do.
    pub fn faces(&self) -> &[[u32; 3]] {
        &self.faces
    }

    /// Every place takes on some of what the places around it have, this many times over.
    pub fn even(&self, of: &mut [f32], rounds: usize, limit: impl Fn(usize, f32) -> f32) {
        let mut old = of.to_vec();
        for _ in 0..rounds {
            for (i, near) in self.neighbours.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
                let sum: f32 = near.iter().map(|&k| old[k as usize]).sum();
                of[i] = limit(i, (old[i] + sum / near.len() as f32) * 0.5);
            }
            old.copy_from_slice(of);
        }
    }

    /// Skin is soft: it never folds sharper than [`BEND`], and no two faces side by side by more than [`FOLD`], or their edge
    /// would be seen. Where it would, the places move towards the middle of their neighbours, only as far as that takes.
    fn unfold(&self, ways: &mut Vec<V>) {
        let far = |a: usize, b: usize| { let l = sub(self.places[a].0, self.places[b].0); dot(l, l).sqrt() };
        let most: Vec<f32> = self.neighbours.iter().enumerate().map(|(i, near)| {
            let long = near.iter().map(|&k| far(i, k as usize)).sum::<f32>() / near.len().max(1) as f32;
            (long * long / BEND).min(long * FOLD) / 4.0
        }).collect();
        for _ in 0..UNFOLD_ROUNDS {
            let old = ways.clone();
            for ((way, near), most) in ways.iter_mut().zip(&self.neighbours).zip(&most).filter(|((_, n), _)| !n.is_empty()) {
                let share = 1.0 / near.len() as f32;
                let to: V = std::array::from_fn(|c| near.iter().map(|&k| old[k as usize][c]).sum::<f32>() * share - way[c]);
                let off = dot(to, to).sqrt();
                if off > *most {
                    let by = (1.0 - most / off) * 0.9;
                    (0..3).for_each(|c| way[c] += to[c] * by);
                }
            }
        }
    }

    /// The same over a wider way where the mesh is fine, as far as `share` says.
    fn even_further(&self, of: &mut [f32], share: impl Fn(usize) -> f32) {
        for _ in 0..FURTHER_ROUNDS {
            let old = of.to_vec();
            for (i, (fine, far)) in self.further.iter().enumerate().filter(|(_, f)| !f.1.is_empty()) {
                let sum: f32 = far.iter().map(|&k| old[k as usize]).sum();
                of[i] += (sum / far.len() as f32 - old[i]) * share(i) * fine;
            }
        }
    }

    /// Which way each place goes for this field.
    fn ways(&self, field: &Field, cells: &[Cell], bends: &Bends) -> Vec<V> {
        self.ways_even(field, cells, bends, SMOOTH)
    }

    /// The same with her skin under the cloth evened out `times` as long as elsewhere.
    fn ways_even(&self, field: &Field, cells: &[Cell], bends: &Bends, times: usize) -> Vec<V> {
        let n = cells.len();
        let hold: Vec<f32> = self.held.iter().map(|h| (h.gives.max(h.swells) * 2.0).min(1.0)).collect();
        let faces = |i: usize| bends.faces.get(i).copied().unwrap_or(self.out[i]);
        // How high the edge stands and how high the roll is changes slowly along the edge.
        let mut edge: Vec<f32> = cells.iter().map(|c| field.edge(*c)).collect();
        self.even(&mut edge, self.rounds * 2, |_, v| v);
        let mut roll: Vec<f32> = (0..n).map(|i| field.roll((self.places[i].0, faces(i)), self.held[i], cells[i])).collect();
        self.even(&mut roll, self.rounds * 2, |_, v| v);
        let mut lower: Vec<f32> = cells.iter().map(|c| shape::lower(*c)).collect();
        self.even(&mut lower, self.rounds * 2, |_, v| v);
        let most = |i: usize, way: f32| cells[i].height.map_or(way, |h| way.min(field.under(self.held[i], cells[i], h, edge[i], roll[i])));
        let mut way: Vec<f32> = (0..n).map(|i| {
            let way = most(i, field.level(self.held[i], cells[i], edge[i], roll[i], lower[i]));
            let (out, less) = field.spread((self.places[i].0, faces(i)), self.held[i], cells[i]);
            way * (1.0 - less) + out + field.filled((self.places[i].0, faces(i)), self.held[i]) - field.settle(self.held[i], cells[i], to_the_wall(self.places[i].0, faces(i)).max(ease((-faces(i)[2] - 0.1) / 0.5)))
        }).collect();
        // Bare skin is one round shape, however ragged the edge beside it. The first millimetres stay as they are: the roll
        // is steep there.
        let raw = way.clone();
        self.even(&mut way, self.rounds * BARE_SMOOTH, |i, v| {
            let away = if cells[i].height.is_none() { ease((cells[i].edge - 0.002) / 0.010) } else { 0.0 };
            raw[i] + (v - raw[i]) * away
        });
        // Deep under the cloth she is smooth, whatever the cloth does. Not near the edge: points at uneven ways from each
        // other would make folds of the lip there.
        let raw = way.clone();
        self.even(&mut way, self.rounds * times, |i, v| {
            let inside = if cells[i].height.is_some() { ease((cells[i].edge - 0.006) / 0.012) } else { 0.0 };
            raw[i] + (v - raw[i]) * inside
        });
        self.even_further(&mut way, |i| if cells[i].height.is_some() { ease((cells[i].edge - 0.006) / 0.012) } else { 0.0 });
        // The skin beside a strap or an edge goes in with it, or they would lie in a slit.
        let back: Vec<f32> = (0..bends.outs.len()).map(|i| field.back(cells[i], way[i])).collect();
        let mut wide = back.clone();
        if back.iter().any(|b| *b > 0.0) {
            self.even(&mut wide, self.rounds, |i, v| v.max(back[i]));
        }
        // It leans over the edge, the most where it is steep.
        let mut over: [Vec<f32>; 3] = std::array::from_fn(|c| (0..n).map(|i| {
            let edge = cells[i].edge;
            if cells[i].height.is_some() { 0.0 } else { cells[i].to[c] / edge.max(1e-4) * way[i].max(0.0) * LEAN * (1.0 - ease(edge / LEANS)) }
        }).collect());
        over.iter_mut().for_each(|o| self.even(o, self.rounds, |_, v| v));
        // Pressed in, a breast goes towards her chest as a whole. If every place went the way it faces, its front would
        // become a hollow around the nipple.
        let mut front = [[0.0f32; 3]; 2];
        for ((h, o), area) in self.held.iter().zip(&self.out).zip(&self.areas) {
            (0..3).for_each(|c| front[h.side][c] += o[c] * area * h.gives);
        }
        let front = front.map(unit);
        // And it fades out where the skin has nothing to give.
        let mut ways: Vec<V> = (0..n).map(|i| {
            // What goes in goes straight in, what comes out the way it has room, from the edge on more and more.
            let free = if way[i] > 0.0 { ease(cells[i].edge / FLOWS) } else { 0.0 };
            let flow = shape::flow(self.places[i].0, self.out[i], faces(i));
            let ahead = front[self.held[i].side];
            let whole = if way[i] < 0.0 { ease(dot(ahead, self.out[i]) / 0.5) * ease(-way[i] / 0.004) } else { 0.0 };
            let go: V = std::array::from_fn(|c| self.out[i][c] + (flow[c] - self.out[i][c]) * free + (ahead[c] - self.out[i][c]) * whole);
            let shown: V = std::array::from_fn(|c| over[c][i] + go[c] * way[i]);
            let made: V = bends.of.get(i).map_or(shown, |b| std::array::from_fn(|c| b[0][c] * shown[0] + b[1][c] * shown[1] + b[2][c] * shown[2]));
            let back = wide.get(i).copied().unwrap_or(0.0);
            let meets = bends.meets.get(i).map_or([0.0; 3], |m| m.map(|v| v * field.meets(self.held[i])));
            std::array::from_fn(|c| (made[c] + meets[c] - bends.outs.get(i).map_or(0.0, |o| o[c] * back)) * hold[i])
        }).collect();
        self.unfold(&mut ways);
        let strings = super::strings::taut();
        ways.into_iter().enumerate().map(|(i, way)| {
            // Her mesh is coarse up there: next to skin that stays a place goes no further than a share of the way to it, or
            // there would be a step.
            let mut way = way.map(|v| v * (1.0 + (dot(way, way).sqrt() / (self.stays[i] * STEEP + STEP)).powi(4)).powf(-0.25));
            // A small string bikini holds nothing: her breasts keep their own shape under it.
            let rest = super::strings::of_the_press(field.small);
            way = way.map(|v| v * rest);
            // Strings pulled tight cut into her, and she stands up beside them.
            let cut = super::strings::cut(&strings, self.places[i].0, self.out[i]) * (field.tight / 2.0).min(1.0) * hold[i];
            (0..3).for_each(|c| way[c] += self.out[i][c] * cut);
            // Neither goes into the other one.
            let Some(a) = bends.asides.get(i) else { return way };
            let side = self.places[i].0[0].signum();
            let (was, now) = (a.at[0] * side + TOUCH, (a.at[0] + dot(a.by, way)) * side + TOUCH);
            // Only what the top does counts: skin that was that close is left there.
            let over = (touches(now) - now).max(0.0) - (touches(was) - was).max(0.0);
            if over > 0.0 && way != [0.0; 3] { std::array::from_fn(|c| way[c] + a.to[c] * over * side) } else { way }
        }).collect()
    }

    /// The same for soft flesh, which gives more: her skin is not torn from the skin around it.
    fn rooted(&self, stays: f32, way: V) -> V {
        let far = dot(way, way).sqrt();
        way.map(|v| v * (1.0 + (far / (stays * STRETCHES + STEP)).powi(4)).powf(-0.25))
    }

    /// How much larger each breast is when every place has gone its way (as made).
    fn grows(&self, way: &[V]) -> [f32; 2] {
        // Seen from the middle of her chest every face has a share of what is behind it.
        let from = [0.0, 0.0, 0.25];
        let was = |i: u32| self.places.get(i as usize).map(|p| p.0).or_else(|| self.fixed.get(i as usize - self.places.len()).copied()).unwrap_or(from);
        let now = |i: u32| { let (p, w) = (was(i), way.get(i as usize).copied().unwrap_or_default()); [p[0] + w[0], p[1] + w[1], p[2] + w[2]] };
        let behind = |[a, b, c]: [V; 3]| dot(sub(a, from), cross(sub(b, from), sub(c, from))) / 6.0;
        let (mut grown, mut alike) = ([0.0f32; 2], 0.0);
        for f in &self.faces {
            let old = f.map(was);
            // What comes out between them is half of each.
            let (more, left) = (behind(f.map(now)) - behind(old), ease(0.5 + (old[0][0] + old[1][0] + old[2][0]) / 3.0 / BETWEEN));
            (grown[0], grown[1]) = (grown[0] + more * left, grown[1] + more * (1.0 - left));
            alike += self.out.get(f[0] as usize).map_or(0.0, |o| dot(*o, face_normal(old)));
        }
        grown.map(|v| if alike < 0.0 { -v } else { v })
    }

    /// The field with which her breasts are as large as before.
    fn kept(&self, field: &Field, cells: &[Cell], bends: &Bends) -> Field {
        // How large she is hardly depends on how smooth she is under the cloth.
        field.keep(|f| self.grows(&self.ways_even(f, cells, bends, 1)))
    }

    /// What the cloth over each place says about where the breast goes.
    pub fn spots_of<'a>(&'a self, cells: &'a [Cell], bends: &'a Bends) -> impl Iterator<Item = shape::Spot> + 'a {
        self.areas.iter().enumerate().zip(cells).take(self.core).map(|((i, &area), &cell)| shape::Spot { at: self.places[i].0, out: self.out[i], faces: bends.faces.get(i).copied().unwrap_or(self.out[i]), held: self.held[i], area, cell, meets: bends.meets.get(i).map_or(0.0, |m| dot(*m, self.out[i])) })
    }

    /// How her skin bends when every place has gone its way.
    fn bent(&self, way: &[V]) -> Vec<Bent> {
        if way.iter().all(|w| *w == [0.0; 3]) {
            return vec![[0.0; 12]; way.len()];
        }
        let moved: Vec<V> = self.places.iter().zip(way).map(|((p, _), w)| std::array::from_fn(|k| p[k] + w[k])).collect();
        let place = |i: u32| moved.get(i as usize).or_else(|| self.fixed.get(i as usize - moved.len())).copied().unwrap_or_default();
        let was = |i: u32| self.places.get(i as usize).map(|p| p.0).or_else(|| self.fixed.get(i as usize - moved.len()).copied()).unwrap_or_default();
        let mut facing = vec![[0.0f32; 3]; self.places.len()];
        let mut before = facing.clone();
        // What becomes of a way along the skin, less that way itself: its rows, and the area they were taken over.
        let mut drawn = vec![([[0.0f32; 3]; 3], 0.0f32); self.places.len()];
        for f in &self.faces {
            let (new, old) = (f.map(place), f.map(was));
            let (n, o) = (face_normal(new), face_normal(old));
            let (e, g, area2) = (sub(old[1], old[0]), sub(old[2], old[0]), dot(o, o));
            let mut rows = [[0.0f32; 3]; 3];
            if area2 > 1e-20 {
                let (by_e, by_g) = (cross(g, o).map(|v| v / area2), cross(o, e).map(|v| v / area2));
                let (de, dg) = (sub(sub(new[1], new[0]), e), sub(sub(new[2], new[0]), g));
                let area = area2.sqrt();
                rows = std::array::from_fn(|r| std::array::from_fn(|c| (de[r] * by_e[c] + dg[r] * by_g[c]) * area));
            }
            for &i in f {
                if let (Some(a), Some(b), Some(d)) = (facing.get_mut(i as usize), before.get_mut(i as usize), drawn.get_mut(i as usize)) {
                    (0..3).for_each(|k| (a[k], b[k]) = (a[k] + n[k], b[k] + o[k]));
                    (0..3).for_each(|r| (0..3).for_each(|c| d.0[r][c] += rows[r][c]));
                    d.1 += area2.sqrt();
                }
            }
        }
        // Where the edge of a top crosses her faces aslant they fold a little, and the light would show every fold.
        let mut bent: Vec<Bent> = facing.iter().zip(&before).zip(&drawn).map(|((new, old), (rows, area))| {
            let turn = sub(unit(*new), unit(*old));
            std::array::from_fn(|k| if k < 3 { turn[k] } else { rows[(k - 3) / 3][k % 3] / area.max(1e-12) })
        }).collect();
        let mut was = bent.clone();
        for _ in 0..(self.rounds / 5).max(1) {
            std::mem::swap(&mut bent, &mut was);
            for ((b, w), near) in bent.iter_mut().zip(&was).zip(&self.near) {
                let mut sum = [0.0f32; 12];
                near.iter().for_each(|&k| sum.iter_mut().zip(&was[k as usize]).for_each(|(s, v)| *s += v));
                let share = 0.5 / near.len().max(1) as f32;
                *b = if near.is_empty() { *w } else { std::array::from_fn(|k| w[k] * 0.5 + sum[k] * share) };
            }
        }
        bent
    }

    /// The words of the moving part when every place has gone its way and her skin is [`Level::bent`] by it.
    fn shaped(&self, way: &[V], bent: &[Bent]) -> Words {
        let mut out = Words {
            points: self.own.clone(),
            normals: self.normals.own.clone(),
            tangents: self.tangents.as_ref().map(|t| t.own.clone()),
            slopes: self.slopes.as_ref().map(|t| t.1.own.clone()),
        };
        for ((spots, way), bent) in self.spots.iter().zip(way).zip(bent) {
            for &s in spots {
                let s = s as usize;
                if *way != [0.0; 3] {
                    out.points[s] = self.packing.moved(self.own[s], *way);
                }
                out.light(s, bent, &self.normals, self.tangents.as_ref(), self.slopes.as_ref());
            }
        }
        out
    }

    fn is_worn(&self, worn: &[Piece]) -> bool {
        worn.iter().any(|p| DRAWABLES.iter().any(|&w| p[w] as usize == self.word))
    }

    /// The mesh is still where it was found.
    fn there(&self) -> bool {
        pointer(self.geometry + 8).and_then(|b| pointer(b + 0x18)) == Some(self.points)
            && read_words(self.points + HEADER, MARK.len() + 1).is_some_and(|w| marked(&w))
    }

    fn in_memory(&self) -> Option<Vec<u64>> {
        read_words(self.points + HEADER + 8 * self.first, self.own.len())
    }

    fn write(&self, w: &Words) -> bool {
        write_words(self.points + HEADER + 8 * self.first, &w.points)
            && write_u32(self.points + self.normals.at, &w.normals)
            && self.tangents.as_ref().zip(w.tangents.as_ref()).is_none_or(|(run, t)| write_u32(self.points + run.at, t))
            && self.slopes.as_ref().zip(w.slopes.as_ref()).is_none_or(|((_, run), t)| write_u32(self.points + run.at, t))
    }
}

struct Words {
    points: Vec<u64>,
    normals: Vec<u32>,
    tangents: Option<Vec<u32>>,
    slopes: Option<Vec<u32>>,
}

impl Words {
    /// The normal of point `s` and all that goes with it, where the skin is bent like this.
    fn light(&mut self, s: usize, bent: &Bent, normals: &Run, tangents: Option<&Run>, slopes: Option<&(usize, Run)>) {
        if bent.iter().all(|v| v.abs() <= 1e-4) {
            return;
        }
        let to = |t: V| -> V { std::array::from_fn(|k| t[k] + dot([bent[3 + 3 * k], bent[4 + 3 * k], bent[5 + 3 * k]], t)) };
        let own = normals.own[s];
        let old = normal(own);
        let n = unit(std::array::from_fn(|k| old[k] + bent[k]));
        let ways = [to(tangent(own)), to(across(own))];
        let word = pack_normal(own, n, ways[0]);
        self.normals[s] = word;
        if let (Some(t), Some(own)) = (&mut self.tangents, tangents) {
            t[s] = pack_tangent(own.own[s], n, to(tangent_of(own.own[s])));
        }
        if let (Some(to), Some((n, run))) = (&mut self.slopes, slopes) {
            let at = n * s..n * (s + 1);
            to[at.clone()].copy_from_slice(&pack_slopes(&run.own[at], own, word, ways)[..*n]);
        }
    }
}

/// See [`Level::further`]: a mesh is fine where neighbours are closer than the first, less and less up to twice that, and it looks as far as the second.
const FINE: f32 = 0.003;
const FURTHER: f32 = 0.008;
const FURTHER_MOST: usize = 16;
const FURTHER_ROUNDS: usize = 4;
/// See [`Level::unfold`]: the sharpest bend of pressed skin (radius, as made) and the most between two faces (radians).
const BEND: f32 = 0.020;
const FOLD: f32 = 0.26;
const UNFOLD_ROUNDS: usize = 60;

fn further(places: &[(V, V)], neighbours: &[Vec<u32>]) -> Vec<(f32, Vec<u32>)> {
    let far = |a: usize, b: usize| { let l = sub(places[a].0, places[b].0); dot(l, l).sqrt() };
    let key = |p: V| p.map(|v| (v / FURTHER).floor() as i32);
    let mut at: std::collections::HashMap<[i32; 3], Vec<u32>> = std::collections::HashMap::new();
    places.iter().enumerate().for_each(|(i, p)| at.entry(key(p.0)).or_default().push(i as u32));
    neighbours.iter().enumerate().map(|(i, near)| {
        let long = near.iter().map(|&k| far(i, k as usize)).sum::<f32>() / near.len().max(1) as f32;
        let fine = 1.0 - ease((long - FINE) / FINE);
        if near.is_empty() || fine <= 0.0 {
            return (0.0, Vec::new());
        }
        let [x, y, z] = key(places[i].0);
        let around = (-1..=1).flat_map(|a| (-1..=1).flat_map(move |b| (-1..=1).map(move |c| [x + a, y + b, z + c])));
        let all: Vec<u32> = around.filter_map(|k| at.get(&k)).flatten().copied().filter(|&k| far(i, k as usize) < FURTHER).collect();
        let step = all.len().div_ceil(FURTHER_MOST).max(1);
        (fine, all.into_iter().step_by(step).collect())
    }).collect()
}

fn face_normal([a, b, c]: [V; 3]) -> V {
    cross(sub(b, a), sub(c, a))
}

fn read_u32(at: usize, n: usize) -> Option<Vec<u32>> {
    let even = at & !7;
    let words = read_words(even, (n * 4 + (at - even)).div_ceil(8))?;
    Some(words.iter().flat_map(|w| [*w as u32, (*w >> 32) as u32]).skip((at - even) / 4).take(n).collect())
}

fn write_u32(at: usize, v: &[u32]) -> bool {
    // An odd one at an end goes with what is beside it.
    let even = at & !7;
    let count = v.len() + (at - even) / 4;
    let mut words = vec![0u64; count.div_ceil(2)];
    for end in [(at != even).then_some(0), (count % 2 == 1).then_some(count / 2)].into_iter().flatten() {
        let Some(w) = read_words(even + 8 * end, 1) else { return false };
        words[end] = w[0];
    }
    for (i, v) in v.iter().enumerate() {
        let i = i + (at - even) / 4;
        let shift = 32 * (i & 1);
        words[i / 2] = words[i / 2] & !(0xFFFF_FFFF << shift) | u64::from(*v) << shift;
    }
    write_words(even, &words)
}

/// Meshes of hers that these pieces lead to, other than the `known` ones.
pub fn levels(worn: &[Piece], known: &[usize]) -> Vec<Arc<Level>> {
    let mut out: Vec<Arc<Level>> = Vec::new();
    each_geometry(worn, |word, kind, model, geometry| {
        let points = pointer(geometry + 8).and_then(|b| pointer(b + 0x18)).unwrap_or(0);
        if !known.contains(&points) && !out.iter().any(|l| l.points == points) {
            out.extend(Level::read(word, (model, geometry), kind).map(Arc::new));
        }
    });
    out
}

/// Everything these pieces draw: the word that leads there, which word that is and the level of detail, model, geometry.
fn each_geometry(worn: &[Piece], mut take: impl FnMut(usize, (usize, usize), usize, usize)) {
    for piece in worn {
        for &w in &DRAWABLES {
            let word = piece[w] as usize;
            if !plain(word) {
                continue;
            }
            let found = geometries(word).or_else(|| (0..REACH).step_by(8).filter_map(|o| pointer(word + o)).find_map(geometries));
            for (level, model, geometry) in found.unwrap_or_default() {
                take(word, (w, level), model, geometry);
            }
        }
    }
}

/// Every geometry of the drawable at `at`, with its level of detail and its model.
fn geometries(at: usize) -> Option<Vec<(usize, usize, usize)>> {
    let mut out = Vec::new();
    for (level, o) in LEVELS.iter().enumerate() {
        let Some(list) = pointer(at + o) else { continue };
        let models = read_safe::<u16>(list + 8).filter(|&n| n > 0 && n <= 64)?;
        let first = pointer(list)?;
        for i in 0..usize::from(models) {
            let model = pointer(first + 8 * i)?;
            let (list, n) = (pointer(model + 8)?, read_safe::<u16>(model + 0x36).filter(|&n| n > 0 && n <= 256)?);
            for k in 0..usize::from(n) {
                out.push((level, model, pointer(list + 8 * k)?));
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

/// A mesh of hers in memory and what is in it.
struct Shown {
    level: Arc<Level>,
    cells: Arc<Vec<Cell>>,
    /// The same with what is worn over her top ([`Bends::over`]): her flesh does not go through that either.
    all: Arc<Vec<Cell>>,
    bends: Arc<Bends>,
    /// What it should show: the shape for this, or as made.
    aim: Option<Field>,
    sag: f32,
    now: Vec<V>,
    /// The same with what her soft tissue does, while it does something.
    soft: Option<Vec<V>>,
    /// How much deeper than that each place lies, under cloth. Empty: nowhere.
    tucks: Vec<f32>,
    /// The points as left in memory.
    left: Vec<u64>,
    /// What it should show is not worked out yet.
    due: bool,
    job: Option<Job>,
    told: Told,
    /// How her skin bends in what was written, and how often it was written: what lies on it follows.
    bent: Vec<Bent>,
    turn: u32,
}

/// One shape on the way to what a mesh should show.
struct Step {
    /// From 0 to 1: when it is to be seen.
    at: f32,
    way: Vec<V>,
    bent: Vec<Bent>,
    words: Words,
}

/// The shapes of one mesh while they are worked out and written.
struct Job {
    from: mpsc::Receiver<Step>,
    ready: VecDeque<Step>,
    /// All of them are here.
    all: bool,
    /// When the first one was there.
    started: Option<u64>,
    /// One of them was written.
    seen: bool,
}

impl Job {
    fn take(&mut self) {
        while !self.all && self.ready.len() < AHEAD {
            match self.from.try_recv() {
                Ok(step) => self.ready.push_back(step),
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => self.all = true,
            }
        }
    }

    /// The last shape that is to be seen by now. Those before it are dropped.
    fn next(&mut self, now: u64, at_once: bool) -> Option<&Step> {
        self.take();
        if self.started.is_none() && !self.ready.is_empty() {
            self.started = Some(now);
        }
        let started = self.started?;
        let gone = now.saturating_sub(started) as f32 / EASE_MS + 1.0 / STEPS as f32;
        let due = |s: &Step| at_once || s.at <= gone + 1e-3;
        while self.ready.get(1).is_some_and(due) {
            self.ready.pop_front();
            self.take();
        }
        self.ready.front().filter(|s| due(s))
    }
}

/// What is asked for, and what is made of it so that her breasts stay as large as they are. The finest mesh of hers tells
/// that for all of them, once, or they would not fit each other.
struct Asked {
    aim: Option<Field>,
    /// How much of [`super::sag`] her skin takes.
    sag: f32,
    finest: (Arc<Level>, Arc<Vec<Cell>>, Arc<Bends>),
    kept: OnceLock<Option<Field>>,
}

impl Asked {
    fn kept(&self) -> Option<&Field> {
        let (level, cells, bends) = &self.finest;
        self.kept.get_or_init(|| self.aim.map(|f| if cells.len() == level.places.len() { level.kept(&f, cells, bends) } else { f })).as_ref()
    }
}

/// On a thread of its own: the shapes that take a mesh from `now` to what `aim` makes of it, one after the other. Nothing
/// when it is there already.
fn work_out(level: &Level, (cells, bends): (&[Cell], &Bends), asked: &Asked, now: &[V], steps: u32, send: impl Fn(Step) -> bool) {
    let mut goal = match asked.kept() {
        Some(f) if cells.len() == level.places.len() => level.ways(f, cells, bends),
        _ => vec![[0.0; 3]; level.places.len()],
    };
    if asked.sag > 0.0 {
        for (way, place) in goal.iter_mut().zip(&level.places) {
            let down = super::sag::way(place.0);
            (0..3).for_each(|c| way[c] += down[c] * asked.sag);
        }
    }
    if !goal.iter().zip(now).any(|(a, b)| sub(*a, *b).iter().any(|d| d.abs() > 2e-5)) {
        return;
    }
    for k in 1..=steps {
        let at = k as f32 / steps as f32;
        let x = at * at * (3.0 - 2.0 * at);
        let way: Vec<V> = if k == steps { goal.clone() } else { now.iter().zip(&goal).map(|(a, b)| std::array::from_fn(|k| a[k] + (b[k] - a[k]) * x)).collect() };
        let bent = level.bent(&way);
        let words = level.shaped(&way, &bent);
        if !send(Step { at, way, bent, words }) {
            return;
        }
    }
}

/// Written, but the renderer has not been told; how often it was told again, and since when that counts.
#[derive(Default)]
struct Told {
    unseen: bool,
    times: usize,
    since: u64,
}

impl Told {
    fn again(&mut self, now: u64) {
        *self = Self { unseen: true, times: 0, since: now };
    }

    /// `there`: is the mesh worn and in its place?
    fn tell(&mut self, now: u64, there: impl FnOnce() -> bool, show: impl FnOnce() -> bool) {
        if self.since != 0 && AGAIN_MS.get(self.times).is_some_and(|t| now.saturating_sub(self.since) >= *t) {
            self.times += 1;
            self.unseen = there();
        }
        if self.unseen {
            self.unseen = !show();
        }
    }
}

impl Shown {
    fn aim(&mut self, field: Option<&Field>) {
        if self.aim.as_ref() != field {
            self.aim = field.copied();
            self.due = true;
        }
    }

    /// Something else lies over her: what it should show has to be worked out again.
    fn lies(&mut self, cells: Vec<Cell>, bends: Arc<Bends>) {
        if !Arc::ptr_eq(&self.bends, &bends) || *self.cells != cells {
            self.all = with_over(&cells, &bends);
            (self.cells, self.bends, self.due) = (Arc::new(cells), bends, true);
        }
    }

    /// Starts from what is in the mesh now, also when it was on the way to something else.
    fn start(&mut self, steps: u32, asked: Arc<Asked>) {
        let (send, from) = mpsc::sync_channel(AHEAD);
        let (level, cells, bends, now) = (self.level.clone(), self.cells.clone(), self.bends.clone(), self.now.clone());
        let job = move || work_out(&level, (&cells, &bends), &asked, &now, steps, |s| send.send(s).is_ok());
        let started = std::thread::Builder::new().name("vi_body her skin".into()).spawn(job).is_ok();
        // Without a thread it is tried again.
        self.due = !started;
        self.job = started.then_some(Job { from, ready: VecDeque::new(), all: false, started: None, seen: false });
    }
}

#[derive(Default)]
struct State {
    /// Whose outfit the skin follows: of her and her stand-in the one who changed last.
    /// How much of [`super::sag`] the skin of `ped` takes.
    sag: f32,
    ped: usize,
    worn: Vec<Piece>,
    shown: Vec<Shown>,
    /// What lies on her skin and goes with it.
    along: Vec<along::Rider>,
    /// The game's own points of each kind of mesh of hers, by the number of points: what a mesh holds that was just
    /// loaded.
    fresh: HashMap<usize, Vec<u64>>,
    renderer: Option<Renderer>,
    no_renderer: bool,
    next_renderer: u64,
    last_tick: u64,
    quiet_until: u64,
    next_write: u64,
    next_check: u64,
    told: bool,
    cost_us: f32,
    soft: Option<soft::Soft>,
    /// A top shaped her skin anew and that is not in her meshes yet: it goes in with the soft tissue on it.
    reshaped: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Points of her meshes that are already looked after.
pub fn known() -> Vec<Arc<Level>> {
    let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    guard.iter().flat_map(|s| &s.shown).map(|s| s.level.clone()).collect()
}

/// How far each place of her middle mesh is moved now.
pub fn way_now() -> Vec<V> {
    let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    guard.iter().flat_map(|s| &s.shown).find(|s| s.level.middle).map(|s| s.soft.as_ref().unwrap_or(&s.now).clone()).unwrap_or_default()
}

/// Pieces that lie on her skin and are already looked after.
pub fn known_along() -> Vec<Arc<Along>> {
    let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    guard.iter().flat_map(|s| &s.along).map(|r| r.mesh.clone()).collect()
}

/// The points of the small meshes this moves, for ogc-cloth: two writers of one mesh undo each other.
static MOVES: [AtomicUsize; 32] = [const { AtomicUsize::new(0) }; 32];

fn tell_moves(along: &[along::Rider]) {
    let all = along.iter().map(|r| r.mesh.points).chain(std::iter::repeat(0));
    MOVES.iter().zip(all).for_each(|(m, points)| m.store(points, Ordering::Relaxed));
}

/// Whether the mesh whose points are there is one that lies on her skin and goes along with it here.
pub fn moves(points: usize) -> bool {
    points != 0 && MOVES.iter().any(|m| m.load(Ordering::Relaxed) == points)
}

/// Script thread: an outfit was read. `found`: meshes of hers with what lies over each of their places. `along`: what lies
/// on them and is skin too.
pub fn wear(ped: usize, worn: &[Piece], found: Vec<OnHer>, along: &[Arc<Along>], field: Option<&Field>) {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() && found.is_empty() {
        return;
    }
    guard.get_or_insert_default().wear(ped, worn, found, along, field);
}

/// Script thread, each scan of the people around: the way the skin should go, `None` for none.
pub fn sag(ped: usize, amount: f32) {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = guard.as_mut().filter(|s| s.ped == ped && s.sag != amount) {
        s.sag = amount;
        s.shown.iter_mut().for_each(|m| (m.sag, m.due) = (amount, true));
    }
}

pub fn aim(ped: usize, field: Option<&Field>) {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = guard.as_mut().filter(|s| s.ped == ped) {
        s.shown.iter_mut().for_each(|m| m.aim(field));
    }
}

/// Whose outfit the skin follows now.
pub fn whose() -> Option<usize> {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|s| s.ped)
}

/// Script thread, every tick.
pub fn tick(now: u64) {
    let base = rva::base();
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = guard.as_mut().filter(|_| base != 0) {
        s.tick(now, base, switch_busy(base));
    }
}

impl State {
    fn wear(&mut self, ped: usize, worn: &[Piece], found: Vec<OnHer>, along: &[Arc<Along>], field: Option<&Field>) {
        (self.ped, self.worn) = (ped, worn.to_vec());
        for (level, cells, bends) in found {
            if let Some(s) = self.shown.iter_mut().find(|s| s.level.points == level.points) {
                s.lies(cells, bends);
                continue;
            }
            let fresh = self.fresh.entry(level.count).or_insert_with(|| level.own.clone());
            // A mesh that already holds a shape, not known any more: its own points can't be told from ours.
            if *fresh != level.own {
                tracing::warn!("vi_body [top press]: a body mesh of hers with {} points is not as it was made, it is left alone", level.count);
                continue;
            }
            tracing::info!(
                "vi_body [top press]: her own body mesh, {} points, {} places on the breasts{}",
                level.count,
                level.places.len(),
                if level.middle { ", the middle one" } else { "" },
            );
            let still = vec![[0.0; 3]; level.places.len()];
            let left = level.own.clone();
            self.shown.push(Shown {
                level, all: with_over(&cells, &bends), cells: Arc::new(cells), bends, aim: None, sag: self.sag, now: still, soft: None, tucks: Vec::new(), left, due: false, job: None, told: Told::default(), bent: Vec::new(), turn: 0,
            });
        }
        along.iter().for_each(|a| along::Rider::add(&mut self.along, a));
        tell_moves(&self.along);
        // How high the roll is, one of them tells for all.
        let all = self.shown.iter().any(|m| m.due);
        self.shown.iter_mut().for_each(|m| {
            m.aim(field);
            m.due |= all;
        });
    }

    fn tick(&mut self, now: u64, base: usize, busy: bool) {
        let gap = self.last_tick != 0 && now.saturating_sub(self.last_tick) > 1_000;
        self.last_tick = now;
        if busy || gap {
            self.quiet_until = now + QUIET_MS;
        }
        if now < self.quiet_until || self.shown.is_empty() || !self.find_renderer(now, base) {
            return;
        }
        if now >= self.next_check {
            self.next_check = now + CHECK_MS;
            self.check();
        }
        self.soft(now, base);
        if self.soft.is_none() {
            self.along.iter_mut().for_each(along::Rider::lets_go);
        }
        let Some(renderer) = self.renderer.filter(|_| now >= self.next_write) else { return };
        let start = std::time::Instant::now();
        let (mut wrote, mut done) = (false, true);
        let worn = |m: &Shown| m.level.is_worn(&self.worn);
        let finest = self.shown.iter().filter(|m| worn(m)).max_by_key(|m| m.level.places.len()).filter(|_| self.shown.iter().any(|m| m.due && worn(m)));
        let finest = finest.map(|m| (m.level.clone(), m.cells.clone(), m.bends.clone()));
        let mut asked: Option<Arc<Asked>> = None;
        for m in &mut self.shown {
            let worn = (m.due || m.job.is_some()) && m.level.is_worn(&self.worn);
            if !worn && m.job.take().is_some() {
                // Nobody sees it: it waits until it is worn again.
                m.due = true;
            }
            if worn {
                let at_once = crate::jiggle::at_once();
                // While a slider is dragged each job still gets its first shape in, or her skin would stand still.
                if m.due && m.job.as_ref().is_none_or(|j| j.seen) {
                    let finest = finest.clone().unwrap_or_else(|| (m.level.clone(), m.cells.clone(), m.bends.clone()));
                    let asked = asked.get_or_insert_with(|| Arc::new(Asked { aim: m.aim, sag: m.sag, finest, kept: OnceLock::new() }));
                    m.start(if at_once { 1 } else { STEPS }, asked.clone());
                }
                done = false;
                let Some(job) = &mut m.job else { continue };
                if job.next(now, at_once).is_some() {
                    if !m.level.there() || m.level.in_memory().as_ref() != Some(&m.left) {
                        self.next_check = 0;
                        continue;
                    }
                    let Some(step) = job.ready.pop_front() else { continue };
                    job.seen = true;
                    // With soft tissue on her the shape goes in together with it, or that would be gone for a moment.
                    let with_soft = self.soft.as_ref().is_some_and(|s| s.has(&m.level));
                    if m.level.middle && with_soft && soft::told_there(&m.cells) {
                        // Said together with her moving skin, when that is written.
                        crate::hand_contact::top_ways(&m.level.places, &step.way);
                    } else if m.level.middle {
                        publish(self.ped, &m.level, &step.way, if with_soft { &m.tucks } else { &[] }, || with_soft || m.level.write(&step.words));
                    } else if !with_soft {
                        m.level.write(&step.words);
                    }
                    if with_soft {
                        (m.now, self.reshaped) = (step.way, true);
                        job.take();
                        if job.all && job.ready.is_empty() {
                            m.job = None;
                        }
                        continue;
                    }
                    m.tucks.clear();
                    (m.now, m.soft, m.bent, m.left, m.turn) = (step.way, None, step.bent, step.words.points, m.turn.wrapping_add(1));
                    m.told.again(now);
                    wrote = true;
                }
                job.take();
                if job.all && job.ready.is_empty() {
                    m.job = None;
                }
            }
            m.told.tell(now, || m.level.is_worn(&self.worn) && m.level.there(), || face_mesh::show(renderer, base, m.level.points, m.level.len));
        }
        // What lies on her skin is written in the same moment, or it would be off it for a frame.
        for r in &mut self.along {
            wrote |= r.follow(&self.shown, &self.worn, now);
            let mesh = &r.mesh;
            r.told.tell(now, || mesh.is_worn(&self.worn), || face_mesh::show(renderer, base, mesh.points, mesh.len));
        }
        if wrote {
            self.next_write = now + WRITE_MS;
            self.cost_us = self.cost_us.max(start.elapsed().as_secs_f32() * 1e6);
            self.told = false;
        } else if done && !std::mem::replace(&mut self.told, true) {
            let most = |f: fn(f32, f32) -> f32| {
                self.shown.iter().flat_map(|m| m.now.iter().zip(&m.level.places)).fold(0.0, |a, (w, p)| f(a, dot(*w, p.1))) * 1e3
            };
            tracing::info!(
                "vi_body [top press]: {} meshes of her own body reshaped, {:.1} mm in to {:.1} mm out in the mesh, at most {:.0} us at once",
                self.shown.len(),
                -most(f32::min),
                most(f32::max),
                std::mem::take(&mut self.cost_us),
            );
        }
    }

    fn find_renderer(&mut self, now: u64, base: usize) -> bool {
        if self.renderer.is_none() && !self.no_renderer && now >= self.next_renderer {
            self.next_renderer = now + RETRY_MS;
            match face_mesh::find_renderer(base) {
                Ok(found) => self.renderer = found,
                Err(why) => {
                    tracing::warn!("vi_body [top press]: her skin stays as it is with this runner: {why}");
                    self.no_renderer = true;
                }
            }
        }
        self.renderer.is_some()
    }

    /// Meshes that are gone are forgotten; one that was loaded again gets its shape again. One she does not wear now
    /// stays known, for it can come back with our shape in it.
    fn check(&mut self) {
        self.along.retain_mut(along::Rider::check);
        tell_moves(&self.along);
        let fresh = &self.fresh;
        self.shown.retain_mut(|m| {
            if !m.level.there() {
                if m.level.middle {
                    withdraw(m.level.points);
                }
                return false;
            }
            let Some(words) = m.level.in_memory() else { return false };
            if words == m.left {
                return true;
            }
            if fresh.get(&m.level.count) == Some(&words) {
                if m.level.middle {
                    withdraw(m.level.points);
                }
                m.tucks.clear();
                (m.now, m.soft, m.left, m.job) = (vec![[0.0; 3]; m.level.places.len()], None, words, None);
                m.due = m.aim.is_some();
                return true;
            }
            tracing::warn!("vi_body [top press]: something else changed a body mesh of hers, it is left alone");
            if m.level.middle {
                withdraw(m.level.points);
            }
            false
        });
    }
}

/// What ogc-cloth reads: the hand-over notes.
#[repr(C)]
pub struct TopPress {
    size: u32,
    turn: AtomicU32,
    person: AtomicUsize,
    points: AtomicUsize,
    count: AtomicU32,
    used: AtomicU32,
    by: AtomicUsize,
    /// As many ways as in `by`, or null: how much deeper than that each of these points lies in the mesh, out of the way of the
    /// cloth over it (`soft::tuck`).
    tucked: AtomicUsize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Pressed {
    point: u32,
    way: V,
}

static BLOCK: TopPress = TopPress {
    size: size_of::<TopPress>() as u32,
    turn: AtomicU32::new(0),
    person: AtomicUsize::new(0),
    points: AtomicUsize::new(0),
    count: AtomicU32::new(0),
    used: AtomicU32::new(0),
    by: AtomicUsize::new(0),
    tucked: AtomicUsize::new(0),
};

/// Null until her own body was found once.
pub fn block() -> *const TopPress {
    if BLOCK.by.load(Ordering::Acquire) == 0 { std::ptr::null() } else { &BLOCK }
}

/// Runs `change` with the block marked as being written.
fn turn(change: impl FnOnce()) {
    let odd = BLOCK.turn.load(Ordering::Relaxed) | 1;
    BLOCK.turn.store(odd, Ordering::Relaxed);
    fence(Ordering::SeqCst);
    change();
    BLOCK.turn.store(odd.wrapping_add(1), Ordering::Release);
}

/// As [`tell`], for a shape that stays.
fn publish(person: usize, level: &Level, way: &[V], tucks: &[f32], write: impl FnOnce() -> bool) {
    tell(person, level, way, tucks, write);
    crate::hand_contact::top_ways(&level.places, way);
}

/// Writes the mesh and says what is in it, as one step for a reader. `tucks`: how much deeper it lies there than `way`, if at
/// all. `false`: it could not be written.
fn tell(person: usize, level: &Level, way: &[V], tucks: &[f32], write: impl FnOnce() -> bool) -> bool {
    static LIST: OnceLock<usize> = OnceLock::new();
    let list = *LIST.get_or_init(|| Box::leak(vec![Pressed::default(); MOST].into_boxed_slice()).as_mut_ptr() as usize);
    static DEEPER: OnceLock<usize> = OnceLock::new();
    let deeper = *DEEPER.get_or_init(|| Box::leak(vec![[0.0f32; 3]; MOST].into_boxed_slice()).as_mut_ptr() as usize);
    let mut wrote = false;
    turn(|| {
        wrote = write();
        let mut used = 0;
        for (i, (spots, w)) in level.spots.iter().zip(way).enumerate() {
            let tuck = tucks.get(i).copied().unwrap_or(0.0);
            if *w == [0.0; 3] && tuck == 0.0 {
                continue;
            }
            for s in spots {
                let p = Pressed { point: (level.first + *s as usize) as u32, way: *w };
                unsafe {
                    (list as *mut Pressed).add(used).write_volatile(p);
                    (deeper as *mut V).add(used).write_volatile(level.places[i].1.map(|v| -v * tuck));
                }
                used += 1;
            }
        }
        BLOCK.person.store(if used > 0 { person } else { 0 }, Ordering::Relaxed);
        BLOCK.points.store(level.points, Ordering::Relaxed);
        BLOCK.count.store(level.count as u32, Ordering::Relaxed);
        BLOCK.used.store(used as u32, Ordering::Relaxed);
        BLOCK.tucked.store(if tucks.is_empty() { 0 } else { deeper }, Ordering::Relaxed);
        BLOCK.by.store(list, Ordering::Release);
    });
    wrote
}

/// The mesh at `points` holds nothing of ours any more.
fn withdraw(points: usize) {
    if BLOCK.points.load(Ordering::Relaxed) == points {
        turn(|| {
            BLOCK.person.store(0, Ordering::Relaxed);
            BLOCK.used.store(0, Ordering::Relaxed);
        });
        crate::hand_contact::top_ways(&[], &[]);
    }
}

#[cfg(test)]
mod tests {
    use super::super::shape::Mesh;
    use super::*;

    const VIRTUAL: u64 = 0x5000_0000;
    const PHYSICAL: u64 = 0x6000_0000;

    /// A model file as the game has it in memory: its two blocks, with the pointers turned into real ones. Never freed.
    fn load(raw: &[u8]) -> usize {
        let size = (u32::from_le_bytes(raw[8..12].try_into().unwrap()) & 0x7FFF_FFF0) as usize;
        let data = &raw[16..];
        let mut words: Vec<u64> = data.chunks(8).map(|c| {
            let mut b = [0u8; 8];
            b[..c.len()].copy_from_slice(c);
            u64::from_le_bytes(b)
        }).collect();
        let base = words.as_ptr() as u64;
        for w in &mut words[..size / 8] {
            if (VIRTUAL..VIRTUAL + size as u64).contains(w) {
                *w += base - VIRTUAL;
            } else if (PHYSICAL..PHYSICAL + (data.len() - size) as u64).contains(w) {
                *w += base + size as u64 - PHYSICAL;
            }
        }
        let at = Box::leak(words.into_boxed_slice()).as_ptr() as usize;
        (at..at + size).step_by(16).find(|&o| pointer(o + LEVELS[0]).is_some() && geometries(o).is_some()).expect("a drawable")
    }

    /// Her bones as made and in a pose, from a file of tools/posebin.py.
    fn pose(file: &str) -> (super::super::sits::Rest, super::super::sits::Now) {
        use super::super::sits::{Now, Place, Rest};
        let (mut rest, mut now) = (Rest::default(), Now::default());
        for b in std::fs::read(file).unwrap().chunks_exact(100) {
            let v: Vec<f32> = b[4..].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
            let place = |o: usize| Place(std::array::from_fn(|c| std::array::from_fn(|k| v[o + 3 * c + k])));
            let tag = u32::from_le_bytes(b[..4].try_into().unwrap());
            if v[0].is_finite() { rest.0.insert(tag, place(0)); }
            now.0.insert(tag, place(12));
        }
        (rest, now)
    }

    /// With TOP_PRESS_POSE (her bones as made and in a pose, tools/posebin.py), TOP_PRESS_RAW (garments as the game has
    /// them: `file;size word`, one a line) and TOP_PRESS_SITS (the same worked out by tools/pull.py on her finest mesh): both
    /// must agree, but for what the coarser mesh here leaves out.
    #[test]
    fn clothes_sit_where_the_pose_puts_them() {
        use super::super::sits::{self, Skin, Ways};
        let var = |n: &str| std::env::var(n).ok();
        let (Some(dir), Some(pose), Some(raw), Some(sat)) = (var("TOP_PRESS_BODY"), var("TOP_PRESS_POSE"), var("TOP_PRESS_RAW"), var("TOP_PRESS_SITS")) else { return };
        let (rest, now) = self::pose(&pose);
        let own = piece([0, 1, 2].map(|f| load(&std::fs::read(format!("{dir}/{}", FILES[f])).unwrap())));
        let levels = levels(&[own], &[]);
        let level = levels.iter().find(|l| l.middle).unwrap();
        let skin = Skin::new(level, &Ways::new(&now, &rest, &[])).unwrap();
        let mut wrong = 0;
        for line in std::fs::read_to_string(raw).unwrap().lines() {
            let file = line.split_once(';').unwrap().0;
            let name = file.rsplit('/').next().unwrap().trim_end_matches(".zdd");
            let (made, at) = super::super::mesh_of(&self::raw(line)).unwrap();
            // TOP_PRESS_FIT: another size, only to be written out.
            let size = var("TOP_PRESS_FIT").and_then(|s| s.parse().ok()).unwrap_or(1.0f32);
            let start = std::time::Instant::now();
            let made = made.sized(size);
            let ours = sits::sits(&made, &Ways::new(&now, &rest, &sits::brought(at)), &skin).expect(name);
            let took = start.elapsed().as_secs_f32() * 1e3;
            // TOP_PRESS_LIFTED: folder of the points as ogc-cloth has them (tools/og.sh), written out as they sit on her.
            if let Some(dir) = var("TOP_PRESS_LIFTED") {
                let Ok(b) = std::fs::read(format!("{dir}/{name}")) else { continue };
                let points = b.chunks_exact(12).map(|p| std::array::from_fn(|k| f32::from_le_bytes(p[4 * k..4 * k + 4].try_into().unwrap()))).collect::<Vec<V>>();
                assert_eq!(points.len(), made.points.len(), "{name}");
                // TOP_PRESS_PRESSED: folder of what a top does to her skin (TOP_PRESS_OUT of the test below), in the finest mesh.
                let fine: Vec<(V, V)> = std::fs::read_to_string(format!("{}/{name}.txt", var("TOP_PRESS_PRESSED").unwrap())).unwrap().lines().filter(|l| !l.starts_with('f')).map(|l| {
                    let v: Vec<f32> = l.split(' ').map(|v| v.parse().unwrap()).collect();
                    ([v[0], v[1], v[2]], [v[6], v[7], v[8]])
                }).collect();
                let off = |a: V, b: V| { let d = sub(a, b); dot(d, d) };
                let way: Vec<V> = level.places.iter().map(|(p, _)| fine.iter().min_by(|a, b| off(a.0, *p).total_cmp(&off(b.0, *p))).unwrap().1).collect();
                let pressed = Skin::new(level, &Ways::new(&now, &rest, &[])).unwrap().pressed(level, &way);
                let sat = sits::sits(&Mesh { lifted: points, ..made.clone() }, &Ways::new(&now, &rest, &sits::brought(at)), &pressed).expect(name).lifted;
                std::fs::write(format!("{}/{name}", var("TOP_PRESS_OUT").unwrap()), sat.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
                continue;
            }
            let theirs = garment(&std::fs::read(format!("{sat}/{name}")).unwrap());
            assert_eq!(ours.points.len(), theirs.points.len(), "{name}");
            if let Some(to) = var("TOP_PRESS_OUT") {
                let words = [ours.points.len() as u32, ours.faces.len() as u32].into_iter()
                    .chain(ours.points.iter().flatten().map(|v| v.to_bits())).chain(ours.faces.iter().flatten().copied());
                std::fs::write(format!("{to}/{name}"), words.flat_map(u32::to_le_bytes).collect::<Vec<u8>>()).unwrap();
            }
            let mut off: Vec<f32> = (0..ours.points.len()).filter(|&i| ours.points[i] != made.points[i] && (0.2..0.4).contains(&made.points[i][2]) && made.points[i][1] < -0.03 && made.points[i][0].abs() < 0.15)
                .map(|i| { let d = sub(ours.points[i], theirs.points[i]); dot(d, d).sqrt() * 1e3 }).collect();
            off.sort_by(f32::total_cmp);
            let at = |q: f32| off.get((off.len() as f32 * q) as usize).copied().unwrap_or(0.0);
            println!("SITS {name}: {} points, off by {:.1} mm, 90 % {:.1}, 98 % {:.1}, {took:.0} ms", off.len(), at(0.5), at(0.9), at(0.98));
            wrong += usize::from(size == 1.0 && (at(0.5) > 5.0 || at(0.9) > 17.0));
        }
        assert_eq!(wrong, 0);
    }

    /// How far a cloud of points was pressed and drawn out as a whole, least first: 1 is as it was.
    fn stretched(points: &[(V, V)]) -> [f32; 3] {
        let n = points.len() as f32;
        let mean = points.iter().fold(([0.0; 3], [0.0; 3]), |a, p| (std::array::from_fn(|k| a.0[k] + p.0[k] / n), std::array::from_fn(|k| a.1[k] + p.1[k] / n)));
        let (mut xx, mut yx) = ([[0.0f32; 3]; 3], [[0.0f32; 3]; 3]);
        for (x, y) in points {
            let (x, y) = (sub(*x, mean.0), sub(*y, mean.1));
            for (r, c) in (0..9).map(|k| (k / 3, k % 3)) { xx[r][c] += x[r] * x[c]; yx[r][c] += y[r] * x[c]; }
        }
        let [a, b, c] = xx;
        let whole = dot(a, cross(b, c));
        let back = [cross(b, c), cross(c, a), cross(a, b)].map(|v| v.map(|v| v / whole));
        let f: [V; 3] = std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| yx[r][k] * back[k][c]).sum()));
        let mut m: [V; 3] = std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| f[k][r] * f[k][c]).sum()));
        for (p, q) in (0..30).map(|k| [(0, 1), (0, 2), (1, 2)][k % 3]) {
            let (s, c) = (0.5 * (2.0 * m[p][q]).atan2(m[p][p] - m[q][q])).sin_cos();
            for r in &mut m { let (a, b) = (r[p], r[q]); (r[p], r[q]) = (c * a + s * b, c * b - s * a); }
            for k in 0..3 { let (a, b) = (m[p][k], m[q][k]); (m[p][k], m[q][k]) = (c * a + s * b, c * b - s * a); }
        }
        let mut of = [m[0][0], m[1][1], m[2][2]].map(|v| v.max(0.0).sqrt());
        of.sort_unstable_by(f32::total_cmp);
        of
    }

    /// With TOP_PRESS_BODY, TOP_PRESS_POSE and TOP_PRESS_STUCK (pasties as the game has them: `file;size word`, the middle, near and
    /// far file of each in a row): they lie on her as made in her pose, while her breasts swing, under a finger and, with
    /// TOP_PRESS_POSES, in crossed arms. No garment of TOP_PRESS_TOPS_RAW (the same, one file each) is taken for one.
    #[test]
    fn what_is_stuck_on_her_stays_on_her_moving_skin() {
        use super::super::sits::{self, Now, Place, Rest};
        use crate::hand_contact::{PER_SIDE, PER_SIDE_PIECES, PIECES};
        use crate::rva::Vec3;
        let var = |n: &str| std::env::var(n).ok();
        let (Some(dir), Some(file), Some(list)) = (var("TOP_PRESS_BODY"), var("TOP_PRESS_POSE"), var("TOP_PRESS_STUCK")) else { return };
        let (rest, now) = pose(&file);
        let own = piece([0, 1, 2].map(|f| load(&std::fs::read(format!("{dir}/{}", FILES[f])).unwrap())));
        let levels = levels(&[own], &[]);
        let near = levels.iter().max_by_key(|l| l.places.len()).unwrap().clone();
        for line in var("TOP_PRESS_TOPS_RAW").map(|f| std::fs::read_to_string(f).unwrap()).unwrap_or_default().lines() {
            let at = DRAWABLES.iter().map(|&w| raw(line)[w] as usize).find(|w| *w != 0).unwrap();
            assert_eq!(is_stuck(&piece([at, 0, 0]), &levels), line.contains("tapepasties"), "{line}");
        }
        let stand = |now: &Now, rest: &Rest, names: &[u32]| -> Vec<Place> {
            let one = |n: &u32| Some(now.0.get(n)?.after(&rest.0.get(n)?.inverse()?));
            let ribs = one(&crate::bones::joaat32("SKEL_Spine3")).unwrap();
            names.iter().map(|n| one(n).unwrap_or(ribs)).collect()
        };
        let posed = |now: &Now, holds: &[sits::Hold], at: &[V]| -> Vec<V> {
            let names: Vec<u32> = holds.iter().flatten().filter(|h| h.1 > 0.0).map(|h| h.0).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
            let bones = stand(now, &rest, &names);
            holds.iter().zip(at).map(|(h, p)| {
                let mut b = Place([[0.0; 3]; 4]);
                h.iter().filter(|h| h.1 > 0.0).for_each(|h| b.add(&bones[names.binary_search(&h.0).unwrap()], h.1));
                b.point(*p)
            }).collect()
        };
        // How far her skin comes through the piece at most, and how far the piece is off her skin: at half and at 98 of 100 of
        // its points, and at most (mm).
        let fits = |piece: &[V], faces: &[[u32; 3]], skin: &[V], level: &Level| -> [f32; 4] {
            let mut out = vec![[0.0f32; 3]; skin.len()];
            for f in level.faces.iter().filter(|f| f.iter().all(|i| (*i as usize) < skin.len())) {
                let n = face_normal(f.map(|i| skin[i as usize]));
                f.iter().for_each(|&i| (0..3).for_each(|k| out[i as usize][k] += n[k]));
            }
            let mut through = -9.0f32;
            for (p, n) in skin.iter().zip(&out) {
                let n = unit(*n);
                let over = faces.iter().filter_map(|f| {
                    let c = f.map(|i| piece[i as usize]);
                    if (0..3).any(|k| p[k] < c[0][k].min(c[1][k]).min(c[2][k]) - 0.02 || p[k] > c[0][k].max(c[1][k]).max(c[2][k]) + 0.02) { return None; }
                    let face = unit(face_normal(c));
                    let far = dot(sub(c[0], *p), face) / Some(dot(face, n)).filter(|s| *s > 0.3)?;
                    let hit: V = std::array::from_fn(|k| p[k] + n[k] * far);
                    let s = along::closest(c, hit);
                    let off = sub(hit, std::array::from_fn(|k| (0..3).map(|i| c[i][k] * s[i]).sum()));
                    (far.abs() < 0.02 && dot(off, off) < 1e-10).then_some(far)
                }).max_by(f32::total_cmp);
                through = through.max(over.map_or(-9.0, |far| -far * 1e3));
            }
            let mut off: Vec<f32> = piece.iter().map(|p| level.faces.iter().filter(|f| f.iter().all(|i| (*i as usize) < skin.len())).map(|f| {
                let c = f.map(|i| skin[i as usize]);
                let s = along::closest(c, *p);
                let d = sub(*p, std::array::from_fn(|k| (0..3).map(|i| c[i][k] * s[i]).sum()));
                dot(d, d).sqrt() * 1e3
            }).fold(f32::MAX, f32::min)).collect();
            off.sort_by(f32::total_cmp);
            [through, off[off.len() / 2], off[(off.len() - 1) * 98 / 100], off[off.len() - 1]]
        };
        let nipples = var("TOP_PRESS_ALONG").map(|f| blocks(&std::fs::read(f).unwrap()));
        let lines = std::fs::read_to_string(list).unwrap();
        for three in lines.lines().collect::<Vec<_>>().chunks_exact(3) {
            let name = three[0].split_once(';').unwrap().0.rsplit('/').next().unwrap().trim_end_matches(".zdd").to_string();
            let of = |l: &str| DRAWABLES.iter().map(|&w| raw(l)[w] as usize).find(|w| *w != 0).unwrap();
            let p = piece([of(three[0]), of(three[1]), of(three[2])]);
            assert!(is_stuck(&p, &levels), "{name}");
            let start = std::time::Instant::now();
            let all = along(&p, &levels, &[], true);
            println!("STUCK {name}: {} meshes, read in {:.0} ms", all.len(), start.elapsed().as_secs_f32() * 1e3);
            assert!(all.len() >= 3 && all.iter().all(|a| a.stuck.is_some()));
            let hangs = |a: &Along| {
                let mut at = None;
                each_geometry(&[p], |_, _, model, geometry| if at.is_none() && pointer(pointer(geometry + 8).unwrap() + 0x18) == Some(a.points) {
                    let mut mesh = shape::Mesh::default();
                    super::super::geometry(geometry, None, &mut mesh).unwrap();
                    at = Some((sits::holds(geometry, &sits::names(model).unwrap(), mesh.points.len()).unwrap(), mesh));
                });
                at.unwrap()
            };
            let on_skin = {
                let mut both: Vec<_> = nipples.iter().flat_map(|n| along(n, &levels, &[], false)).collect();
                let skins = both.len();
                both.extend(all.iter().cloned());
                press_under(&mut both, &levels);
                both.truncate(skins);
                both.into_iter().find(|a| a.lies_on(&near))
            };
            // Every level of detail as she stands.
            for a in &all {
                let level = levels.iter().find(|l| a.lies_on(l)).unwrap();
                let (holds, mesh) = hangs(a);
                let stuck = a.stuck.as_ref().unwrap();
                let still = vec![[0.0; 3]; level.places.len()];
                let made: Vec<V> = level.places.iter().map(|p| p.0).collect();
                let skin = posed(&now, level.holds.as_ref().unwrap(), &made);
                let mut way = still.clone();
                let words = stuck::sit(&[&(a.clone(), stand(&now, &rest, &stuck.bones))], &mut way, &[]).remove(0).1;
                let skin_now = posed(&now, level.holds.as_ref().unwrap(), &made.iter().zip(&way).map(|(p, w)| std::array::from_fn(|k| p[k] + w[k])).collect::<Vec<V>>());
                let (was, is) = (fits(&posed(&now, &holds, &mesh.points), &mesh.faces, &skin, level), fits(&posed(&now, &holds, &along::tests::places(&words.points)), &mesh.faces, &skin_now, level));
                println!("STUCK   {:?} {} points: as made {:.1?}, before {was:.1?}, now {is:.1?}", level.kind, mesh.points.len(), fits(&mesh.points, &mesh.faces, &made, level));
                assert!(is[0] < 0.1, "{name}: her skin comes through by {:.1} mm", is[0]);
            }
            let a = all.iter().find(|a| a.lies_on(&near)).unwrap();
            let (holds, mesh) = hangs(a);
            let fine: Vec<_> = levels.iter().filter(|l| l.places.len() > 500).cloned().collect();
            let mut t = soft::Trial::new(&fine, Vec::new());
            let middle = a.on.len() / 2;
            let clip: Option<Vec<Vec<V>>> = var("TOP_PRESS_POSES").map(|d| {
                let spine = now.0[&crate::bones::joaat32("SKEL_Spine4")];
                let read = |name: &str| -> Vec<Vec<V>> {
                    let v: Vec<f32> = std::fs::read(format!("{d}/{name}.hands")).unwrap()[8..].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
                    v.chunks_exact(2 * PER_SIDE * 3).map(|f| f.chunks_exact(3).map(|p| spine.point([p[0], p[1], p[2]])).collect()).collect()
                };
                // From hanging arms into the pose over a quarter of a second.
                let hangs = read("aback")[0].clone();
                read("armscrossed").into_iter().enumerate().map(|(f, at)| hangs.iter().zip(at).map(|(a, b)| { let p: V = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * (f as f32 / 8.0).min(1.0)); p }).collect()).collect()
            });
            let (mut slowest, mut nipple) = (0.0f32, [-9.0f32; 2]); 
            let (mut nip_off, mut pressed, mut mean) = ([0.0f32; 4], 0.0f32, (0.0f32, 0.0f32));
            let made = fits(&mesh.points, &mesh.faces, &near.places.iter().map(|p| p.0).collect::<Vec<V>>(), &near);
            for (what, frames) in [("still", 5), ("swinging", 60), ("a finger on it", 40), ("arms crossed", if clip.is_some() { 60 } else { 0 })] {
                // While the arms go into the pose a frame or two may show some of her skin, as ever.
                let (mut worst, mut coming) = ([-9.0f32; 4], -9.0f32);
                let mut goes = 0.0f32;
                for f in 0..frames {
                    let mut now = now.clone();
                    if what == "swinging" {
                        for tag in soft::SWINGING.map(crate::bones::joaat32) {
                            now.0.get_mut(&tag).unwrap().0[3][2] += 0.03 * (f as f32 / 30.0 * 2.2 * std::f32::consts::TAU).sin();
                        }
                    }
                    let bones = t.bones(&rest, &now);
                    let mut hands = vec![None; 2 * PER_SIDE_PIECES];
                    if what == "a finger on it" {
                        let (x, n, ..) = t.at(a.on[middle].face[0] as usize);
                        let far = 0.03 - 0.045 * (f as f32 / 12.0).min(1.0) + 0.009;
                        let at = |by: f32| -> V { std::array::from_fn(|k| x[k] - t.at(a.on[middle].face[0] as usize).3[k] + n[k] * (far + by)) };
                        hands[0] = Some(([at(0.0), at(0.05)], 0.009));
                    }
                    if let Some(clip) = clip.as_ref().filter(|_| what == "arms crossed") {
                        let at = &clip[f.min(clip.len() - 1)];
                        for side in 0..2 {
                            let mine: [Option<Vec3>; PER_SIDE] = std::array::from_fn(|k| { let p = at[side * PER_SIDE + k]; Some(Vec3::new(p[0], p[1], p[2])) });
                            for (k, p) in PIECES.iter().enumerate() {
                                let (a, b) = (p.a.at(&mine).unwrap(), p.b.at(&mine).unwrap());
                                hands[side * PER_SIDE_PIECES + k] = Some(([[a.x, a.y, a.z], [b.x, b.y, b.z]], p.r));
                            }
                        }
                    }
                    let (_, _, mut way) = t.frame(&bones, hands);
                    let bent = near.bent(&way);
                    let start = std::time::Instant::now();
                    let on_her: Vec<_> = std::iter::once(a).chain(on_skin.iter().filter(|n| n.stuck.is_some())).map(|a| (a.clone(), stand(&now, &rest, &a.stuck.as_ref().unwrap().bones))).collect();
                    let raw = way.clone();
                    let mut sat = stuck::sit(&on_her.iter().collect::<Vec<_>>(), &mut way, &bent);
                    pressed = raw.iter().zip(&way).map(|(a, b)| { let d = sub(*a, *b); dot(d, d).sqrt() * 1e3 }).fold(pressed, f32::max);
                    let words = sat.remove(0).1;
                    { let us = start.elapsed().as_secs_f32() * 1e6; slowest = slowest.max(us); mean = (mean.0 + us, mean.1 + 1.0); }
                    if f % 5 != 4 && !(what == "arms crossed" && f < 30) { continue; }
                    let moved: Vec<V> = near.places.iter().zip(&way).map(|(p, w)| std::array::from_fn(|k| p.0[k] + w[k])).collect();
                    let skin = posed(&now, near.holds.as_ref().unwrap(), &moved);
                    let shown = posed(&now, &holds, &along::tests::places(&words.points));
                    let is = fits(&shown, &mesh.faces, &skin, &near);
                    goes = way.iter().map(|w| dot(*w, *w).sqrt() * 1e3).fold(goes, f32::max);
                    (1..4).for_each(|k| worst[k] = worst[k].max(is[k]));
                    if what == "arms crossed" && f < 14 { coming = coming.max(is[0]); } else { worst[0] = worst[0].max(is[0]); }
                    if let Some(n) = &on_skin {
                        let nip_words = match sat.pop() { Some(s) => s.1, None => n.shaped(&way, &bent) };
                        let (holds, made) = nipples.map(|p| { let mut at = None; each_geometry(&[p], |_, _, model, g| if pointer(pointer(g + 8).unwrap() + 0x18) == Some(n.points) { let mut m = shape::Mesh::default(); super::super::geometry(g, None, &mut m).unwrap(); at = Some((sits::holds(g, &sits::names(model).unwrap(), m.points.len()).unwrap(), m.points)) }); at.unwrap() }).unwrap();
                        let over = |n: &[V], piece: &[V]| n.iter().filter_map(|p| mesh.faces.iter().filter_map(|f| {
                            let c = f.map(|i| piece[i as usize]);
                            let (s, face) = (along::closest(c, *p), unit(face_normal(c)));
                            let off = sub(*p, std::array::from_fn(|k| (0..3).map(|i| c[i][k] * s[i]).sum()));
                            let (up, all) = (dot(off, face), dot(off, off));
                            (all < 2.5e-4 && all - up * up < 1e-9).then_some(up * 1e3)
                        }).min_by(|a, b| a.abs().total_cmp(&b.abs()))).fold(-9.0f32, f32::max);
                        let np = posed(&now, &holds, &along::tests::places(&nip_words.points));
                        let q = fits(&np, &[], &skin, &near); (0..4).for_each(|k| nip_off[k] = nip_off[k].max(q[k]));
                        nipple[0] = over(&made, &mesh.points);
                        nipple[1] = nipple[1].max(over(&posed(&now, &holds, &along::tests::places(&nip_words.points)), &shown));
                    }
                }
                if frames > 0 {
                    println!("STUCK   {what}: skin through {:.1}, off it half {:.1} 98 % {:.1} most {:.1} mm, her skin goes up to {goes:.0} mm and is held under by up to {pressed:.1}, nipples off {nip_off:.1?} over it made {:.1} now {:.1}", worst[0], worst[1], worst[2], worst[3], nipple[0], nipple[1]); nip_off = [0.0; 4]; nipple[1] = -9.0; pressed = 0.0;
                    assert!(worst[0] < if what == "arms crossed" { 1.0 } else { 0.1 }, "{name}, {what}: her skin comes through by {:.1} mm", worst[0]);
                    assert!(coming < 20.0, "{name}, {what}: her skin comes through by {coming:.1} mm on the way");
                    assert!(worst[2] < made[2] + 2.0 && worst[3] < made[3] + 1.0, "{name}, {what}: {:.1} mm off her skin", worst[3]);
                }
            }
            let stood: Vec<_> = all.iter().filter(|a| fine.iter().any(|l| a.lies_on(l))).map(|a| (a.clone(), stand(&now, &rest, &a.stuck.as_ref().unwrap().bones))).collect();
            let rests = soft::Trial::at_rest(&fine, &t.bones(&rest, &now), &stood);
            println!("STUCK   at rest: {rests:.4?}");
            assert_eq!(rests.iter().map(|r| r.0).collect::<Vec<_>>(), [stood.len(), stood.len(), 0, 0]);
            assert!(rests[0].1 == fine.len() && rests[1].1 == 0 && (rests[2].1 > 0) == (rests[0].2 > 0.0) && rests[2].2 == 0.0 && rests[3].1 == 0, "her skin is shown when it changes, and as it was after");
            println!("STUCK   nipples over it: as made {:.1}, now {:.1} mm; {:.0} us, {slowest:.0} at most", nipple[0], nipple[1], mean.0 / mean.1);
        }
    }

    #[test]
    fn tight_small_and_heavy_tops_hold_more() {
        use shape::{heavy, holds};
        assert_eq!([holds(Some(0.008), false, 1.0, 0.0, false), holds(Some(0.02), false, 1.0, 0.0, false), holds(None, false, 1.0, 0.0, false)], [1.0, 0.001, 0.5]);
        assert_eq!(holds(Some(0.0155), true, 1.0, 0.0, false), 1.0, "a sports bra has a band");
        assert!(holds(Some(0.02), false, 0.8, 0.0, false) > 0.3 && holds(None, false, 1.2, 0.0, false) < 0.2, "the size slider");
        // Sheets of half a square metre: two above her hips, one below them.
        let points: Vec<V> = [0.0, 0.0, -3.0].iter().flat_map(|z| [[0.0, 0.0, *z], [1.0, 0.0, *z], [0.0, 0.0, z + 1.0]]).collect();
        assert_eq!(heavy(&points, &[[0, 1, 2], [6, 7, 8]]), 0.0);
        let jacket = heavy(&points, &[[0, 1, 2], [3, 4, 5]]);
        assert_eq!(holds(None, false, 0.5, jacket, true), 0.0, "an open one hangs from her shoulders");
        assert!(jacket > 0.85 && holds(Some(0.02), false, 1.0, jacket, false) > 0.4);
    }

    #[test]
    fn the_slider_means_the_same_in_every_top() {
        let goes = |holds: f32, at: f32| { let (kept, further) = soft::kept_of(holds, at); further - kept };
        for holds in [0.2, 0.5, 0.75] {
            assert!((goes(holds, 1.0) - (1.0 - holds)).abs() < 1e-6, "as the top holds it");
            assert!(goes(holds, 0.0).abs() < 1e-6 && (goes(holds, 2.0) - 1.0).abs() < 1e-6 && goes(holds, 3.0) > 1.4);
            assert!((0..30).all(|i| goes(holds, i as f32 * 0.1) < goes(holds, (i + 1) as f32 * 0.1)), "more is more");
        }
        assert_eq!([0.0, 1.0, 3.0].map(|at| goes(0.0, at)), [1.0; 3], "nothing holds her");
    }

    #[test]
    fn a_jacket_is_open_when_nothing_joins_its_halves() {
        let half = |x: f32| [[x, -0.1, 0.0], [x, -0.1, 0.4], [x * 4.0, -0.1, 0.2]];
        let points: Vec<V> = half(0.03).into_iter().chain(half(-0.03)).chain([[0.0, -0.1, 0.18]]).collect();
        let halves = [[0, 1, 2], [3, 4, 5]];
        assert!(shape::is_open(&points, &halves));
        assert!(!shape::is_open(&points, &[halves[0], halves[1], [0, 3, 6]]), "a string or a zip");
    }

    /// How far the garments of a folder (TOP_PRESS_EASES) were made to lie off her skin below the nipples.
    #[test]
    fn how_far_garments_lie_off_her() {
        let Ok(dir) = std::env::var("TOP_PRESS_EASES") else { return };
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            let ease = shape::ease_of(&garment(&std::fs::read(f.path()).unwrap()));
            if std::env::var_os("TOP_PRESS_MAP").is_some() && let shape::Over::Cloth(c) = shape::cells(&garment(&std::fs::read(f.path()).unwrap())) {
                let name = f.file_name().to_string_lossy().into_owned();
                for (p, c) in super::super::data::LEFT.iter().zip(&c[0]) { println!("MAP {name} {:.3} {:.3} {:.3} {} {:.3} {:.2} {:.2} {:.3}", p.0[0], p.0[1], p.0[2], u8::from(c.height.is_some()), c.edge.min(1.0), shape::lower(*c), c.wide, c.hang) }
            }
            { let g = garment(&std::fs::read(f.path()).unwrap()); println!("FRONT {} open {} {}", f.file_name().to_string_lossy(), shape::is_open(&g.points, &g.faces), (12..36).step_by(3).map(|z| { let z = z as f32 / 100.0; let mut w = [9.0f32; 2]; for t in &g.faces { let t = t.map(|i| g.points[i as usize]); if t.iter().any(|p| p[1] > -0.02) || t.iter().all(|p| p[2] < z) || t.iter().all(|p| p[2] > z) { continue } let m = t.iter().map(|p| p[0].abs()).fold(9.0, f32::min); let k = usize::from(t[0][0] < 0.0); w[k] = w[k].min(m); } format!("{:.0}/{:.0}", w[0].min(0.999) * 1e3, w[1].min(0.999) * 1e3) }).collect::<Vec<_>>().join(" ")); }
            if let shape::Over::Cloth(c) = shape::cells(&garment(&std::fs::read(f.path()).unwrap())) { println!("OPENS {} {:.2} {:.2}", f.file_name().to_string_lossy(), shape::opens_below(&c[0], &super::super::data::LEFT), shape::opens_below(&c[1], &super::super::data::RIGHT)) }
            println!("EASE {} {:.1} band {}", f.file_name().to_string_lossy(), ease.map_or(-1.0, |e| e * 1e3), shape::has_band(&garment(&std::fs::read(f.path()).unwrap())));
        }
    }

    /// With TOP_PRESS_BODY and TOP_PRESS_POSE: a finger presses her bare breast, stays, and goes; then her breasts swing.
    #[test]
    fn soft_tissue_gives_way_comes_out_beside_the_finger_and_comes_to_rest() {
        let (Ok(dir), Ok(file)) = (std::env::var("TOP_PRESS_BODY"), std::env::var("TOP_PRESS_POSE")) else { return };
        let (rest, now) = pose(&file);
        let own = piece([0, 1, 2].map(|f| load(&std::fs::read(format!("{dir}/{}", FILES[f])).unwrap())));
        let all: Vec<_> = levels(&[own], &[]).into_iter().filter(|l| l.places.len() > 500).collect();
        let near = all.iter().max_by_key(|l| l.places.len()).unwrap().clone();
        let mut t = soft::Trial::new(&all, Vec::new());
        let bones = t.bones(&rest, &now);
        for _ in 0..3 { t.frame(&bones, Vec::new()); }
        assert!(!t.is_moving(), "at rest nothing moves");
        let softest: Vec<f32> = (0..near.places.len()).map(|i| t.at(i).2).collect();
        println!("SOFT places {} over half {} over 0.9 {}", softest.len(), softest.iter().filter(|s| **s > 0.5).count(), softest.iter().filter(|s| **s > 0.9).count());
        // On the upper side of the left breast.
        let i = (0..near.places.len()).filter(|&i| near.places[i].0[0] < -0.05 && t.skins().2[i] > 0.85).max_by(|a, b| near.places[*a].0[2].total_cmp(&near.places[*b].0[2])).unwrap();
        let (p, n, ..) = t.at(i);
        println!("SOFT palm presses at {:.3?}", near.places[i].0);
        let side = unit(cross(n, [0.0, 0.0, 1.0]));
        let finger = |off: f32| { let c: V = std::array::from_fn(|k| p[k] + n[k] * (off + 0.009)); vec![None, Some(([std::array::from_fn(|k| c[k] - side[k] * 0.002), std::array::from_fn(|k| c[k] + side[k] * 0.030)], 0.009f32))] };
        let mut slowest = 0.0f32;
        for f in 0..120 {
            let off = match f { 0..15 => 0.030 - 0.042 * f as f32 / 15.0, 15..45 => -0.012, _ => 0.2 };
            let start = std::time::Instant::now();
            let (deep, out, way) = t.frame(&bones, finger(off));
            slowest = slowest.max(start.elapsed().as_secs_f32() * 1e3);
            let far = (0..near.places.len()).filter(|k| dot(t.at(*k).3, t.at(*k).1) > out * 0.9 && out > 1e-4).map(|k| { let d = sub(t.at(k).0, p); dot(d, d).sqrt() * 1e3 }).fold(f32::MAX, f32::min);
            if [10, 15, 16, 18, 22, 30, 44, 119].contains(&f) || (45..60).contains(&f) {
                println!("SOFT frame {f} finger {:.1} mm: in {:.2} out {:.2} mm at {far:.0} mm, in the mesh {:.2}, missing {:?} cm3, moves {}", off * 1e3, deep * 1e3, out * 1e3, way.iter().map(|w| dot(*w, *w).sqrt()).fold(0.0f32, f32::max) * 1e3, t.gone().map(|v| (v * 1e7).round() / 10.0), t.is_moving());
            }
            if f == 44 {
                // The dent is in the flesh itself, and what it takes comes out all over.
                assert!(way.iter().any(|w| dot(*w, *w).sqrt() > 0.008), "skin and flesh give way");
                assert!(t.gone().iter().all(|g| g.abs() < 1e-5), "it keeps its size");
                let bent = near.bent(&way);
                let start = std::time::Instant::now();
                let words = near.shaped(&way, &near.bent(&way));
                println!("SOFT words {:.2} ms, {} points, most turn {:.2}", start.elapsed().as_secs_f32() * 1e3, words.points.len(), bent.iter().map(|b| dot([b[0], b[1], b[2]], [b[0], b[1], b[2]]).sqrt()).fold(0.0f32, f32::max));
                for r in [0.0f32, 5.0, 10.0, 15.0, 20.0, 30.0, 40.0, 60.0] {
                    let ring: Vec<f32> = (0..near.places.len()).filter(|k| { let d = sub(t.at(*k).0, p); (dot(d, d).sqrt() * 1e3 - r).abs() < 2.5 }).map(|k| dot(t.at(k).3, t.at(k).1) * 1e3).collect();
                    println!("SOFT ring {r} mm: {:.2} .. {:.2}", ring.iter().copied().fold(f32::MAX, f32::min), ring.iter().copied().fold(f32::MIN, f32::max));
                }
            }
        }
        assert!(!t.is_moving(), "it came to rest");
        println!("SOFT slowest frame {slowest:.2} ms");
        // A forearm, 3 cm thick, 35 mm in and out again.
        for f in 0..90 {
            let off = 0.035 - 0.070 * (f as f32 / 45.0 * std::f32::consts::PI).sin().max(0.0);
            let c: V = std::array::from_fn(|k| p[k] + n[k] * (off + 0.03));
            let arm = (std::array::from_fn(|q| std::array::from_fn(|k| c[k] + side[k] * if q == 0 { -0.12 } else { 0.12 })), 0.03);
            let (deep, out, way) = t.frame(&bones, vec![None, Some(arm)]);
            if f == 23 { println!("SOFT folds over 10/20/45 deg under a forearm {:?} {:?} {:?}", t.folds(0.985, |_| true), t.folds(0.94, |_| true), t.folds(0.7, |_| true)); }
            if f % 6 == 0 { println!("SOFT arm {:.0} mm: in {:.1} out {:.1} mm, in the mesh {:.1}, missing {:?} cm3", off * 1e3, deep * 1e3, out * 1e3, way.iter().map(|w| dot(*w, *w).sqrt()).fold(0.0f32, f32::max) * 1e3, t.gone().map(|v| (v * 1e7).round() / 10.0)); }
        }
        // Both forearms come from the front and stay across both breasts, as low as where she crosses her arms.
        let far: Vec<usize> = (0..near.places.len()).filter(|&i| t.at(i).2 > 0.5).collect();
        for _ in 0..60 { t.frame(&bones, Vec::new()); }
        let own: Vec<V> = far.iter().map(|&i| t.at(i).0).collect();
        let [up_way, front_way] = t.axes(&bones);
        let side_way = cross(up_way, front_way);
        println!("SOFT up {up_way:?} forward {front_way:?}");
        let (high_of, deep_of, side_of) = (|p: V| dot(p, up_way), |p: V| dot(p, front_way), |p: V| dot(p, side_way));
        let (low, high) = (own.iter().map(|p| high_of(*p)).fold(f32::MAX, f32::min), own.iter().map(|p| high_of(*p)).fold(f32::MIN, f32::max));
        let middle = own.iter().map(|p| side_of(*p)).sum::<f32>() / own.len() as f32;
        let front = own.iter().map(|p| deep_of(*p)).sum::<f32>() / own.len() as f32;
        println!("SOFT before the arms {}", t.size());
        println!("SOFT breasts from {low:.3} to {high:.3} high, middle {front:.3} deep");
        let up_by = |now: &[V]| { let mut all: Vec<f32> = now.iter().zip(&own).map(|(a, b)| high_of(*a) - high_of(*b)).collect(); all.sort_unstable_by(f32::total_cmp); all[all.len() / 2] };
        let (mut slowest, mut shakes, mut last) = (0.0f32, 0.0f32, Vec::<V>::new());
        for f in 0..180 {
            let come = if f < 20 { 1.0 - f as f32 / 20.0 } else if f < 120 { 0.0 } else { (f - 120) as f32 / 15.0 };
            let arm = |k: usize| {
                let (z, y) = (low + (high - low) * if k == 0 { 0.36 } else { 0.24 }, front + 0.02 + 0.03 * k as f32 + 0.25 * come);
                let end = |s: f32| std::array::from_fn(|c| up_way[c] * z + front_way[c] * y + side_way[c] * (middle + s));
                Some(([end(-0.25), end(0.25)], 0.03f32))
            };
            let mut hands = vec![None; 2 * crate::hand_contact::PER_SIDE_PIECES];
            hands[0] = arm(0);
            hands[crate::hand_contact::PER_SIDE_PIECES] = arm(1);
            let arms = [arm(0).unwrap(), arm(1).unwrap()];
            let start = std::time::Instant::now();
            t.frame(&bones, hands);
            slowest = slowest.max(start.elapsed().as_secs_f32() * 1e3);
            if (90..119).contains(&f) {
                let now: Vec<V> = far.iter().map(|&i| t.at(i).3).collect();
                let mut all: Vec<f32> = now.iter().zip(&last).map(|(a, b)| { let d = sub(*a, *b); dot(d, d).sqrt() * 1e3 }).collect();
                all.sort_unstable_by(f32::total_cmp);
                if f % 9 == 0 && !all.is_empty() { println!("SOFT   in still arms {f}: {:.2}/{:.2}/{:.2} mm (50/90/99 %)", all[all.len() / 2], all[all.len() * 9 / 10], all[all.len() * 99 / 100]); }
                shakes = now.iter().zip(&last).map(|(a, b)| { let d = sub(*a, *b); dot(d, d).sqrt() }).fold(shakes, f32::max);
                last = now;
            }
            if [20, 30, 40, 60, 119, 130, 179].contains(&f) {
                let now: Vec<V> = far.iter().map(|&i| t.at(i)).map(|(x, _, _, _)| x).collect();
                let below = now.iter().filter(|p| high_of(**p) < low + (high - low) * 0.24 - 0.03).count();
                let all: Vec<V> = far.iter().map(|&i| { let (x, _, _, u) = t.at(i); std::array::from_fn(|k| x[k] - t.lain(i)[k] + u[k]) }).collect();
                let (arm_top, arm_low, arm_deep) = (high_of(arms[0].0[0]), high_of(arms[1].0[0]), deep_of(arms[1].0[0]));
                let top = arm_top + 0.03;
                let above: Vec<f32> = far.iter().zip(&all).filter(|(_, q)| high_of(**q) > top).map(|(&i, _)| deep_of(t.at(i).3) * 1e3).collect();
                println!("SOFT   above the arms {} places, forward {:.0} mm on average, top of the front {:.0} mm over the arm", above.len(), above.iter().sum::<f32>() / above.len().max(1) as f32, (all.iter().map(|q| high_of(*q)).fold(f32::MIN, f32::max) - top) * 1e3);
                let within = all.iter().filter(|q| arms.iter().any(|(e, r)| { let (y, z) = (deep_of(**q) - deep_of(e[0]), high_of(**q) - high_of(e[0])); (y * y + z * z).sqrt() < r - 0.004 })).count();
                let lumps = all.iter().filter(|q| high_of(**q) < arm_low - 0.03 && deep_of(**q) > arm_deep).count();
                let seen = |q: V| high_of(q) > arm_top + 0.05 || high_of(q) < arm_low - 0.03;
                if f == 119 {
                    let mut bins: std::collections::BTreeMap<[i32; 4], usize> = std::collections::BTreeMap::new();
                    for (q, o) in t.creased() {
                        *bins.entry([(high_of(q) - arm_top) / 0.03, (deep_of(q) - arm_deep) / 0.03, (side_of(q) - middle) / 0.05, (high_of(o) - low) / 0.05].map(|v| v.floor() as i32)).or_default() += 1;
                    }
                    let mut bins: Vec<_> = bins.into_iter().collect();
                    bins.sort_by_key(|b| std::cmp::Reverse(b.1));
                    println!("SOFT CREASE over the upper arm/3 cm, before the lower arm/3 cm, to the side/5 cm, held height/5 cm: {:?}", &bins[..bins.len().min(25)]);
                }
                println!("SOFT   in an arm {within}, before and under it {lumps}, folds over 45/80 deg {:?} {:?}", t.folds(0.7, seen), t.folds(0.17, seen)); println!("SOFT   {}", t.size());
                if f == 119 {
                    assert!(lumps < 40, "nothing hangs before and under the arms: {lumps}");
                    assert!(up_by(&now) > 0.015, "it goes up onto them, {:.3}", up_by(&now));
                    assert!(t.gone().iter().all(|g| *g > -3e-4), "she keeps her size");
                }
                let mut up: Vec<f32> = now.iter().zip(&own).map(|(a, b)| (high_of(*a) - high_of(*b)) * 1e3).collect();
                up.sort_unstable_by(f32::total_cmp);
                if f == 130 { assert!(t.gone().iter().all(|g| g.abs() < 3e-4), "she keeps her size on the way down too"); }
                println!("SOFT crossed {f}: under the arms {below} of {}, up {:.0}/{:.0}/{:.0} mm (10/50/90 %), missing {:?} cm3", own.iter().filter(|p| high_of(**p) < low + (high - low) * 0.24 - 0.03).count(), up[up.len() / 10], up[up.len() / 2], up[up.len() * 9 / 10], t.gone().map(|v| (v * 1e6).round()));
            }
        }
        println!("SOFT crossed slowest {slowest:.1} ms, moves {:.2} mm a frame at most while the arms are still", shakes * 1e3);
        assert!(shakes < 0.0015, "it lies still on still arms");
        for _ in 0..90 { t.frame(&bones, Vec::new()); }
        // A palm pats the upper side once: how the touch runs through the breast.
        for f in 0..40 {
            let off = if f < 4 { 0.02 - 0.045 * f as f32 / 4.0 } else { 0.2 };
            let c: V = std::array::from_fn(|k| p[k] + n[k] * (off + 0.014));
            let palm = |s: f32| Some(([std::array::from_fn(|k| c[k] + side[k] * s), std::array::from_fn(|k| c[k] + side[k] * s - [0.0, 0.0, 0.05][k])], 0.014f32));
            t.frame(&bones, vec![None, palm(-0.02), palm(0.0), palm(0.02)]);
            let ring = |r: f32| { let v: Vec<f32> = (0..near.places.len()).filter(|k| near.places[*k].0[0] < 0.0 && t.at(*k).2 > 0.5 && { let d = sub(t.at(*k).0, p); (dot(d, d).sqrt() - r).abs() < 0.008 }).map(|k| dot(t.at(k).3, t.at(k).1) * 1e3).collect(); v.iter().sum::<f32>() / v.len().max(1) as f32 };
            if f < 24 && f % 2 == 0 || f == 39 { println!("SOFT pat {f}: at 0/3/6/9/12 cm {:.1} {:.1} {:.1} {:.1} {:.1} mm", ring(0.0), ring(0.03), ring(0.06), ring(0.09), ring(0.12)); }
        }
        for _ in 0..90 { t.frame(&bones, Vec::new()); }
        // A palm goes in fast and deep, stays, slides down and goes: no skin comes through it.
        let mut worst = [0.0f32; 3];
        for f in 0..60 {
            let (off, down) = match f { 0..5 => (0.03 - 0.013 * f as f32, 0.0), 5..25 => (-0.035, 0.0), 25..45 => (-0.035, 0.002 * (f - 25) as f32), _ => (0.2, 0.0) };
            let c: V = std::array::from_fn(|k| p[k] + n[k] * (off + 0.014) - [0.0, 0.0, down][k]);
            let palm = |s: f32| ([std::array::from_fn::<f32, 3, _>(|k| c[k] + side[k] * s), std::array::from_fn(|k| c[k] + side[k] * s - [0.0, 0.0, 0.05][k])], 0.014f32);
            let parts = [palm(-0.02), palm(0.0), palm(0.02)];
            t.frame(&bones, vec![None, Some(parts[0]), Some(parts[1]), Some(parts[2])]);
            let through = (0..near.places.len()).filter(|&i| near.places[i].0[0] < 0.0).map(|i| {
                let (x, m, _, u) = t.at(i);
                let q: V = std::array::from_fn(|k| x[k] - t.lain(i)[k] + u[k]);
                parts.iter().map(|(e, r)| {
                    let line = sub(e[1], e[0]);
                    let s = (dot(sub(q, e[0]), line) / dot(line, line)).clamp(0.0, 1.0);
                    let to: V = std::array::from_fn(|k| e[0][k] + line[k] * s - q[k]);
                    let up = dot(to, m);
                    let aside = dot(to, to) - up * up;
                    if aside < r * r && up > -0.03 { (r * r - aside).sqrt() - up } else { 0.0 }
                }).fold(0.0, f32::max)
            }).fold((0.0f32, 0), |a, v| (a.0.max(v), a.1 + usize::from(v > 0.004)));
            let (through, many) = through;
            if f % 2 == 0 && (20..45).contains(&f) { println!("SOFT palm {f}: {many} places more than 4 mm through, {:.1} at most; balls {:.3?} squeezed {:.2?} way {:.2?}", through * 1e3, t.balls().0, t.squeezed(), t.pressed_way(1)); }
            let part = match f { 0..5 => 0, 5..10 => 1, 10..45 => 2, _ => continue };
            worst[part] = worst[part].max(through);
        }
        println!("SOFT through a palm 35 mm deep: {:.1} mm going in, {:.1} just after, {:.1} while it stays and slides", worst[0] * 1e3, worst[1] * 1e3, worst[2] * 1e3);
        assert!(worst[2] < 0.02, "the palm stays outside her skin");
        for _ in 0..90 { t.frame(&bones, Vec::new()); }
        let swings = t.swinging();
        let (mut most, mut time) = (0.0f32, 0.0f32);
        let tenth = |z: f32| (((z - low) / (high - low) * 5.0) as usize).min(4);
        let mut ways = [[f32::MAX, f32::MIN]; 5];
        for f in 0..90 {
            let mut b = bones.clone();
            let up = if f < 45 { 0.02 * (f as f32 / 30.0 * 2.0 * std::f32::consts::TAU).sin() } else { 0.0 };
            swings.iter().for_each(|&k| (0..3).for_each(|c| b[k].0[3][c] += up * up_way[c]));
            let start = std::time::Instant::now();
            t.frame(&b, Vec::new());
            time = time.max(start.elapsed().as_secs_f32() * 1e3);
            if (15..45).contains(&f) {
                let mut sums = [(0.0f32, 0.0f32); 5];
                far.iter().zip(&own).for_each(|(&i, o)| { let (x, _, _, u) = t.at(i); let k = tenth(high_of(*o)); sums[k] = (sums[k].0 + high_of(x) - high_of(t.lain(i)) + high_of(u), sums[k].1 + 1.0); });
                ways.iter_mut().zip(sums).for_each(|(w, s)| *w = [w[0].min(s.0 / s.1.max(1.0)), w[1].max(s.0 / s.1.max(1.0))]);
            }
            most = most.max((0..near.places.len()).step_by(7).map(|k| { let u = t.at(k).3; dot(u, u).sqrt() }).fold(0.0, f32::max));
        }
        println!("SOFT swing by height, lowest fifth first: {:?} mm up and down", ways.map(|w| ((w[1] - w[0]) * 1e3).round()));
        println!("SOFT swing of 20 mm twice a second on {} bones: tissue {:.1} mm behind at most, slowest {time:.2} ms, at rest again {}", swings.len(), most * 1e3, !t.is_moving());
    }

    /// With TOP_PRESS_BODY and TOP_PRESS_POSE: her breast bones get one jolt and swing out as `jiggle` lets big breasts do, then
    /// they go up and down as in a walk and stop: how her skin swings in millimetres, high and low, and when it is still.
    #[test]
    fn a_larger_breast_swings_slower_and_a_smaller_one_is_tighter() {
        let (Ok(dir), Ok(file)) = (std::env::var("TOP_PRESS_BODY"), std::env::var("TOP_PRESS_POSE")) else { return };
        let (rest, now) = pose(&file);
        let own = piece([0, 1, 2].map(|f| load(&std::fs::read(format!("{dir}/{}", FILES[f])).unwrap())));
        let all: Vec<_> = levels(&[own], &[]).into_iter().filter(|l| l.places.len() > 500).collect();
        let mut seen: Vec<(f32, usize, f32)> = Vec::new();
        for large in [0.75f32, 1.0, 1.2] {
            let mut t = soft::Trial::new(&all, Vec::new());
            let mut bones = t.bones(&rest, &now);
            let [up, _] = t.axes(&bones);
            let swings = t.swinging();
            swings.iter().for_each(|&k| bones[k].0[..3].iter_mut().for_each(|way| *way = way.map(|v| v * large)));
            for _ in 0..3 { t.frame(&bones, Vec::new()); }
            let (own, soft) = (t.skins().0, t.skins().2.to_vec());
            let mine: Vec<usize> = (0..own.len()).filter(|&i| soft[i] > 0.6).collect();
            // Her bones go up at once and stay there: how long the breast takes to come along, and how far it is behind.
            let line: Vec<f32> = (0..60).map(|_| {
                let mut b = bones.clone();
                swings.iter().for_each(|&k| (0..3).for_each(|c| b[k].0[3][c] += 0.03 * up[c]));
                t.frame(&b, Vec::new());
                let shown = t.skins().0;
                mine.iter().map(|&i| dot(sub(shown[i], own[i]), up)).sum::<f32>() / mine.len() as f32 * 1e3
            }).collect();
            let end = line[59];
            let there = line.iter().rposition(|v| (v - end).abs() > 0.1 * end).map_or(0, |f| f + 1);
            println!("SIZE x{large}: {:.0?} cm3, first frames {:.1?}, there after {there}", t.whole(&bones).map(|v| v * 1e6), &line[..12]);
            seen.push((t.whole(&bones)[0], there, line[1] / end));
        }
        assert!(seen.windows(2).all(|w| w[0].0 < w[1].0 && w[0].2 > w[1].2 && w[0].1 <= w[1].1), "the larger, the later: {seen:.2?}");
    }

    /// With ORDINARY too (what `ordinary_motion_is_calm` wrote): what her skin does of all that.
    #[test]
    fn soft_tissue_is_calm_all_day() {
        let (Ok(dir), Ok(file), Ok(day)) = (std::env::var("TOP_PRESS_BODY"), std::env::var("TOP_PRESS_POSE"), std::env::var("ORDINARY")) else { return };
        let (rest, now) = pose(&file);
        let own = piece([0, 1, 2].map(|f| load(&std::fs::read(format!("{dir}/{}", FILES[f])).unwrap())));
        let all: Vec<_> = levels(&[own], &[]).into_iter().filter(|l| l.places.len() > 500).collect();
        let mut names: Vec<String> = std::fs::read_dir(&day).unwrap().filter_map(|f| f.ok()?.file_name().to_str()?.strip_suffix(".txt").map(str::to_owned)).filter(|n| n.contains(&std::env::var("ONLY").unwrap_or_default())).collect();
        names.sort();
        for name in names {
            let rows: Vec<Vec<f32>> = std::fs::read_to_string(format!("{day}/{name}.txt")).unwrap().lines().map(|l| l.split(' ').map(|v| v.parse().unwrap()).collect()).collect();
            let mut t = soft::Trial::new(&all, Vec::new());
            let bones = t.bones(&rest, &now);
            let [up, front] = t.axes(&bones);
            let across = cross(up, front);
            let swinging = t.swinging();
            for _ in 0..3 { t.frame(&bones, Vec::new()); }
            let (first, soft) = { let s = t.skins(); (s.0, s.2.to_vec()) };
            let mine: Vec<usize> = (0..first.len()).filter(|&i| soft[i] > 0.6).collect();
            let to = |x: f32, y: f32, z: f32| -> V { std::array::from_fn(|c| across[c] * x + front[c] * y + up[c] * z) };
            let (mut lines, mut last): ([Vec<(f32, f32)>; 2], f32) = (Default::default(), 0.0);
            let hung = if name.contains("stop") || name.contains("turning") { let r = rows.last().unwrap(); [r[4], r[5], r[6]] } else { [4, 5, 6].map(|c| rows.iter().map(|r| r[c]).sum::<f32>() / rows.len() as f32) };
            for r in &rows {
                let (body, off) = (to(r[1], r[2], r[3]), to(r[4] - hung[0], r[5] - hung[1], r[6] - hung[2]));
                let mut b = bones.clone();
                b.iter_mut().for_each(|b| (0..3).for_each(|c| b.0[3][c] += body[c]));
                swinging.iter().for_each(|&k| (0..3).for_each(|c| b[k].0[3][c] += off[c]));
                t.seconds = r[0] - last;
                last = r[0];
                t.frame(&b, Vec::new());
                let shown = t.skins().0;
                let d: V = std::array::from_fn(|c| mine.iter().map(|&i| shown[i][c] - first[i][c]).sum::<f32>() / mine.len() as f32 - body[c]);
                lines[0].push((r[0], dot(d, across) * 1e3));
                lines[1].push((r[0], dot(d, up) * 1e3));
            }
            let kind = name.split('.').next().unwrap();
            println!("SKIN {name:19} side {}  up {}", crate::jiggle::calm(&lines[0], kind), crate::jiggle::calm(&lines[1], kind));
        }
    }

    #[test]
    fn soft_tissue_swings_as_something_heavy_and_settles() {
        let (Ok(dir), Ok(file)) = (std::env::var("TOP_PRESS_BODY"), std::env::var("TOP_PRESS_POSE")) else { return };
        let (rest, now) = pose(&file);
        let own = piece([0, 1, 2].map(|f| load(&std::fs::read(format!("{dir}/{}", FILES[f])).unwrap())));
        let all: Vec<_> = levels(&[own], &[]).into_iter().filter(|l| l.places.len() > 500).collect();
        let (hz, zeta) = (1.6f32, 0.30f32);
        let turn = hz * std::f32::consts::TAU;
        let jolt = |s: f32| if s < 0.0 { 0.0 } else { 0.04 * (-zeta * turn * s).exp() * (turn * s).sin() };
        let walk = |s: f32| if s < 2.0 { 0.02 * (1.8 * std::f32::consts::TAU * s).sin() } else { 0.02 * (-zeta * turn * (s - 2.0)).exp() * (turn * (s - 2.0)).sin() };
        for (name, way) in [("jolt", &jolt as &dyn Fn(f32) -> f32), ("walk", &walk)] {
            let mut t = soft::Trial::new(&all, Vec::new());
            let bones = t.bones(&rest, &now);
            let [up, front] = t.axes(&bones);
            let swings = t.swinging();
            for _ in 0..3 { t.frame(&bones, Vec::new()); }
            println!("SWING ball: {:.2?} of each breast, fat below, in front, above and behind it {:.0?} mm", t.ball(), t.fat_around(&bones).map(|f| f.map(|v| v * 1e3)));
            assert!(t.ball().iter().all(|b| (0.42..0.58).contains(b)), "about half of each breast is the heavy ball");
            let own = t.skins().0;
            let soft = t.skins().2.to_vec();
            let mine: Vec<usize> = (0..own.len()).filter(|&i| soft[i] > 0.6).collect();
            let (low, high) = (mine.iter().map(|&i| dot(own[i], up)).fold(9.0f32, f32::min), mine.iter().map(|&i| dot(own[i], up)).fold(-9.0f32, f32::max));
            let deep = mine.iter().map(|&i| dot(own[i], front)).fold(-9.0f32, f32::max);
            let group = |i: usize| ((dot(own[i], up) - low) / (high - low), dot(own[i], front) > deep - 0.06);
            let groups: [Vec<usize>; 3] = [mine.iter().copied().filter(|&i| group(i).1).collect(), mine.iter().copied().filter(|&i| group(i).0 < 0.3).collect(), mine.iter().copied().filter(|&i| group(i).0 > 0.75).collect()];
            let fifths: [Vec<usize>; 5] = std::array::from_fn(|n| mine.iter().copied().filter(|&i| ((group(i).0 * 5.0) as usize).min(4) == n).collect());
            let mut by_height = [[0.0f32; 2]; 5];
            let mut lines: [Vec<f32>; 4] = Default::default();
            for f in 0..150 {
                let by = way(f as f32 / 30.0);
                let mut b = bones.clone();
                swings.iter().for_each(|&k| (0..3).for_each(|c| b[k].0[3][c] += by * up[c]));
                t.frame(&b, Vec::new());
                let shown = t.skins().0;
                if f >= 15 {
                    fifths.iter().zip(&mut by_height).for_each(|(g, w)| { let v = g.iter().map(|&i| dot(sub(shown[i], own[i]), up)).sum::<f32>() / g.len() as f32 * 1e3; *w = [w[0].min(v), w[1].max(v)]; });
                }
                lines[0].push(by * 1e3);
                groups.iter().zip(&mut lines[1..]).for_each(|(g, l)| l.push(g.iter().map(|&i| dot(sub(shown[i], own[i]), up)).sum::<f32>() / g.len() as f32 * 1e3));
            }
            for (what, line) in ["bones", "front", "underneath", "top"].iter().zip(&lines) {
                let from = if name == "walk" { 60 } else { 1 };
                let peaks: Vec<(usize, f32)> = (from..line.len() - 1).filter(|&f| line[f].abs() > 0.4 && (line[f] - line[f - 1]) * (line[f + 1] - line[f]) <= 0.0 && line[f].abs() >= line[f - 1].abs().max(line[f + 1].abs())).map(|f| (f - from + 1, (line[f] * 10.0).round() / 10.0)).collect();
                let most = line.iter().fold(0.0f32, |a, v| a.max(v.abs()));
                if *what == "front" {
                    let bones = lines[0].iter().fold(0.0f32, |a, v| a.max(v.abs()));
                    assert!(most > 0.3 * bones && most < 0.65 * bones, "{name}: heavy, it goes less far than what pulls it, {most:.1} of {bones:.1}");
                    assert!(line.iter().skip(from + 36).all(|v| v.abs() < 2.0), "{name}: still after two swings");
                }
                println!("SWING {name} {what}: most {most:.1} mm, turns {peaks:?}, under 2 mm for good after {} frames", line.iter().rposition(|v| v.abs() > 2.0).map_or(0, |f| f + 1 - from + 1));
            }
            let high = by_height.map(|w| w[1] - w[0]);
            println!("SWING {name} by height, lowest fifth first: {high:.1?} mm up and down");
            if name == "walk" {
                // The whole breast goes, not its underside alone; only right under her necklace it fades out.
                assert!(high[2] > 0.95 * high[0] && high[3] > 0.8 * high[2] && high[4] < 0.75 * high[2], "it goes as one and fades out at its top, {high:.1?}");
            }
            println!("SWING {name}: at rest {}", !t.is_moving());
        }
    }

    /// With TOP_PRESS_TOPS (files, parted by `:`): how far her skin goes up and down while she runs, bare and in each of them, with the
    /// settings of `hers_now`: what is bare above the cloth, and what is under it.
    #[test]
    fn bare_skin_above_a_top_bounces_as_without_it() {
        use crate::rva::Vec3;
        let (Ok(dir), Ok(file), Ok(tops)) = (std::env::var("TOP_PRESS_BODY"), std::env::var("TOP_PRESS_POSE"), std::env::var("TOP_PRESS_TOPS")) else { return };
        let (rest, now) = pose(&file);
        let own = piece([0, 1, 2].map(|f| load(&std::fs::read(format!("{dir}/{}", FILES[f])).unwrap())));
        let all: Vec<_> = levels(&[own], &[]).into_iter().filter(|l| l.places.len() > 500).collect();
        let hers = crate::jiggle::hers_now();
        let near = all.iter().max_by_key(|l| l.places.len()).unwrap().clone();
        let mut free: Vec<Vec<f32>> = Vec::new();
        for top in std::iter::once("").chain(tops.split(':')) {
            let mut t = soft::Trial::new(&all, Vec::new());
            let near = all.iter().find(|l| l.places.len() == t.places()).unwrap_or(&near).clone();
            if !top.is_empty() {
                let made = garment(&std::fs::read(top).unwrap());
                let ease = shape::ease_of(&made);
                let mut cloth = shape::look(&made).1.unwrap();
                cloth.holds = shape::holds(ease, shape::has_band(&made), std::env::var("SHOWN").ok().and_then(|v| v.parse().ok()).unwrap_or(0.5), shape::heavy(&made.points, &made.faces), shape::is_open(&made.points, &made.faces));
                let cloth = [cloth];
                let (_, cells, bends) = on_her(near.clone(), &cloth, &[], Some(&super::super::sits::Ways::new(&now, &rest, &[])));
                let field = near.kept(&Field::solve_for(&cloth[0].cells, 2.5, 2.12, ease), &cells, &bends);
                t = soft::Trial::new(&all, cells.clone());
                t.still = near.ways(&field, &cells, &bends);
            }
            t.amount = 0.5;
            let in_top = std::env::var("IN_TOP").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0f32);
            let cleavage = std::env::var("CLEAVAGE").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0f32);
            let bones = t.bones(&rest, &now);
            let [up, front] = t.axes(&bones);
            let vec = |v: V| Vec3::new(v[0], v[1], v[2]);
            let targets: Vec<Vec3> = (0..150).map(|f| vec(up.map(|v| v * 0.035 * (f as f32 / 30.0 * 2.8 * std::f32::consts::TAU).sin()))).collect();
            let ways = crate::jiggle::swings_along(&targets, &vec![vec(front); 150], &hers, 1.0);
            let swinging = t.swinging();
            for _ in 0..5 { t.frame(&bones, Vec::new()); }
            let (first, soft) = { let s = t.skins(); (s.0, s.2.to_vec()) };
            let (keeps, cells) = { let k = t.keeps(); (k.0, k.1.to_vec()) };
            let (keeps, further) = soft::kept_of(keeps, in_top);
            let zone: Vec<usize> = (0..first.len()).map(|i| {
                let p = near.places[i].0;
                if soft[i] < 0.5 || p[0].abs() > 0.14 || p[1] > -0.06 { 9 } else if cells.get(i).is_some_and(|c| c.height.is_some()) { 2 } else if cells.get(i).is_some_and(|c| c.edge < 0.025) { 1 } else if p[2] > 0.255 && p[2] < 0.35 { 0 } else { 9 }
            }).collect();
            let mut line = [[0.0f32; 2]; 4];
            let mut nude = [[0.0f32; 2]; 3];
            // How much shorter and longer the edges of her mesh get there.
            let (faces, mut drawn) = (t.skins().4.to_vec(), [1.0f32; 2]);
            let mut worst = String::new();
            for (f, w) in ways.iter().enumerate() {
                let w = [w.x, w.y, w.z];
                t.kept = [w.map(|v| v * keeps); 2];
                t.swung = ([w; 2], cleavage);
                t.in_top = in_top;
                let mut b = bones.clone();
                for &k in &swinging { (0..3).for_each(|c| b[k].0[3][c] += w[c] * (further - keeps)); }
                t.frame(&b, Vec::new());
                let shown = t.shown();
                if top.is_empty() { free.push((0..first.len()).map(|i| dot(sub(shown[i], first[i]), up) * 1e3).collect()); }
                if f < 60 { continue }
                for z in 0..3 {
                    let bare: Vec<f32> = (0..first.len()).filter(|i| zone[*i] == z).map(|i| free[f][i]).collect();
                    let m = bare.iter().sum::<f32>() / bare.len().max(1) as f32;
                    nude[z] = [nude[z][0].max(m), nude[z][1].min(m)];
                    let mine: Vec<f32> = (0..first.len()).filter(|i| zone[*i] == z).map(|i| dot(sub(shown[i], first[i]), up) * 1e3).collect();
                    if mine.is_empty() { continue }
                    let m = mine.iter().sum::<f32>() / mine.len() as f32;
                    line[z] = [line[z][0].max(m), line[z][1].min(m)];
                }
                for f in faces.iter().filter(|f| f.iter().all(|i| zone.get(*i as usize).is_some_and(|z| *z < 2))) {
                    let far = |of: &[V], a: u32, b: u32| { let d = sub(of[a as usize], of[b as usize]); dot(d, d).sqrt() };
                    for (a, b) in [(f[0], f[1]), (f[1], f[2])] { if far(&first, a, b) > 0.003 { let r = far(&shown, a, b) / far(&first, a, b); if r < drawn[0] { worst = format!("{:.3?} {:.3?} zones {} {} cell {:.3} went {:.3?} {:.3?} way {:.3?} {:.3?}", near.places[a as usize].0, near.places[b as usize].0, zone[a as usize], zone[b as usize], cells.get(a as usize).map_or(0.0, |c| c.edge), sub(shown[a as usize], first[a as usize]), sub(shown[b as usize], first[b as usize]), t.at(a as usize).3, t.at(b as usize).3); } drawn = [drawn[0].min(r), drawn[1].max(r)]; } }
                }
                let m = dot(w, up) * 1e3;
                line[3] = [line[3][0].max(m), line[3][1].min(m)];
            }
            println!("BOUNCE {}: keeps {keeps:.2} bare {:.0?} (nude {:.0?}) beside {:.0?} (nude {:.0?}) under {:.0?} (nude {:.0?}) spring {:.0?} edges {drawn:.2?} {worst}", top.rsplit('/').next().unwrap().split("_fr1").next().unwrap(), line[0], nude[0], line[1], nude[1], line[2], nude[2], line[3]);
        }
    }

    /// With TOP_PRESS_POSES too (`dance*.spine`: how the spine bone her breasts hang from turns and goes in the game's own dances,
    /// 30 a second): her breast bones swing by that with the settings of physics.json. How far her skin goes with it to each
    /// side, how much later than the bones, and that each breast is always as large as it is.
    #[test]
    fn soft_tissue_keeps_its_size_in_a_dance() {
        use crate::bones::{Quat, joaat32};
        use crate::rva::Vec3;
        let (Ok(dir), Ok(file), Ok(poses)) = (std::env::var("TOP_PRESS_BODY"), std::env::var("TOP_PRESS_POSE"), std::env::var("TOP_PRESS_POSES")) else { return };
        let (rest, now) = pose(&file);
        let own = piece([0, 1, 2].map(|f| load(&std::fs::read(format!("{dir}/{}", FILES[f])).unwrap())));
        let all: Vec<_> = levels(&[own], &[]).into_iter().filter(|l| l.places.len() > 500).collect();
        let spine = now.0[&joaat32("SKEL_Spine4")];
        let back = spine.inverse().unwrap();
        let hers = crate::jiggle::hers_now();
        let vec = |v: V| Vec3::new(v[0], v[1], v[2]);
        let sway = |hz: f32| -> Vec<(Quat, Vec3)> { (0..180).map(|f| (Quat::from_arr([0.0, 0.0, 0.0, 1.0]), Vec3::new(0.08 * (f as f32 / 30.0 * hz * std::f32::consts::TAU).sin(), 0.0, 0.0))).collect() };
        let read = |name: &str| -> Vec<(Quat, Vec3)> {
            let v: Vec<f32> = std::fs::read(format!("{poses}/{name}.spine")).unwrap().chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
            v.chunks_exact(7).map(|r| (Quat::from_arr([r[0], r[1], r[2], r[3]]), Vec3::new(r[4], r[5], r[6]))).collect()
        };
        let stop: Vec<(Quat, Vec3)> = (0..180).map(|f| (Quat::from_arr([0.0, 0.0, 0.0, 1.0]), Vec3::new(0.15 * ease((f as f32 - 15.0) / 9.0), 0.0, 0.0))).collect();
        for (name, moves) in [("sway-stop", stop), ("sway0.6", sway(0.6)), ("sway1.0", sway(1.0)), ("sway1.6", sway(1.6)), ("dancelatin", read("dancelatin")), ("dancehiphop", read("dancehiphop")), ("dancetechno", read("dancetechno"))] {
            if !name.contains(&std::env::var("ONLY").unwrap_or_default()) { continue; }
            let mut t = soft::Trial::new(&all, Vec::new());
            let bones = t.bones(&rest, &now);
            let [up, front] = t.axes(&bones);
            let across = cross(up, front);
            let swinging = t.swinging();
            for _ in 0..3 { t.frame(&bones, Vec::new()); }
            let (first, soft, left) = { let s = t.skins(); (s.0, s.2.to_vec(), s.3.to_vec()) };
            // In the made-up sways the spine's own space goes to her sides.
            let made_up = name.starts_with("sway");
            let to = |q: &Quat, v: V| if made_up { vec(v) } else { q.rotate_vec(vec(back.way(v))) };
            let from = |q: &Quat, v: Vec3| -> V { if made_up { [v.x, v.y, v.z] } else { let v = q.conj().rotate_vec(v); spine.way([v.x, v.y, v.z]) } };
            let middle = |side: bool, skin: &[V]| -> V { let mine: Vec<usize> = (0..skin.len()).filter(|&i| left[i] == side && soft[i] > 0.6).collect(); std::array::from_fn(|c| mine.iter().map(|&i| skin[i][c]).sum::<f32>() / mine.len() as f32) };
            let ways: [Vec<V>; 2] = [false, true].map(|side| {
                let at = middle(side, &first);
                let targets: Vec<Vec3> = moves.iter().map(|(q, p)| { let v = if made_up { vec(at).add(Vec3::new(across[0] * p.x, across[1] * p.x, across[2] * p.x)) } else { let l = back.point(at); p.add(q.rotate_vec(vec(l))) }; v }).collect();
                let points: Vec<Vec3> = moves.iter().map(|(q, _)| to(q, front)).collect();
                crate::jiggle::swings_along(&targets, &points, &hers, 1.0).iter().zip(&moves).map(|(o, (q, _))| from(q, *o)).collect()
            });
            // Which of the bones hang on which side: by whose skin they move most.
            let whole = t.whole(&bones);
            let sides: Vec<bool> = swinging.iter().map(|&k| t.left_bone(k)).collect();
            let mut lines: [[Vec<f32>; 4]; 2] = Default::default();
            let mut sizes: [(f32, f32); 2] = [(9.0, -9.0); 2];
            let mut flesh = [[9.0, -9.0, 9.0, -9.0f32]; 2];
            let mut shape = [[1.0f32; 2]; 2];
            for f in 0..moves.len() {
                let mut b = bones.clone();
                for (&k, &side) in swinging.iter().zip(&sides) { (0..3).for_each(|c| b[k].0[3][c] += ways[usize::from(side)][f][c]); }
                t.frame(&b, Vec::new());
                let shown = t.shown();
                for side in 0..2 {
                    let d = sub(middle(side == 1, &shown), middle(side == 1, &first));
                    let w = ways[side][f];
                    [dot(w, across), dot(d, across), dot(w, up), dot(d, up)].iter().zip(&mut lines[side]).for_each(|(v, l)| l.push(v * 1e3));
                    if f > 5 {
                        let [now, held] = t.flesh_holds().map(|h| h[side] / whole[side] - 1.0);
                        flesh[side] = [flesh[side][0].min(now), flesh[side][1].max(now), flesh[side][2].min(held), flesh[side][3].max(held)];
                        let size = t.grown(&first, [up, front]).iter().sum::<f32>() / (whole[0] + whole[1]);
                        let mine: Vec<(V, V)> = (0..shown.len()).filter(|&i| left[i] == (side == 1) && soft[i] > 0.6).step_by(5).map(|i| (first[i], shown[i])).collect();
                        let [flat, .., long] = stretched(&mine);
                        shape[side] = [shape[side][0].min(flat), shape[side][1].max(long)];
                        sizes[side] = (sizes[side].0.min(size), sizes[side].1.max(size));
                    }
                }
            }
            if std::env::var("TRACE").is_ok() { for f in 12..70.min(moves.len()) { println!("DANCE f{f} body {:.0} bones {:.0?} skin {:.0?}", moves[f].1.x * 1e3, [lines[0][0][f], lines[1][0][f]], [lines[0][1][f], lines[1][1][f]]); } }
            for (side, l) in lines.iter().enumerate() {
                let span = |v: &[f32]| v[10..].iter().fold((9e9f32, -9e9f32), |a, v| (a.0.min(*v), a.1.max(*v)));
                // The shift in frames at which it follows best.
                let follows = |a: &[f32], b: &[f32]| (-3..12isize).map(|s| { let sum: f32 = (15..a.len() - 15).map(|i| a[i] * b[(i as isize + s) as usize]).sum(); (s, sum) }).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
                println!("DANCE {name} {}: bones sideways {:.0?} skin {:.0?} mm, {} frames later; up bones {:.0?} skin {:.0?}; size {:+.1}..{:+.1} %, flesh in it now and as the bones hold it {:+.1?} %, shape {:.2?}", ["L", "R"][side], span(&l[0]), span(&l[1]), follows(&l[0], &l[1]), span(&l[2]), span(&l[3]), sizes[side].0 * 100.0, sizes[side].1 * 100.0, flesh[side].map(|v| v * 100.0), shape[side]);
                // As large as it is all the way, and after a stop past it, back and still.
                let most = if made_up { 0.02 } else { 0.06 };
                assert!(sizes[side].0 > -most && sizes[side].1 < most, "{name}: it keeps its size, {:?}", sizes[side]);
                if name == "sway-stop" {
                    let (past, still) = (span(&l[1]), l[1][l[1].len() - 30..].iter().fold(0.0f32, |a, v| a.max(v.abs())));
                    assert!(past.0 < -20.0 && past.1 < 5.0 && still < 2.0, "{name}: it is left behind and comes back heavily, hardly past its place, {past:?} {still}");
                }
            }
        }
    }

    /// A garment as the game has it: `file;size word`.
    /// With TOP_PRESS_POSES too (a folder of `*.hands`: her hand bones in the game's own everyday poses, frame by frame,
    /// in the space of the spine bone her breasts hang from): size, arms and hands in each of them.
    #[test]
    fn soft_tissue_in_her_own_poses() {
        use crate::hand_contact::{PER_SIDE, PIECES};
        use crate::rva::Vec3;
        let (Ok(dir), Ok(file), Ok(poses)) = (std::env::var("TOP_PRESS_BODY"), std::env::var("TOP_PRESS_POSE"), std::env::var("TOP_PRESS_POSES")) else { return };
        let (rest, now) = pose(&file);
        let own = piece([0, 1, 2].map(|f| load(&std::fs::read(format!("{dir}/{}", FILES[f])).unwrap())));
        let all: Vec<_> = levels(&[own], &[]).into_iter().filter(|l| l.places.len() > 500).collect();
        // The bone her breasts hang from, which the poses are seen from.
        let spine = now.0[&crate::bones::joaat32("SKEL_Spine4")];
        let points = |file: String, many: usize| -> Vec<Vec<V>> {
            let v: Vec<f32> = std::fs::read(file).unwrap()[8..].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
            v.chunks_exact(many * 3).map(|f| f.chunks_exact(3).map(|p| spine.point([p[0], p[1], p[2]])).collect()).collect()
        };
        // `*.arms`: both her shoulders. Both hands from the elbow on, then those.
        let read = |name: &str| -> Vec<Vec<V>> {
            points(format!("{poses}/{name}.hands"), 2 * PER_SIDE).into_iter().zip(points(format!("{poses}/{name}.arms"), 2)).map(|(mut a, b)| { a.extend(b); a }).collect()
        };
        let hanging = read("aback")[0].clone();
        let only = std::env::var("ONLY").unwrap_or_default();
        // How many frames her arms take into the pose.
        let comes: f32 = std::env::var("COMES").ok().and_then(|c| c.parse().ok()).unwrap_or(8.0);
        let mut names: Vec<String> = std::fs::read_dir(&poses).unwrap().filter_map(|f| f.ok()?.file_name().to_str()?.strip_suffix(".hands").map(str::to_owned)).collect();
        names.sort();
        let mut wrong: Vec<String> = Vec::new();
        for name in names.iter().map(|n| &n[..]).filter(|n| only.strip_prefix('=').map_or(n.contains(&only), |o| *n == o)) {
            let clip = read(name);
            // TOP_PRESS_TOPS: under that top, only told.
            let mut t = soft::Trial::new(&all, Vec::new());
            let topped = std::env::var("TOP_PRESS_TOPS").ok().map(|top| {
                let made = garment(&std::fs::read(top).unwrap());
                let ease = shape::ease_of(&made);
                let mut cloth = shape::look(&made).1.unwrap();
                cloth.holds = shape::holds(ease, shape::has_band(&made), 1.0, shape::heavy(&made.points, &made.faces), shape::is_open(&made.points, &made.faces));
                let cloth = [cloth];
                let near = all.iter().find(|l| l.places.len() == t.places()).unwrap();
                let (_, cells, bends) = on_her(near.clone(), &cloth, &[], Some(&super::super::sits::Ways::new(&now, &rest, &[])));
                let field = near.kept(&Field::solve_for(&cloth[0].cells, 0.0, 1.81, ease), &cells, &bends);
                t = soft::Trial::new(&all, cells.clone());
                t.still = near.ways(&field, &cells, &bends);
                cells
            });
            let bones = t.bones(&rest, &now);
            let [up, front] = t.axes(&bones);
            let whole = t.whole(&bones);
            let mut ribs_at = 0.0f32;
            let (mut slowest, mut all_ms, mut old): (f32, f32, Vec<Vec<V>>) = (0.0, 0.0, Vec::new());
            println!("POSE {name}: {} frames, breasts of {:?} cm3", clip.len(), whole.map(|v| (v * 1e6).round()));
            let frames = 18 + clip.len() + 50;
            for f in 0..frames {
                // From hanging arms into the pose over a quarter of a second, and back out of it.
                let share = (f as f32 - 18.0 + comes).clamp(0.0, comes) / comes - (f as f32 - 18.0 - clip.len() as f32).clamp(0.0, 8.0) / 8.0;
                let at = &clip[f.saturating_sub(18).min(clip.len() - 1)];
                let at: Vec<Vec3> = hanging.iter().zip(at).map(|(a, b)| { let p: V = std::array::from_fn(|c| a[c] + (b[c] - a[c]) * share); Vec3::new(p[0], p[1], p[2]) }).collect();
                // As big as this many of the game's own: crossed arms make room (`arm_cross.rs`).
                let mut at = at;
                {
                    let size = std::env::var("SIZE").ok().and_then(|s| s.parse::<f32>().ok()).unwrap_or(1.81);
                    let of = |v: Vec3| [v.x, v.y, v.z];
                    let limbs: [crate::arm_cross::Limb; 2] = std::array::from_fn(|side| [of(at[2 * PER_SIDE + side]), of(at[side * PER_SIDE]), of(at[side * PER_SIDE + 1])]);
                    let across_by = crate::arm_cross::crossed(&limbs, up, front);
                    let new = crate::arm_cross::apart(&limbs, front, across_by, crate::arm_cross::room(size));
                    for side in 0..2 {
                        let went = sub(new[side][2], limbs[side][2]);
                        at[side * PER_SIDE] = Vec3::new(new[side][1][0], new[side][1][1], new[side][1][2]);
                        for k in 1..PER_SIDE { let h = &mut at[side * PER_SIDE + k]; *h = Vec3::new(h.x + went[0], h.y + went[1], h.z + went[2]); }
                    }
                }
                let mut hands = Vec::new();
                for side in 0..2 {
                    let mine: [Option<Vec3>; PER_SIDE] = std::array::from_fn(|k| Some(at[side * PER_SIDE + k]));
                    hands.extend(PIECES.iter().map(|p| { let (a, b) = (p.a.at(&mine).unwrap(), p.b.at(&mine).unwrap()); Some(([[a.x, a.y, a.z], [b.x, b.y, b.z]], p.r)) }));
                }
                let uppers: [Option<([V; 2], f32)>; 2] = std::array::from_fn(|side| { let (a, b) = (at[2 * PER_SIDE + side], at[side * PER_SIDE]); Some(([[a.x, a.y, a.z], [b.x, b.y, b.z]], 0.045)) });
                let start = std::time::Instant::now();
                t.uppers = uppers;
                let ways = t.frame(&bones, hands.clone()).2;
                let ms = start.elapsed().as_secs_f32() * 1e3;
                (slowest, all_ms) = (slowest.max(ms), all_ms + ms);
                if let Some(cells) = &topped {
                    let (shown, held, soft, ..) = t.skins();
                    if f == 10 || f > 40 && f % 40 == 18 {
                        let (wall, near) = (t.under().2, all.iter().find(|l| l.places.len() == ways.len()).unwrap());
                        let out: Vec<f32> = ways.iter().zip(&near.places).map(|(w, p)| dot(*w, p.1)).collect();
                        let through = (0..cells.len()).filter(|&i| cells[i].height.is_some()).map(|i| (out[i] - wall[i]) * 1e3).fold(f32::MIN, f32::max);
                        let mean = |w: V, of: &dyn Fn(usize) -> bool| { let g: Vec<usize> = (0..held.len()).filter(|&i| of(i)).collect(); g.iter().map(|&i| dot(sub(shown[i], held[i]), w)).sum::<f32>() * 1e3 / g.len().max(1) as f32 };
                        let tip = held.iter().zip(soft).filter(|(_, s)| **s > 0.6).map(|(p, _)| dot(*p, up)).fold(-9.0f32, f32::max);
                        let bare = |i: usize| cells[i].height.is_none() && soft[i] > 0.15 && dot(held[i], up) > tip - 0.05;
                        let under = |i: usize| cells[i].height.is_some() && soft[i] > 0.6;
                        let depths: Vec<f32> = (0..held.len()).filter(|&i| soft[i] > 0.3).map(|i| hands.iter().enumerate().filter(|(k, _)| PIECES[k % PIECES.len()].forearm).filter_map(|(_, h)| *h).map(|([a, b], r)| {
                            let l = sub(b, a);
                            let q = std::array::from_fn(|c| a[c] + l[c] * (dot(sub(shown[i], a), l) / dot(l, l).max(1e-9)).clamp(0.0, 1.0));
                            let d = sub(shown[i], q);
                            (r - dot(d, d).sqrt()) * 1e3
                        }).fold(-99.0f32, f32::max)).collect();
                        println!("TOPPED in her forearms: {} of {} places, over 8 mm {}, deepest {:.0} mm", depths.iter().filter(|d| **d > 0.0).count(), depths.len(), depths.iter().filter(|d| **d > 8.0).count(), depths.iter().fold(-99.0f32, |a, b| a.max(*b)));
                        println!("TOPPED {name} {f}: bare above up {:.0} forward {:.0} mm ({}), covered up {:.0} forward {:.0}, past the wall {through:.1}, size {:.0?} %", mean(up, &bare), mean(front, &bare), (0..held.len()).filter(|&i| bare(i)).count(), mean(up, &under), mean(front, &under), t.gone().iter().zip(&whole).map(|(g, w)| g / w * 100.0).collect::<Vec<_>>());
                    }
                    continue;
                }
                let (shown, held, soft, left, faces) = t.skins();
                if f == 5 {
                    for side in [false, true] {
                        let span = |w: V| (0..held.len()).filter(|&i| left[i] == side && soft[i] > 0.5).map(|i| dot(held[i], w)).fold((9.0f32, -9.0f32), |a, v| (a.0.min(v), a.1.max(v)));
                        let ribs: Vec<f32> = (0..held.len()).filter(|&i| left[i] == side && soft[i] > 0.02 && soft[i] < 0.2).map(|i| dot(held[i], front)).collect();
                        ribs_at = ribs.iter().sum::<f32>() / ribs.len() as f32;
                        println!("POSE   {} breast up {:.3?} forward {:.3?} ribs {:.3} up {up:.2?} front {front:.2?}", if side { "left" } else { "right" }, span(up), span(front), ribs.iter().sum::<f32>() / ribs.len() as f32);
                    }
                }
                // How far each breast is moved as a whole, up, forward and across, frame by frame.
                let middle = [true, false].map(|side| { let mine: Vec<usize> = (0..shown.len()).filter(|&i| left[i] == side && soft[i] > 0.6).collect(); let d = mine.iter().fold([0.0f32; 3], |a, &i| std::array::from_fn(|c| a[c] + shown[i][c] - held[i][c])); [up, front, cross(up, front)].map(|w| dot(d, w) / mine.len() as f32 * 1e3) });
                if std::env::var("TRACE").is_ok() {
                    let (off, on) = t.balls();
                    for (k, side) in [(0, 1), (1, 0)] { println!("TRACE {name} {f} {} over {:+.1} mean {:.0?} off {:.0?} on {:.2?} {:?} squeezed {:.2?} arms {:.2?}", ["R", "L"][k], t.grown(&held, [up, front])[side] / whole[side] * 100.0, middle[k], off[side].map(|v| v * 1e3), [on[0][side], on[1][side]], [t.meets()[0][side], t.meets()[1][side]], t.squeezed()[side], [t.seen()[0][side], t.seen()[1][side]]); }
                }
                if let Ok(to) = std::env::var("DUMP") && f == 18 + clip.len() * 3 / 5 {
                    let of = |all: &[V]| all.iter().flat_map(|p| [dot(*p, cross(up, front)), dot(*p, front), dot(*p, up)]).flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
                    let ways: Vec<V> = (0..shown.len()).map(|i| t.lain(i)).collect();
                    let info: Vec<V> = (0..shown.len()).map(|i| [soft[i], if left[i] { 1.0 } else { 0.0 }, t.stays(i)]).collect();
                    std::fs::write(format!("{to}/{name}.made"), (0..shown.len()).flat_map(|i| t.made(i)).flat_map(f32::to_le_bytes).collect::<Vec<u8>>()).unwrap();
                    std::fs::write(format!("{to}/{name}.dump"), [of(&held), of(&shown), of(&ways), info.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()].concat()).unwrap();
                    let parts: Vec<V> = hands.iter().flatten().map(|(e, r)| (*e, *r)).chain(uppers.iter().flatten().map(|(e, r)| (*e, *r))).flat_map(|(e, r)| [e[0], e[1], [r, 0.0, 0.0]]).collect();
                    std::fs::write(format!("{to}/{name}.parts"), parts.chunks(3).flat_map(|p| [of(&p[..2]), p[2].iter().flat_map(|v| v.to_le_bytes()).collect()].concat()).collect::<Vec<u8>>()).unwrap();
                    std::fs::write(format!("{to}/{name}.faces"), faces.iter().filter(|c| c.iter().all(|i| (*i as usize) < shown.len())).flatten().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
                }
                old.push(shown.clone());
                let step = clip.len() / 6;
                if ![14, 18, 22, 26, 30, frames - 1].contains(&f) && (f < 18 || (f - 18) % step != 0) { continue; }
                let (mut long_edges, mut edges) = (0, 0);
                for c in faces.iter().filter(|c| c.iter().all(|i| (*i as usize) < shown.len())) {
                    if soft[c[0] as usize] > 0.3 {
                        let len = |at: &[V]| { let d = sub(at[c[0] as usize], at[c[1] as usize]); dot(d, d).sqrt() };
                        edges += 1;
                        long_edges += usize::from(len(&shown) > 2.0 * len(held) + 0.001);
                    }
                }
                let mut told = String::new();
                for side in [true, false] {
                    let mine: Vec<usize> = (0..shown.len()).filter(|&i| left[i] == side && soft[i] > 0.3).collect();
                    // Skin in a hand or arm: how many places over 4 mm, and the deepest.
                    let depth = |i: usize| hands.iter().flatten().enumerate().map(|(k, (e, r))| {
                        let line = sub(e[1], e[0]);
                        let s = (dot(sub(shown[i], e[0]), line) / dot(line, line).max(1e-12)).clamp(0.0, 1.0);
                        let d: V = std::array::from_fn(|k| e[0][k] + line[k] * s - shown[i][k]);
                        (r - dot(d, d).sqrt(), k)
                    }).fold((0.0f32, 0), |a, b| if b.0 > a.0 { b } else { a });
                    let within: Vec<(f32, usize)> = mine.iter().map(|&i| depth(i)).filter(|d| d.0 > 0.004).collect();
                    let mut parts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
                    within.iter().for_each(|d| *parts.entry(format!("{}{}", if d.1 < PIECES.len() { "l" } else { "r" }, d.1 % PIECES.len())).or_default() += 1);
                    // Middle of an arm or hand under the skin: how many centimetres of it, and how far.
                    if std::env::var("CUT").is_ok_and(|c| c.parse() == Ok(f)) {
                        for &i in mine.iter().filter(|&&i| depth(i).0 > 0.012).step_by(5) {
                            let to = |p: V| [cross(up, front), front, up].map(|w| (dot(p, w) * 1e3).round());
                            println!("CUT in {:?} soft {:.2} held {:?} shown {:?} {}", depth(i), soft[i], to(held[i]), to(shown[i]), t.points(i));
                        }
                    }
                    let (mut buried, mut deepest, mut gaps, mut front_low) = (0, 0.0f32, Vec::new(), 9.0f32);
                    for (k, (e, r)) in hands.iter().flatten().enumerate() {
                        let line = sub(e[1], e[0]);
                        let many = (dot(line, line).sqrt() / 0.01).ceil() as usize;
                        for s in 0..many {
                            let p: V = std::array::from_fn(|c| e[0][c] + line[c] * (s as f32 + 0.5) / many as f32);
                            // Skin straight under the middle of an arm: it is wrapped in.
                            let side_way = cross(up, front);
                            let at = |i: u32| { let d = sub(shown[i as usize], p); [dot(d, side_way), dot(d, front), dot(d, up)] };
                            let under = faces.iter().filter(|c| c.iter().all(|i| (*i as usize) < shown.len() && left[*i as usize] == side) && soft[c[0] as usize] > 0.02).filter_map(|c| {
                                let [a, b, c] = c.map(at);
                                let area = |p: V, q: V| p[0] * q[1] - p[1] * q[0];
                                let (u, v, w) = (area(b, c), area(c, a), area(a, b));
                                if !((u > 0.0 && v > 0.0 && w > 0.0) || (u < 0.0 && v < 0.0 && w < 0.0)) { return None; }
                                Some((u * a[2] + v * b[2] + w * c[2]) / (u + v + w))
                            }).filter(|z| *z < 0.0).fold(-9.0f32, f32::max);
                            if under > -0.3 { buried += 1; deepest = deepest.max(-under); }
                            if k % PIECES.len() != 0 { continue; }
                            let above = mine.iter().map(|&i| sub(shown[i], p)).filter(|d| dot(*d, side_way).abs() < 0.01 && dot(*d, front).abs() < *r && dot(*d, up) > 0.0).map(|d| dot(d, up) - r).fold(9.0f32, f32::min);
                            if above < 0.08 { gaps.push(above * 1e3); }
                            front_low = mine.iter().map(|&i| sub(shown[i], p)).filter(|d| dot(*d, side_way).abs() < 0.01 && dot(*d, front) > *r + 0.01).map(|d| dot(d, up) - r).fold(front_low, f32::min);
                        }
                    }
                    gaps.sort_unstable_by(f32::total_cmp);
                    let back = old.len().saturating_sub(16);
                    let mut moved: Vec<f32> = mine.iter().map(|&i| { let d = sub(shown[i], old[back][i]); dot(d, d).sqrt() * 1e3 }).collect();
                    moved.sort_unstable_by(f32::total_cmp);
                    let deep = mine.iter().map(|&i| dot(shown[i], front)).fold(-9.0f32, f32::max) - mine.iter().map(|&i| dot(held[i], front)).fold(-9.0f32, f32::max);
                    if f > 40 && f < 18 + clip.len() {
                        let size = t.gone()[usize::from(side)] / whole[usize::from(side)];
                        // An arm under it and one before it, or both hands coming and going past it, leave it less room.
                        let least = match name { "worried" | "crossidle" => 0.15, "stretcharms" | "stretcharmsmed" | "stretcharmslo" => 0.10, _ => 0.05 };
                        if !(size.abs() < least) { wrong.push(format!("{name} {f}: each breast keeps its size, {size:.2}")); }
                        if name == "armscrossed" {
                            // Round from her upper chest on, down to the arm: no dip behind a front that hangs in the air.
                            let line: Vec<f32> = (0..7).map(|k| 0.02 * k as f32).map(|y| mine.iter().filter(|&&i| (dot(shown[i], front) - y).abs() < 0.01).map(|&i| dot(shown[i], up)).fold(-9.0f32, f32::max)).collect();
                            let was = mine.iter().map(|&i| dot(held[i], up)).fold(-9.0f32, f32::max);
                            if !(line.windows(2).all(|w| w[1] < w[0] + 0.004)) { wrong.push(format!("{name} {f}: no dip on top, {line:.3?}")); }
                            if !(line[0] > was + 0.015) { wrong.push(format!("{name} {f}: it fills her upper chest, {:.3} after {was:.3}", line[0])); }
                            if !(deep < 0.040) { wrong.push(format!("{name} {f}: its front stays near her, {deep:.3}")); }
                        }
                        if !(clip.len() != 121 || name == "ill" || moved[moved.len() / 2] < 7.0) { wrong.push(format!("{name} {f}: it lies still on arms that rest")); }
                    }
                    // How far her skin goes out to the side past where it was, and its outermost place.
                    let out_way = cross(up, front).map(|v| if (dot(sub(held[mine[0]], held[(0..left.len()).find(|&i| left[i] != side && soft[i] > 0.3).unwrap()]), cross(up, front))) > 0.0 { v } else { -v });
                    let wide = mine.iter().map(|&i| dot(shown[i], out_way)).fold(-9.0f32, f32::max) - mine.iter().map(|&i| dot(held[i], out_way)).fold(-9.0f32, f32::max);
                    told += &format!(" | side {:+.0}", wide * 1e3);
                    let tall = mine.iter().map(|&i| dot(held[i], up)).fold((9.0f32, -9.0f32), |a, v| (a.0.min(v), a.1.max(v)));
                    let high = |i: usize| (dot(held[i], up) - tall.0) / (tall.1 - tall.0);
                    let low: Vec<usize> = mine.iter().copied().filter(|&i| soft[i] > 0.5 && high(i) < 0.6).collect();
                    let [flat, .., long] = stretched(&low.iter().map(|&i| (held[i], shown[i])).collect::<Vec<_>>());
                    let bulge = mine.iter().filter(|&&i| high(i) > 0.8).map(|&i| dot(sub(shown[i], held[i]), front)).fold(-9.0f32, f32::max);
                    // In or behind her upper arm, and not only because the bones hold it there.
                    let (e, r) = uppers[usize::from(side)].unwrap();
                    let line = sub(e[1], e[0]);
                    let behind = |p: V| {
                        let t = dot(sub(p, e[0]), line) / dot(line, line);
                        let d = sub(p, std::array::from_fn(|k| e[0][k] + line[k] * t.clamp(0.0, 1.0)));
                        t > 0.35 && (dot(d, d).sqrt() < r - 0.006 || t < 1.0 && dot(d, out_way) > 0.0 && dot(d, front) < 0.0)
                    };
                    let gap: Vec<usize> = mine.iter().copied().filter(|&i| behind(shown[i]) && !behind(held[i])).collect();
                    let through = gap.iter().map(|&i| {
                        let t = (dot(sub(shown[i], e[0]), line) / dot(line, line)).clamp(0.0, 1.0);
                        let d = sub(shown[i], std::array::from_fn(|k| e[0][k] + line[k] * t));
                        (r - dot(d, d).sqrt()).max(r + dot(d, out_way))
                    }).fold(0.0f32, f32::max);
                    let gap = gap.len();
                    let (off, on) = t.balls();
                    told += &format!(" off {:.0?} on {:.0?}", off[usize::from(side)].map(|v| v * 1e3), [on[0][usize::from(side)], on[1][usize::from(side)]]);
                    if f > 40 && f < 18 + clip.len() {
                        let mut must = |holds: bool, what: String| if !holds { wrong.push(format!("{name} {f}: {what}")) };
                        must(flat > 0.58, format!("the ball in it stays a ball, {flat:.2}"));
                        // Arms stretched across her chest press her against the inside of that arm itself.
                        // On crossed arms she spreads out before them: a little of her side is inside the upper arm, never through it.
                        let crossed = on[0][usize::from(side)].min(on[1][usize::from(side)]) > 0.5;
                        must(through < if crossed { 0.060 } else { 0.040 } || name.starts_with("stretcharms"), format!("nothing comes through her upper arm, {through:.3}"));
                        // The arms come to rest before her breasts: they stay beneath them.
                        must(name != "notme" || on[0][usize::from(side)].max(on[1][usize::from(side)]) < 0.5, "it stays under the arm".into());
                        // It lies on them and its front hangs over, it does not stand up behind them.
                        must(name != "crossidle" || !(180..=260).contains(&f) || front_low < 0.012, format!("it lies on her arms, {front_low:.3}"));
                        // An arm before it only dents it.
                        must(on[0][usize::from(side)].max(on[1][usize::from(side)]) > 0.0 || bulge < 0.020, format!("no bulge over an arm in front, {bulge:.3}"));
                        must(wide < if crossed { 0.045 } else { 0.025 }, format!("not out to her side, {wide:.3}"));
                    }
                    told += &format!(" ball {flat:.2} to {long:.2} top {:+.0} gap {gap} through {:.0}", bulge * 1e3, through * 1e3);
                    told += &format!(" | {} size {:+.0}% in it {} {parts:?} ({:.0} mm) wrapped {buried} cm ({:.0}) gap {:.0?} front low {:.0} tip {:+.0} moved {:.0}/{:.0}", if side { "R" } else { "L" }, t.gone()[usize::from(side)] / whole[usize::from(side)] * 100.0, within.len(), within.iter().map(|d| d.0).fold(0.0, f32::max) * 1e3, deepest * 1e3, gaps.get(gaps.len() / 2), front_low.min(0.999) * 1e3, deep * 1e3, moved[moved.len() / 2], moved[moved.len() * 99 / 100]);
                }
                // Cross sections: what of her skin is at each depth, in the middle of each breast, in millimetres.
                if std::env::var("CUT").is_ok_and(|c| c.parse() == Ok(f)) {
                    println!("CUT {}", t.size());
                    let mut bins: std::collections::BTreeMap<[i32; 3], usize> = std::collections::BTreeMap::new();
                    for q in t.seen_creases(front, ribs_at + 0.05) { *bins.entry([cross(up, front), front, up].map(|w| (dot(q, w) / 0.03).floor() as i32 * 30)).or_default() += 1; }
                    let mut bins: Vec<_> = bins.into_iter().collect();
                    bins.sort_by_key(|b| std::cmp::Reverse(b.1));
                    let mut far: std::collections::BTreeMap<[i32; 3], (usize, f32)> = std::collections::BTreeMap::new();
                    for c in faces.iter().filter(|c| c.iter().all(|i| (*i as usize) < shown.len())) {
                        for k in 0..3 {
                            let (a, b) = (c[k] as usize, c[(k + 1) % 3] as usize);
                            let len = |at: &[V]| { let d = sub(at[a], at[b]); dot(d, d).sqrt() };
                            let by = len(&shown) / (len(held) + 0.001);
                            if by > 2.5 { let e = far.entry([cross(up, front), front, up].map(|w| (dot(shown[a], w) / 0.03).floor() as i32 * 30)).or_default(); *e = (e.0 + 1, e.1.max(by)); }
                        }
                    }
                    let mut far: Vec<_> = far.into_iter().collect();
                    far.sort_by_key(|b| std::cmp::Reverse(b.1.0));
                    println!("CUT stretched (across, forward, up): {:.1?}", &far[..far.len().min(24)]);
                    println!("CUT creases seen (across, forward, up): {:?}", &bins[..bins.len().min(24)]);
                    let side_way = cross(up, front);
                    // Between her breasts: how far forward her skin is right at the middle, and beside it, held and shown.
                    let mid = (0..shown.len()).filter(|&i| t.made(i)[0].abs() < 0.004 && soft[i] >= 0.0).map(|i| dot(held[i], side_way)).fold((9.0f32, -9.0f32), |a, v| (a.0.min(v), a.1.max(v)));
                    let mid = 0.5 * (mid.0 + mid.1);
                    for z in (100..=380).step_by(20) {
                        let line = |at: &[V]| -> Vec<i32> { [0.0f32, 0.015, 0.03, 0.05, 0.07].iter().map(|x| { let mut best = -9.0f32; for i in 0..shown.len() { if (dot(at[i], up) - z as f32 * 1e-3).abs() < 0.010 && ((dot(at[i], side_way) - mid).abs() - x).abs() < 0.006 { best = best.max(dot(at[i], front)); } } (best * 1e3) as i32 }).collect() };
                        println!("CUT valley up {z}: held {:?} shown {:?}", line(held), line(&shown));
                    }
                    let web: Vec<String> = (0..shown.len()).filter(|&i| t.made(i)[0].abs() < 0.003).step_by(3).map(|i| { let d = sub(shown[i], held[i]); format!("{:.0}:{:.0}/{:.0} s{:.2}", dot(held[i], up) * 1e3, dot(d, front) * 1e3, dot(d, up) * 1e3, soft[i]) }).collect();
                    println!("CUT web {}", web.join("  "));
                    for side in [true, false] {
                        let mine = || (0..shown.len()).filter(|&i| left[i] == side && soft[i] > 0.5).map(|i| dot(held[i], side_way));
                        let (lo, hi) = (mine().fold(9.0, f32::min), mine().fold(-9.0, f32::max));
                        for part in [0.3, 0.5, 0.7f32] {
                            let x = lo + (hi - lo) * part;
                            println!("CUT {} at {part}", if side { "left" } else { "right" });
                            for (e, r) in hands.iter().flatten() {
                                let (a, b) = (dot(e[0], side_way) - x, dot(e[1], side_way) - x);
                                if a * b < 0.0 { let p: V = std::array::from_fn(|c| e[0][c] + (e[1][c] - e[0][c]) * a / (a - b)); println!("CUT   arm at forward {:.0} up {:.0} r {:.0}", dot(p, front) * 1e3, dot(p, up) * 1e3, r * 1e3); }
                            }
                            for (what, at) in [("held", held), ("goal", &t.belongs()[..]), ("shown", &shown[..])] {
                                let mut bins: std::collections::BTreeMap<i32, Vec<i32>> = std::collections::BTreeMap::new();
                                for c in faces.iter().filter(|c| c.iter().all(|i| (*i as usize) < shown.len() && left[*i as usize] == side) && soft[c[0] as usize] > 0.0) {
                                    for k in 0..3 {
                                        let (p, q) = (at[c[k] as usize], at[c[(k + 1) % 3] as usize]);
                                        let (a, b) = (dot(p, side_way) - x, dot(q, side_way) - x);
                                        if a < 0.0 && b >= 0.0 { let m: V = std::array::from_fn(|c| p[c] + (q[c] - p[c]) * a / (a - b)); bins.entry((dot(m, front) * 1e3 / 15.0).floor() as i32).or_default().push((dot(m, up) * 1e3) as i32); }
                                    }
                                }
                                println!("CUT   {what} {}", bins.into_iter().map(|(y, mut z)| { z.sort_unstable(); let mut runs: Vec<(i32, i32)> = Vec::new(); for v in z { match runs.last_mut() { Some(r) if v - r.1 < 16 => r.1 = v, _ => runs.push((v, v)) } } format!("{}:{}", y * 15, runs.iter().map(|r| if r.0 == r.1 { r.0.to_string() } else { format!("{}-{}", r.0, r.1) }).collect::<Vec<_>>().join("/")) }).collect::<Vec<_>>().join("  "));
                            }
                        }
                    }
                }
                let creases = t.creases(front, ribs_at + 0.05);
                if f > 40 && f < 18 + clip.len() && creases[0] > 450 { wrong.push(format!("{name} {f}: fat does not fold like cloth, {creases:?}")); }
                println!("POSE {f:3}{told} | long {long_edges} of {edges} creases {creases:?}");
            }
            if name == "armscrossed" {
                // The arms let go: down fast, past its place and back once, then still.
                let (_, held, soft, _, _) = t.skins();
                let tip = (0..held.len()).filter(|&i| soft[i] > 0.6).map(|i| dot(held[i], front)).fold(-9.0f32, f32::max);
                let ahead: Vec<usize> = (0..held.len()).filter(|&i| soft[i] > 0.6 && dot(held[i], front) > tip - 0.06).collect();
                let high: Vec<f32> = old[17 + clip.len()..].iter().map(|s| ahead.iter().map(|&i| dot(sub(s[i], held[i]), up)).sum::<f32>() / ahead.len() as f32).collect();
                let down = high.iter().position(|h| *h < 0.0).unwrap();
                let past = high.iter().copied().fold(9.0f32, f32::min);
                let again = high[down..].iter().position(|h| *h > 0.0).map_or(0.0, |k| high[down + k..].iter().copied().fold(0.0, f32::max));
                let still = high.iter().rposition(|h| h.abs() > 0.002).unwrap() + 1;
                println!("POSE let go {:.0?}: from {:.0} mm down in {down} frames, {:.1} past, {:.1} back up, within 2 mm after {still}", high.iter().map(|h| h * 1e3).collect::<Vec<_>>(), high[0] * 1e3, -past * 1e3, again * 1e3);
                assert!(high[0] > 0.02 && down < 10 && (-0.03..-0.004).contains(&past) && again < 0.008 && still < 20, "it drops, bounces once and settles");
            }
            println!("POSE {name}: slowest {slowest:.1} ms, {:.1} on average, at rest again {}", all_ms / frames as f32, !t.is_moving());
        }
        assert!(wrong.is_empty(), "{} wrong: {:#?}", wrong.len(), wrong);
    }

    fn raw(line: &str) -> Piece {
        let (file, size) = line.split_once(';').unwrap();
        let mut b = vec![0u8; 16];
        b[8..12].copy_from_slice(&size.parse::<u32>().unwrap().to_le_bytes());
        b.extend(std::fs::read(file).unwrap());
        piece([0, load(&b), 0])
    }

    /// A garment: number of points, number of faces, points, faces.
    fn garment(b: &[u8]) -> Mesh {
        let word = |i: usize| u32::from_le_bytes(b[4 * i..4 * i + 4].try_into().unwrap());
        let n = word(0) as usize;
        Mesh {
            points: (0..n).map(|i| std::array::from_fn(|k| f32::from_bits(word(2 + 3 * i + k)))).collect(),
            faces: (0..word(1) as usize).map(|i| std::array::from_fn(|k| word(2 + 3 * n + 3 * i + k))).collect(),
            ..Mesh::default()
        }
    }

    fn piece(words: [usize; 3]) -> Piece {
        let mut p = [0u64; super::super::PIECE_WORDS];
        DRAWABLES.iter().zip(words).for_each(|(&w, at)| p[w] = at as u64);
        p
    }

    /// Blocks of memory as they were in the game, for the pieces of skin that lie on her: three words that lead to the
    /// drawables, then `address, length, bytes`. Never freed.
    fn blocks(b: &[u8]) -> Piece {
        let word = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        let (mut o, mut all) = (24, Vec::new());
        while o < b.len() {
            let (at, len) = (word(o), word(o + 8) as usize);
            let mut words: Vec<u64> = b[o + 16..o + 16 + len].chunks(8).map(|c| { let mut w = [0u8; 8]; w[..c.len()].copy_from_slice(c); u64::from_le_bytes(w) }).collect();
            words.push(0);
            all.push((at, len as u64, Box::leak(words.into_boxed_slice())));
            o += 16 + len;
        }
        let places: Vec<(u64, u64, u64)> = all.iter().map(|(at, len, w)| (*at, *len, w.as_ptr() as u64)).collect();
        let new = |w: u64| places.iter().find(|(at, len, _)| (*at..at + len).contains(&w)).map(|(at, _, to)| to + w - at);
        for w in all.iter_mut().flat_map(|a| a.2.iter_mut()) {
            *w = new(*w).unwrap_or(*w);
        }
        piece([8, 16, 0].map(|o| new(word(o)).unwrap() as usize))
    }

    unsafe extern "system" fn filled(_: *const [u64; 3], _: usize, _: usize) {}

    /// With TOP_PRESS_BODY, TOP_PRESS_POSE and TOP_PRESS_TOPS: her breasts swing as in a run inside each of these, as ogc-cloth
    /// holds them. What is under the cloth stays in it, a tight one lets it move by millimetres, and what is bare swings as bare.
    #[test]
    fn her_breasts_live_inside_her_clothes() {
        let (Ok(dir), Ok(file), Ok(tops)) = (std::env::var("TOP_PRESS_BODY"), std::env::var("TOP_PRESS_POSE"), std::env::var("TOP_PRESS_TOPS")) else { return };
        let var = |n: &str, or: f32| std::env::var(n).ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(or);
        let (rest, now) = pose(&file);
        let own = piece([0, 1, 2].map(|f| load(&std::fs::read(format!("{dir}/{}", FILES[f])).unwrap())));
        let all: Vec<_> = levels(&[own], &[]).into_iter().filter(|l| l.places.len() > 500).collect();
        let shown = var("TOP_PRESS_FIT", 1.0);
        let run = |t: &mut soft::Trial, kept: f32| {
            let bones = t.bones(&rest, &now);
            let [up, _] = t.axes(&bones);
            let swinging = t.swinging();
            for _ in 0..3 { t.frame(&bones, Vec::new()); }
            let own = t.skins().0;
            let mut seen = vec![[0.0f32; 2]; own.len()];
            let mut out = vec![0.0f32; own.len()];
            let mut ends: [(f32, Vec<V>); 2] = [(f32::MAX, Vec::new()), (f32::MAX, Vec::new())];
            for f in 0..75 {
                let by = 0.03 * (1.8 * std::f32::consts::TAU * f as f32 / 30.0).sin();
                let mut b = bones.clone();
                swinging.iter().for_each(|&k| (0..3).for_each(|c| b[k].0[3][c] += by * (1.0 - kept) * up[c]));
                t.kept = [up.map(|v| v * by * kept); 2];
                t.swung = ([up.map(|v| v * by); 2], 1.0);
                let ways = t.frame(&b, Vec::new()).2;
                if f < 20 { continue }
                let shown = t.skins().0;
                let high = (0..own.len()).map(|i| dot(sub(shown[i], own[i]), up)).sum::<f32>();
                for (end, high) in ends.iter_mut().zip([high, -high]) { if high < end.0 { *end = (high, ways.clone()) } }
                for i in 0..own.len() {
                    let v = dot(sub(shown[i], own[i]), up) * 1e3;
                    seen[i] = [seen[i][0].min(v), seen[i][1].max(v)];
                    out[i] = out[i].max(dot(ways[i], all.iter().find(|l| l.places.len() == own.len()).unwrap().places[i].1));
                }
            }
            (seen.iter().map(|s| s[1] - s[0]).collect::<Vec<f32>>(), out, ends.map(|e| e.1))
        };
        let mut nude = soft::Trial::new(&all, Vec::new());
        let (free, ..) = run(&mut nude, 0.0);
        let soft = nude.skins().2.to_vec();
        let near = all.iter().find(|l| l.places.len() == free.len()).unwrap();
        for top in tops.split(';') {
            let name = top.rsplit('/').next().unwrap();
            let made = garment(&std::fs::read(top).unwrap());
            let ease = shape::ease_of(&made);
            let (points, band) = (made.points.clone(), shape::has_band(&made));
            let made = if shown == 1.0 { made } else { made.sized(shown) };
            let Some(mut cloth) = shape::look(&made).1 else { println!("LIVE {name}: not over the breasts"); continue };
            let heavy = shape::heavy(&points, &made.faces);
            let open = shape::is_open(&points, &made.faces);
            cloth.holds = shape::holds(ease, band, shown, heavy, open);
            let holds = cloth.holds;
            let cloth = [cloth];
            let (_, cells, bends) = on_her(near.clone(), &cloth, &[], Some(&super::super::sits::Ways::new(&now, &rest, &[])));
            let field = Field::solve_for(&cloth[0].cells, ((1.0 - shown) / 0.2).clamp(0.0, 2.5), 1.81, ease.map(|e| shape::ease_in(e, shown)));
            println!("LIVE {name}: bones go {:?} PU {:.1} {:.1} {:.1}", field.press(1.81).way.map(|w| w.map(|v| (v * 1e4).round() / 10.0)), { let w = field.press(1.81).way[0]; let t = shape::to_parent()[0]; let b = |k: usize| (0..3).map(|r| t[r][k] * w[r]).sum::<f32>() * 1e3; -b(0) }, { let w = field.press(1.81).way[0]; let t = shape::to_parent()[0]; (0..3).map(|r| t[r][1] * w[r]).sum::<f32>() * 1e3 }, { let w = field.press(1.81).way[0]; let t = shape::to_parent()[0]; (0..3).map(|r| t[r][2] * w[r]).sum::<f32>() * 1e3 });
            // As the game does it.
            let field = { let mut f = field; f.swell(near.spots_of(&cells, &bends)); f };
            let field = near.kept(&field, &cells, &bends);
            println!("LIVE {name}: swells {:.3?}", field.swells());
            let mut t = soft::Trial::new(&all, cells.clone());
            t.still = near.ways(&field, &cells, &bends);
            for _ in 0..2 { let b = t.bones(&rest, &now); t.frame(&b, Vec::new()); }
            let kept = soft::kept_of(t.under().0, var("IN_TOP", 1.0)).0;
            let (moves, out, ends) = run(&mut t, kept);
            // LIVE_OUT=folder: her skin at both ends of the swing, for ogc-cloth's replay.
            if let Ok(dir) = std::env::var("LIVE_OUT") {
                for (end, how) in ends.iter().zip(["lo", "hi"]) {
                    let b: Vec<u8> = near.places.iter().zip(end).zip(&t.still).flat_map(|((p, w), s)| p.0.into_iter().chain((0..3).map(|c| w[c] + s[c]).collect::<Vec<f32>>())).flat_map(f32::to_le_bytes).collect();
                    std::fs::write(format!("{dir}/{name}.{how}"), b).unwrap();
                }
            }
            let mean = |of: &dyn Fn(usize) -> bool, w: &[f32]| { let g: Vec<usize> = (0..w.len()).filter(|&i| soft[i] > 0.6 && of(i)).collect(); (g.iter().map(|&i| w[i]).sum::<f32>() / g.len().max(1) as f32, g.len()) };
            let under = |i: usize| cells[i].height.is_some();
            let bare = |i: usize| cells[i].height.is_none() && cells[i].edge > 0.024;
            let through = (0..out.len()).filter(|&i| under(i)).map(|i| (out[i] - t.under().2[i]) * 1e3).fold(f32::MIN, f32::max);
            println!("LIVE {name}: heavy {heavy:.2} open {open} ease {:.1} holds {holds:.2}, bones less by {:.2} | covered {:.1?} mm, bare there {:.1} | bare {:.1?}, naked {:.1} | past the wall {through:.1} mm, wall {:.1} on average", ease.map_or(-1.0, |e| e * 1e3), t.under().0, mean(&under, &moves), mean(&under, &free).0, mean(&bare, &moves), mean(&bare, &free).0, mean(&under, t.under().2).0 * 1e3);
            let upper = |i: usize| bare(i) && near.places[i].0[2] > 0.25;
            println!("LIVE {name}: bare above the top {:.1?} mm, naked {:.1}", mean(&upper, &moves), mean(&upper, &free).0);
            assert!(through < 0.5, "{name}: her skin stays in the cloth, {through:.1} mm");
            // What a top keeps from the left breast's bones goes to the left breast.
            if holds >= 0.0 {
                assert!(rest.0[&crate::bones::joaat32("SEC_L_Mid_Breast")].0[3][0] > 0.03 && rest.0[&crate::bones::joaat32("SEC_R_Mid_Breast")].0[3][0] < -0.03, "her left is at positive x");
                let bones = t.bones(&rest, &now);
                for _ in 0..30 { t.kept = [[0.0; 3]; 2]; t.frame(&bones, Vec::new()); }
                let still = t.skins().0;
                for _ in 0..10 { t.kept = [[0.0, 0.0, 0.03], [0.0; 3]]; t.frame(&bones, Vec::new()); }
                let moved = t.skins().0;
                let sides = t.skins().3.to_vec();
                    let hers = t.swinging().into_iter().find(|&k| t.bone_name(k) == crate::bones::joaat32("SEC_L_Mid_Breast")).unwrap();
                    let hers = t.left_bone(hers);
                    println!("LIVE her left bone holds the skin at negative x: {hers}");
                    let far = |left: bool| (0..still.len()).filter(|&i| soft[i] > 0.6 && (sides[i] == hers) == left).map(|i| { let d = sub(moved[i], still[i]); dot(d, d).sqrt() * 1e3 }).fold(0.0f32, f32::max);
                println!("LIVE kept from the left bones: left {:.1} mm, right {:.1}", far(true), far(false));
                assert!(far(true) > 4.0 * far(false) || far(true) < 0.5, "a top all over her that holds gets none");
            }
        }
    }

    /// With TOP_PRESS_BODY (folder of the three files) and TOP_PRESS_TOPS (garments written by tools/export.py, by `;`): her real body under
    /// real tops. The files are the game's, so they are not part of the source.
#[test]
    fn real_body_under_real_tops() {
        let (Ok(dir), Ok(tops)) = (std::env::var("TOP_PRESS_BODY"), std::env::var("TOP_PRESS_TOPS")) else { return };
        let body = |f: usize| load(&std::fs::read(format!("{dir}/{}", FILES[f])).unwrap());
        // Middle, near, far, as in a piece.
        let own = piece([body(0), body(1), body(2)]);
        let ways = std::env::var("TOP_PRESS_POSE").ok().map(|f| { let (rest, now) = pose(&f); super::super::sits::Ways::new(&now, &rest, &[]) });
        // TOP_PRESS_ALONE: as without ogc-cloth. A list of the garments as the game has them: `file;size word`, one a line.
        let alone = std::env::var("TOP_PRESS_ALONE").ok().map(|f| { let (rest, now) = pose(&std::env::var("TOP_PRESS_POSE").unwrap()); (std::fs::read_to_string(f).unwrap(), rest, now) });
        let lies = |top: &str| alone.as_ref().map(|(list, rest, now)| {
            let (made, at) = super::super::mesh_of(&raw(list.lines().find(|l| l.contains(&format!("{}.zdd", top.rsplit('/').next().unwrap()))).expect(top))).unwrap();
            vec![(super::super::sits::posed(&made, &super::super::sits::Ways::new(now, rest, &super::super::sits::brought(at))).unwrap(), made.faces)]
        });
        let mut base = vec![0u64; 8];
        (0..8).for_each(|i| base[i] = 1);
        for top in tops.split(';') {
            let mut made = garment(&std::fs::read(top).unwrap());
            let ease = shape::ease_of(&made).filter(|_| alone.is_none());
            println!("{} EASE {:.1}", top.rsplit('/').next().unwrap(), ease.map_or(-1.0, |e| e * 1e3));
            if let Some(size) = std::env::var("TOP_PRESS_FIT").ok().and_then(|t| t.parse().ok()).filter(|s: &f32| *s != 1.0) {
                let small = made.sized(size);
                let fit = super::super::fit::Fit::new(&made.points, &made.faces, size);
                let long = |p: &[V], (a, b): (u32, u32)| { let l = sub(p[a as usize], p[b as usize]); dot(l, l).sqrt() };
                let mut by: Vec<f32> = made.faces.iter().flat_map(|f| [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])]).filter(|l| made.points[l.0 as usize] != small.points[l.0 as usize] && long(&made.points, *l) > 0.004).map(|l| long(&small.points, l) / long(&made.points, l)).collect();
                by.sort_by(f32::total_cmp);
                let at = |q: f32| by.get((by.len() as f32 * q) as usize).copied().unwrap_or(1.0);
                println!("{} FIT edge {:.0} down {:.0} low {:.0} up {:.0} narrow {:.3} | lines {:.2} {:.2} .. {:.2} {:.2}", top.rsplit('/').next().unwrap(), fit.edge * 1e3, fit.down * 1e3, fit.low * 1e3, fit.up * 1e3, fit.narrow, at(0.0), at(0.02), at(0.98), at(0.9999));
                made = small;
            }
            // TOP_PRESS_SITS: the same garments as they lie on her in a pose (tools/pull.py).
            if let Ok(dir) = std::env::var("TOP_PRESS_SITS") {
                made = made.sits(garment(&std::fs::read(format!("{dir}/{}", top.rsplit('/').next().unwrap())).unwrap()).points);
            }
            // TOP_PRESS_ENDS: where ogc-cloth has them, from the test above.
            if let Ok(dir) = std::env::var("TOP_PRESS_ENDS") {
                let b = std::fs::read(format!("{dir}/{}", top.rsplit('/').next().unwrap())).unwrap();
                made.lifted = b.chunks_exact(12).map(|p| std::array::from_fn(|k| f32::from_le_bytes(p[4 * k..4 * k + 4].try_into().unwrap()))).collect();
            }
            let Some(cloth) = shape::look(&made).1 else { println!("{top}: not over the breasts"); continue };
            let cloth = [cloth];
            let tight = std::env::var("TOP_PRESS_TIGHT").ok().and_then(|t| t.parse().ok()).unwrap_or(1.0);
            let size = std::env::var("TOP_PRESS_SIZE").ok().and_then(|t| t.parse().ok()).unwrap_or(2.1);
            let start = std::time::Instant::now();
            let mut field = Field::solve_for(&cloth[0].cells, tight, size, ease).alone(alone.is_some());
            println!("{} SOLVE {:.0} us", top.rsplit('/').next().unwrap(), start.elapsed().as_secs_f64() * 1e6);
            let lies = lies(top);
            let on = |l: &Arc<Level>, cloth: &[shape::Cloth]| on_her(l.clone(), cloth, lies.as_deref().unwrap_or(&[]), ways.as_ref());
            let start = std::time::Instant::now();
            let levels = levels(&[own], &[]);
            let read = start.elapsed();
            let (_, over, bends) = on(levels.iter().find(|l| l.middle).unwrap(), &cloth);
            let start = std::time::Instant::now();
            field.swell(levels.iter().find(|l| l.middle).unwrap().spots_of(&over, &bends));
            // What is asked for, and what is made of it so that her breasts stay as large as they are.
            let asked = field;
            let mid = levels.iter().max_by_key(|l| l.places.len()).unwrap();
            let (_, over, bends) = on(mid, &cloth);
            let field = mid.kept(&asked, &over, &bends);
            // A little way out: as much larger as her skin is large times that way.
            let little: Vec<V> = mid.out.iter().zip(&mid.held).map(|(o, h)| o.map(|v| v * 1e-4 * h.gives)).collect();
            let (told, want) = (mid.grows(&little), mid.areas.iter().zip(&mid.places).zip(&mid.held).zip(&mid.out).map(|(((a, p), h), o)| a * h.gives * 1e-4 * dot(*o, p.1)).sum::<f32>());
            assert!((told[0] + told[1] - want).abs() < want * 0.1, "{told:?} {want}");
            println!("{} GROWS cm3 {:?} -> {:?}", top.rsplit('/').next().unwrap(), mid.grows(&mid.ways(&asked, &over, &bends)).map(|v| (v * 1e6) as i32), mid.grows(&mid.ways(&field, &over, &bends)).map(|v| (v * 1e6) as i32));
            println!("{} SWELL {:?} {:.0} us", top.rsplit('/').next().unwrap(), field.swells(), start.elapsed().as_secs_f64() * 1e6);
            assert_eq!(levels.len(), 4, "every level of detail");
            assert_eq!(levels.iter().filter(|l| l.middle).count(), 1);
            let mut line = String::new();
            for l in &levels {
                let (_, cells, bends) = on(l, &cloth);
                let way = l.ways(&field, &cells, &bends);
                let t = std::time::Instant::now();
                let words = l.shaped(&way, &l.bent(&way));
                let took = t.elapsed();
                let (deep, out) = way.iter().zip(&l.places).map(|(w, p)| dot(*w, p.1)).fold((0.0f32, 0.0f32), |a, w| (a.0.min(w), a.1.max(w)));
                assert!(way.iter().flatten().all(|w| w.is_finite()) && deep >= if alone.is_some() { -0.06 } else { -0.035 } && out <= 0.055, "left: {top} deep {deep} out {out}");
                // What is in the words is what was asked for, and no normal turns over.
                let dir = |w: &Words, i: usize| normal(w.normals[i]);
                let same = l.shaped(&vec![[0.0; 3]; way.len()], &vec![[0.0; 12]; way.len()]);
                assert!(same.points == l.own && same.normals == l.normals.own);
                let mut most = 0.0f32;
                for (i, spots) in l.spots.iter().enumerate() {
                    for &s in spots {
                        let s = s as usize;
                        assert_eq!(words.points[s], words.points[spots[0] as usize], "no crack in the skin");
                        most = most.max(dot(dir(&words, s), dir(&same, s)).clamp(-1.0, 1.0).acos().to_degrees());
                    }
                    assert!(way[i] == [0.0; 3] || l.held[i].gives.max(l.held[i].swells) > 0.0);
                }
                // Neck and waist stay exactly as they are.
                assert!(l.places.iter().take(l.core).all(|(p, _)| (0.12..0.40).contains(&p[2])), "only the breasts");
                line += &format!(" | {}: {} places {:.1}..{:.1} mm, turn {most:.0} deg, {:.0} us", l.count, way.len(), deep * 1e3, out * 1e3, took.as_secs_f64() * 1e6);
            }
            println!("{} read {:.1} ms{line}", top.rsplit('/').next().unwrap(), read.as_secs_f64() * 1e3);
            if let Ok(to) = std::env::var("TOP_PRESS_OUT") {
                let l = &levels.iter().max_by_key(|l| l.count).unwrap();
                let (_, cells, bends) = on(l, &cloth);
                let way = l.ways(&field, &cells, &bends);
                let text: String = l.places.iter().zip(&way).map(|((p, n), w)| format!("{} {} {} {} {} {} {} {} {}\n", p[0], p[1], p[2], n[0], n[1], n[2], w[0], w[1], w[2])).collect();
                let faces: String = l.faces.iter().filter(|f| f.iter().all(|&i| (i as usize) < l.places.len())).map(|f| format!("f {} {} {}\n", f[0], f[1], f[2])).collect();
                std::fs::write(format!("{to}/{}.txt", top.rsplit('/').next().unwrap()), text + &faces).unwrap();
                if std::env::var("TOP_PRESS_CELLS").is_ok() {
                    let text: String = cells.iter().enumerate().map(|(i, c)| format!("{} {} {} {} {} {} {} {} {} {} {} {}\n", c.height.unwrap_or(9.0), c.edge, c.rim, c.hang, c.wide, field.edge(*c), field.roll((l.places[i].0, l.out[i]), l.held[i], *c), l.held[i].gives, l.held[i].swells, 1.0, shape::lower(*c), c.cover.min(9.0))).collect();
                    std::fs::write(format!("{to}/{}.cells", top.rsplit('/').next().unwrap()), text).unwrap();
                }
                // Where each place stands as she stands, before and after, in her ribs' axes; and is there cloth, how far its edge.
                let text: String = bends.asides.iter().zip(&way).enumerate().map(|(i, (a, w))| format!("{} {} {} {} {} {} {} {}\n", a.at[0], a.at[1], a.at[2], a.at[0] + dot(a.by, *w), cells[i].height.unwrap_or(9.0), cells[i].edge, l.held[i].gives.max(l.held[i].swells), shape::inner(l.places[i].0, bends.faces[i]))).collect();
                std::fs::write(format!("{to}/{}.side", top.rsplit('/').next().unwrap()), text).unwrap();
                let words = l.shaped(&way, &l.bent(&way));
                let text: String = l.spots.iter().flatten().map(|&s| {
                    let (n, at) = (l.slopes.as_ref().map_or(0, |x| x.0), s as usize);
                    let more: String = words.slopes.iter().flat_map(|x| x[n * at..n * (at + 1)].iter()).map(|w| format!(" {w}")).collect();
                    format!("{} {} {}{more}\n", l.first + at, words.points[at], words.normals[at])
                }).collect();
                std::fs::write(format!("{to}/{}.words", top.rsplit('/').next().unwrap()), text).unwrap();
            }

            // As made a top may leave all of her as she is: nothing to tell then.
            if tight == 0.0 {
                continue;
            }
            // The whole way: worn, eased in, told to ogc-cloth, and everything back when the top comes off.
            let mut s = State { renderer: Some(Renderer::Whole(filled)), ..State::default() };
            let found = |c: &[shape::Cloth]| levels.iter().map(|l| on(l, c)).collect::<Vec<_>>();
            let before: Vec<_> = levels.iter().map(|l| (l.in_memory().unwrap(), read_u32(l.points + l.normals.at, l.own.len()).unwrap())).collect();
            // Windows of the renderer: any memory that is not zero will do.
            let mut game = vec![0u8; 16];
            let base = game.as_mut_ptr() as usize;
            let mut now = 10_000;
            let slowest = std::cell::Cell::new([0.0f64; 3]);
            let timed = |k: usize, f: &mut dyn FnMut()| { let t = std::time::Instant::now(); f(); let t = t.elapsed().as_secs_f64() * 1e6; let mut all = slowest.get(); all[k] = all[k].max(t); all[2] += t; slowest.set(all) };
            let mut run = |s: &mut State, ms: u64| for _ in 0..ms / 16 {
                now += 16;
                // The shapes come from another thread, which has all the time it needs in the game.
                s.shown.iter_mut().filter_map(|m| m.job.as_mut()).for_each(|j| while !j.all && j.ready.len() < AHEAD { j.take(); std::thread::yield_now() });
                timed(1, &mut || s.tick(now, base, false));
                let b = &BLOCK;
                assert_eq!(b.turn.load(Ordering::Relaxed) % 2, 0);
            };
            // TOP_PRESS_ALONG: the pieces of skin that lie on her, as they were in the game (tools/npblk.py).
            let skin = std::env::var("TOP_PRESS_ALONG").ok().map(|f| blocks(&std::fs::read(f).unwrap()));
            let on_skin = skin.iter().flat_map(|p| along(p, &levels, &[], false)).collect::<Vec<_>>();
            let worn: Vec<Piece> = [own].into_iter().chain(skin).collect();
            let read_already = found(&cloth);
            let mut read_already = Some(read_already);
            timed(0, &mut || s.wear(7, &worn, read_already.take().unwrap(), &on_skin, Some(&asked)));
            run(&mut s, 800);
            let [aimed, tick, all] = slowest.get();
            println!("{} GAMETIME aimed {aimed:.0} us, slowest tick {tick:.0} us, all of it {all:.0} us", top.rsplit('/').next().unwrap());
            if skin.is_some() {
                assert_eq!(on_skin.len(), 3, "every level but the box far away");
                println!("{} ALONG{}", top.rsplit('/').next().unwrap(), along::tests::off_her_skin(&s.along, &s.shown));
            }
            // Each mesh holds what this top makes of it, to the last bit.
            let holds = |s: &State, when: &str| {
                for l in &levels {
                    let (_, cells, bends) = on(l, &cloth);
                    let way = l.ways(&field, &cells, &bends);
                    let want = l.shaped(&way, &l.bent(&way));
                    let run = |r: &Run, n: usize| read_u32(l.points + r.at, n * l.own.len());
                    assert!(l.in_memory().as_ref() == Some(&want.points) && run(&l.normals, 1).as_ref() == Some(&want.normals), "{top}: {} points, {when}", l.count);
                    assert!(l.tangents.as_ref().and_then(|r| run(r, 1)) == want.tangents && l.slopes.as_ref().and_then(|(n, r)| run(r, *n)) == want.slopes, "{top}: {} points, {when}", l.count);
                }
                assert!(s.shown.iter().all(|m| m.job.is_none() && !m.due), "nothing is left to do, {when}");
            };
            holds(&s, "eased in");
            // Turned round on the way, taken off in the middle of that, and on again.
            s.shown.iter_mut().for_each(|m| m.aim(None));
            run(&mut s, 160);
            assert!(s.shown.iter().all(|m| m.job.is_some()), "on the way");
            s.worn.clear();
            let left = levels.iter().map(|l| l.in_memory()).collect::<Vec<_>>();
            run(&mut s, 160);
            assert!(s.shown.iter().all(|m| m.job.is_none() && m.due) && levels.iter().map(|l| l.in_memory()).eq(left), "it waits");
            s.worn = worn.clone();
            s.shown.iter_mut().for_each(|m| m.aim(Some(&asked)));
            run(&mut s, 800);
            holds(&s, "after a turn on the way");
            // A slider dragged: something new in every tick, and her skin still goes along.
            let turns = s.shown.iter().map(|m| m.turn).collect::<Vec<_>>();
            for k in 0..20 {
                s.shown.iter_mut().for_each(|m| m.aim(if k % 2 == 0 { None } else { Some(&asked) }));
                run(&mut s, 16);
            }
            assert!(s.shown.iter().zip(turns).all(|(m, t)| m.turn >= t + 4), "it goes along");
            run(&mut s, 800);
            holds(&s, "after a slider was dragged");
            // The game loads them again while they are on the way to something else.
            s.shown.iter_mut().for_each(|m| m.aim(None));
            run(&mut s, 160);
            for l in &levels {
                let n = l.places.len();
                assert!(l.write(&l.shaped(&vec![[0.0; 3]; n], &vec![[0.0; 12]; n])));
            }
            s.shown.iter_mut().for_each(|m| m.aim(Some(&asked)));
            run(&mut s, 1_600);
            holds(&s, "loaded again");
            let middle = levels.iter().find(|l| l.middle).unwrap();
            let used = BLOCK.used.load(Ordering::Relaxed) as usize;
            assert_eq!((BLOCK.person.load(Ordering::Relaxed), BLOCK.points.load(Ordering::Relaxed)), (7, middle.points));
            let list = unsafe { std::slice::from_raw_parts(BLOCK.by.load(Ordering::Relaxed) as *const Pressed, used) };
            assert!(used > 100 && list.iter().all(|p| p.point < BLOCK.count.load(Ordering::Relaxed)));
            // The block says what is in the mesh.
            let words = read_words(middle.points + HEADER, middle.count).unwrap();
            for p in list {
                let i = p.point as usize - middle.first;
                let want = middle.packing.moved(middle.own[i], p.way);
                assert_eq!(words[p.point as usize], want);
            }
            assert!(marked(&words));
            s.wear(7, &worn, found(&[]), &on_skin, None);
            run(&mut s, 800);
            assert!(s.along.iter().all(along::tests::as_made), "back as it was");
            assert_eq!(BLOCK.person.load(Ordering::Relaxed), 0);
            for (l, (p, n)) in levels.iter().zip(&before) {
                assert!(l.in_memory().as_ref() == Some(p) && read_u32(l.points + l.normals.at, l.own.len()).as_ref() == Some(n), "back as it was");
            }
        }
    }

    #[test]
    fn shapes_are_shown_when_they_are_due() {
        let step = |k: u32| Step { at: k as f32 / STEPS as f32, way: Vec::new(), bent: Vec::new(), words: Words { points: vec![u64::from(k)], normals: Vec::new(), tangents: None, slopes: None } };
        let job = |n: u32| {
            let (send, from) = mpsc::channel();
            (1..=n).for_each(|k| send.send(step(k)).unwrap());
            (send, Job { from, ready: VecDeque::new(), all: false, started: None, seen: false })
        };
        // One every 32 ms, however long the first one took.
        let (_open, mut j) = job(STEPS);
        for k in 1..=u64::from(STEPS) {
            assert_eq!(j.next(5_000 + 32 * (k - 1), false).unwrap().words.points[0], k);
            j.ready.pop_front();
            assert!(j.next(5_000 + 32 * (k - 1), false).is_none(), "the next one is not due");
        }
        // A slow frame leaves some out, never the last one.
        let (send, mut j) = job(STEPS);
        assert_eq!(j.next(5_000, false).unwrap().words.points[0], 1);
        drop(send);
        assert_eq!(j.next(9_000, false).unwrap().words.points[0], u64::from(STEPS));
        // None there yet.
        let (_open, mut j) = job(0);
        assert!(j.next(5_000, true).is_none() && j.started.is_none() && !j.all);
    }

    #[test]
    fn single_words_leave_what_is_beside_them() {
        let mut m = vec![u64::MAX; 6];
        let at = m.as_mut_ptr() as usize;
        for (from, n) in [(0, 4), (1, 3), (0, 3), (1, 4), (1, 1), (0, 1), (3, 8)] {
            m.fill(u64::MAX);
            assert!(write_u32(at + 4 * from, &(1..=n as u32).collect::<Vec<_>>()));
            let want: Vec<u32> = (0..12).map(|i| if (from..from + n).contains(&i) { (i - from) as u32 + 1 } else { u32::MAX }).collect();
            assert_eq!(read_u32(at, 12).unwrap(), want, "{from} {n}");
        }
    }

    #[test]
    fn the_breasts_touch_and_do_not_go_into_each_other() {
        assert_eq!(touches(0.03), 0.03);
        assert!(touches(-0.02) == 0.0 && touches(-0.5) == 0.0);
        let mut last = -1.0;
        for i in -40..40 {
            let at = touches(i as f32 * 0.0005);
            assert!(at >= last && at >= 0.0 && at >= i as f32 * 0.0005 - 1e-7, "{i} {at}");
            last = at;
        }
    }

    #[test]
    fn words_go_there_and_back() {
        let p = Packing { axes: [2, 1, 0], base: [-0.1, -0.6, -0.3], step: [3.4e-8, 7.0e-8, 6.0e-6] };
        let word = 0x8123_4567_89AB_CDEF;
        assert_eq!(p.moved(word, [0.0; 3]), word);
        let there = p.moved(word, [0.003, -0.004, 0.005]);
        let back = p.moved(there, [-0.003, 0.004, -0.005]);
        let f = |q: u64| [q >> 8 & 0xFF_FFFF, (q >> 32 & 0xFFFF) << 8 | q & 0xFF, q >> 48];
        assert!(there != word && f(back).iter().zip(f(word)).all(|(a, b)| a.abs_diff(b) <= 1));
        for n in [[0.0, 0.0, 1.0], [0.3, -0.8, -0.5], [-0.9, 0.1, -0.1]] {
            let n = unit(n);
            assert!(dot(normal(pack_normal(0x8000_0000, n, tangent(0x8000_0000))), n) > 0.9999);
            // The tangent only tips over with the normal, wherever the axes jump to.
            let old = pack_normal(0xC000_0000, unit([n[0] + 0.2, n[1], n[2] - 0.1]), [0.3, 0.5, -0.7]);
            let (new, was) = (pack_normal(old, n, tangent(old)), tangent(old));
            let along = dot(was, n);
            let want = unit(std::array::from_fn(|k| was[k] - n[k] * along));
            assert!(dot(tangent(new), want) > 0.9998 && dot(tangent(new), n).abs() < 0.004 && new >> 30 == 3);
            assert_eq!(pack_normal(0x1234_5678, n, n), 0x1234_5678, "a word of another kind stays");
            let t = 0x4000_0000 | 1023 | 511 << 10 | 511 << 20;
            let t = pack_tangent(t, n, tangent_of(t));
            let v: V = std::array::from_fn(|k| (t >> (10 * k) & 1023) as f32 / 1023.0 * 2.0 - 1.0);
            assert!(dot(v, n).abs() < 0.004 && t >> 30 == 1);
        }
    }

    #[test]
    fn slopes_follow_the_skin() {
        for v in [0.0, 6.2e-5, 0.01, 1.0, 7.3, 61.7, 65504.0] {
            for v in [v, -v] {
                assert!((from_half(to_half(v)) - v).abs() <= v.abs() / 2000.0, "{v}");
            }
        }
        let read = |w: &[u32], i: usize| ((w[(i + 2) / 4] >> (8 * ((i + 2) % 4)) & 255) as f32 - 128.0) / 127.0 * from_half(w[0] as u16);
        // One weight grows by 5 along the tangent, another by 3 across it.
        let word = pack_normal(0xC000_0000, unit([0.2, -0.9, 0.3]), [1.0, 0.0, 0.0]);
        let own = [u32::from(to_half(10.0)) | 255 << 16 | 128 << 24, 128 | (128 - 76) << 8 | 0x8080_0000, 0x8080_8080, 0x8080_8080];
        assert!((read(&own, 0) - 10.0).abs() < 0.01 && (read(&own, 3) + 6.0).abs() < 0.1);
        let (t, b) = (tangent(word), across(word));
        assert_eq!(pack_slopes(&own, word, word, [t, b]), own, "nothing changes");
        // Drawn out to twice the length along the tangent: half as steep there.
        let new = pack_slopes(&own, word, word, [t.map(|v| v * 2.0), b]);
        assert!((read(&new, 0) - 5.0).abs() < 0.06 && (read(&new, 3) + 6.0).abs() < 0.1, "{} {}", read(&new, 0), read(&new, 3));
        // Turned on the spot: the first weight now grows across.
        let turned = pack_normal(word, normal(word), b);
        let new = pack_slopes(&own, word, turned, [t, b]);
        assert!(read(&new, 0).abs() < 0.1 && (read(&new, 1).abs() - 10.0).abs() < 0.1 && (read(&new, 2) - 6.0).abs() < 0.1, "{new:x?}");
        // The short form, and words of another kind.
        assert_eq!(pack_slopes(&own[..2], word, word, [t, b])[..2], own[..2]);
        assert_eq!(pack_slopes(&own, 0x1234_5678, word, [b, t]), own);
    }

    #[test]
    fn a_mesh_without_the_mark_is_not_hers() {
        assert!(!marked(&[0; 20]) && !marked(&[]));
        let mut w = vec![0xAB00u64; 20];
        w.iter_mut().zip(MARK).for_each(|(w, m)| *w |= u64::from(m));
        assert!(marked(&w));
        assert_eq!(own_model(1), None);
    }

}

