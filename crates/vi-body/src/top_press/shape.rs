//! What a worn top does to the shape of the breasts: where it covers them, how close it sits, where its edges are, and
//! how the skin gives. No game memory in here, see [`super`].

use super::data::{LEFT, MadePoint, RIGHT, SKIN, SKIN_FACES, TO_PARENT_L, TO_PARENT_R};

const N: usize = LEFT.len();
pub type V = [f32; 3];

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, s: f32) -> V {
    a.map(|v| v * s)
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V) -> f32 {
    dot(a, a).sqrt()
}

/// A garment's mesh as made: model axes, metres.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub points: Vec<V>,
    pub faces: Vec<[u32; 3]>,
}

/// How far under the skin as made cloth can lie (the game tucks pieces in), and how far over it and still cover it.
const UNDER: f32 = 0.022;
const OVER: f32 = 0.060;
/// Room around the breasts in which a garment's faces are looked at.
const AROUND: f32 = 0.05;
/// The skin is looked at in steps of about this much to find where cloth ends.
const STEP: f32 = 0.006;
/// Cloth no wider than twice the first is a string, and from twice the second on it holds a breast.
const STRING: f32 = 0.004;
const WIDE: f32 = 0.011;
/// What a string presses of what a cup presses.
const STRING_PRESS: f32 = 0.15;
/// Fewer covered points than this is a necklace or a strap.
const LEAST: usize = 5;

/// A garment over one point of the skin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    /// Height of the cloth over the skin as made. `None`: not covered.
    pub height: Option<f32>,
    /// Way to the nearest edge of the cloth.
    pub edge: f32,
    /// How high the cloth stands over the skin at that edge.
    pub rim: f32,
    /// From here to that edge. Nothing where there is none.
    pub to: V,
    /// 0 for a string, 1 where the cloth at that edge is wide enough to hold a breast.
    pub wide: f32,
}

const FREE: Cell = Cell { height: None, edge: f32::MAX, rim: 0.0, to: [0.0; 3], wide: 1.0 };
pub type Cells = [[Cell; N]; 2];

/// What a mesh is to the breasts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Over {
    Nothing,
    /// Her own skin.
    Skin,
    Cloth(Cells),
}

fn skin() -> impl Iterator<Item = (usize, usize, &'static MadePoint)> {
    [&LEFT, &RIGHT].into_iter().enumerate().flat_map(|(side, p)| p.iter().enumerate().map(move |(i, p)| (side, i, p)))
}

/// The skin around the breasts, for [`cells_at`] and [`Field::swell`].
pub fn patch() -> &'static [(V, V)] {
    &SKIN
}

/// What holds each point of the patch, and its area.
fn patch_holds() -> &'static [(Option<Held>, f32)] {
    static HOLDS: std::sync::OnceLock<Vec<(Option<Held>, f32)>> = std::sync::OnceLock::new();
    HOLDS.get_or_init(|| {
        let mut out: Vec<_> = SKIN.iter().map(|(p, _)| (held(*p), 0.0)).collect();
        for f in &SKIN_FACES {
            let [a, b, c] = f.map(|i| SKIN[i as usize].0);
            let third = len(cross(sub(b, a), sub(c, a))) / 6.0;
            f.iter().for_each(|&i| out[i as usize].1 += third);
        }
        out
    })
}

/// Where the line from `o` along `n` meets the face.
fn meets(o: V, n: V, [a, b, c]: [V; 3]) -> Option<f32> {
    let (e, f) = (sub(b, a), sub(c, a));
    let p = cross(n, f);
    let det = dot(e, p);
    if det.abs() < 1e-12 {
        return None;
    }
    let t = sub(o, a);
    let u = dot(t, p) / det;
    let q = cross(t, e);
    let v = dot(n, q) / det;
    (u >= -1e-4 && v >= -1e-4 && u + v <= 1.0002).then(|| dot(f, q) / det)
}

/// Places all over the skin around the breasts, with the way it faces.
fn samples() -> Vec<(V, V)> {
    let mut out: Vec<(V, V)> = SKIN.to_vec();
    for f in &SKIN_FACES {
        let [a, b, c] = f.map(|i| SKIN[i as usize]);
        let long = len(sub(a.0, b.0)).max(len(sub(b.0, c.0))).max(len(sub(c.0, a.0)));
        let n = ((long / STEP).ceil() as usize).clamp(1, 12);
        for i in 0..=n {
            for j in 0..=n - i {
                let k = n - i - j;
                if i.max(j).max(k) < n {
                    let w = [i, j, k].map(|v| v as f32 / n as f32);
                    let mix = |x: V, y: V, z: V| add(add(mul(x, w[0]), mul(y, w[1])), mul(z, w[2]));
                    let face = mix(a.1, b.1, c.1);
                    out.push((mix(a.0, b.0, c.0), mul(face, 1.0 / len(face).max(1e-6))));
                }
            }
        }
    }
    out
}

/// Faces by where they are, so that a line meets only those close to it.
struct Grid {
    lo: V,
    n: [usize; 3],
    cells: Vec<Vec<u32>>,
    faces: Vec<[V; 3]>,
}

const CELL: f32 = 0.02;

impl Grid {
    fn new(faces: Vec<[V; 3]>, lo: V, hi: V) -> Grid {
        let n: [usize; 3] = std::array::from_fn(|k| ((hi[k] - lo[k]) / CELL) as usize + 1);
        let mut g = Grid { lo, n, cells: vec![Vec::new(); n[0] * n[1] * n[2]], faces: Vec::new() };
        for (i, f) in faces.iter().enumerate() {
            let at = |k: usize, v: f32| (((v - lo[k]) / CELL).max(0.0) as usize).min(n[k] - 1);
            let range = |k: usize| at(k, f[0][k].min(f[1][k]).min(f[2][k]))..=at(k, f[0][k].max(f[1][k]).max(f[2][k]));
            for (x, y, z) in range(0).flat_map(|x| range(1).flat_map(move |y| range(2).map(move |z| (x, y, z)))) {
                g.cells[(x * n[1] + y) * n[2] + z].push(i as u32);
            }
        }
        g.faces = faces;
        g
    }

    /// The lowest cloth over the skin at `o`.
    fn lowest(&self, o: V, n: V) -> Option<f32> {
        let mut best: Option<f32> = None;
        let steps = ((OVER + UNDER) / (CELL * 0.5)) as usize + 1;
        let mut last = usize::MAX;
        for s in 0..=steps {
            let h = -UNDER + (OVER + UNDER) * s as f32 / steps as f32;
            let p = sub(add(o, mul(n, h)), self.lo);
            if (0..3).any(|k| p[k] < 0.0 || (p[k] / CELL) as usize >= self.n[k]) {
                continue;
            }
            let c = ((p[0] / CELL) as usize * self.n[1] + (p[1] / CELL) as usize) * self.n[2] + (p[2] / CELL) as usize;
            if c != std::mem::replace(&mut last, c) {
                for &f in &self.cells[c] {
                    let h = meets(o, n, self.faces[f as usize]).filter(|h| (-UNDER..=OVER).contains(h));
                    best = match (best, h) { (Some(a), Some(b)) => Some(a.min(b)), (a, b) => a.or(b) };
                }
            }
        }
        best
    }
}

/// Places by where they are, for those no further than [`WIDE`] from one.
#[derive(Default)]
struct Near(std::collections::HashMap<[i32; 3], Vec<(V, f32)>>);

impl Near {
    fn key(p: V) -> [i32; 3] {
        p.map(|v| (v / WIDE).floor() as i32)
    }

    fn put(&mut self, p: V, value: f32) {
        self.0.entry(Near::key(p)).or_default().push((p, value));
    }

    /// Way to each of them, with its value.
    fn around(&self, p: V) -> impl Iterator<Item = (f32, f32)> + '_ {
        let [x, y, z] = Near::key(p);
        let keys = (-1..=1).flat_map(move |i| (-1..=1).flat_map(move |j| (-1..=1).map(move |k| [x + i, y + j, z + k])));
        keys.filter_map(|k| self.0.get(&k)).flatten().map(move |&(q, v)| (len(sub(q, p)), v)).filter(|(d, _)| *d <= WIDE)
    }
}

/// A garment that lies over the breasts, kept so that any place on the skin can be compared with it later.
pub struct Cloth {
    grid: Grid,
    /// Places on the skin with cloth over them and places without, each with the way it faces.
    under: Vec<(V, V)>,
    bare: Vec<(V, V)>,
    /// The places under it, each with its way to bare skin.
    inside: Near,
    pub cells: Cells,
}

impl Cloth {
    /// The garment over a place on the skin that faces `n`.
    fn cell(&self, p: V, n: V) -> Cell {
        let height = self.grid.lowest(p, n);
        let others = if height.is_some() { &self.bare } else { &self.under };
        let near = others.iter().map(|q| (len(sub(q.0, p)), q)).fold(None, |a: Option<(f32, &(V, V))>, b| a.filter(|a| a.0 <= b.0).or(Some(b)));
        let Some((_, &(q, face))) = near else { return Cell { height, rim: height.unwrap_or(0.0), ..FREE } };
        // The edge is between here and there: halve the way until it is known to a tenth of a millimetre.
        let (mut same, mut other, mut rim) = (0.0f32, 1.0f32, height);
        for _ in 0..7 {
            let half = (same + other) * 0.5;
            let mix = |a: V, b: V| add(mul(a, 1.0 - half), mul(b, half));
            let face = mix(n, face);
            let there = self.grid.lowest(mix(p, q), mul(face, 1.0 / len(face).max(1e-6)));
            rim = there.or(rim);
            if there.is_some() == height.is_some() { same = half } else { other = half }
        }
        let to = mul(sub(q, p), (same + other) * 0.5);
        let rim = height.or(rim).or_else(|| self.grid.lowest(q, face)).unwrap_or(0.0);
        let inside = self.inside.around(add(p, to)).map(|(_, inside)| inside).fold(0.0, f32::max);
        Cell { height, edge: len(to), rim, to, wide: ease((inside - STRING) / (WIDE - STRING)) }
    }
}

#[cfg(test)]
pub fn cells(mesh: &Mesh) -> Over {
    look(mesh).0
}

pub fn look(mesh: &Mesh) -> (Over, Option<Cloth>) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for (_, _, p) in skin() {
        (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p.0[k] - AROUND), hi[k].max(p.0[k] + AROUND)));
    }
    let near: Vec<[V; 3]> = mesh.faces.iter().map(|f| f.map(|i| mesh.points.get(i as usize).copied().unwrap_or([f32::NAN; 3]))).filter(|[a, b, c]| {
        (0..3).all(|k| a[k].min(b[k]).min(c[k]) <= hi[k] && a[k].max(b[k]).max(c[k]) >= lo[k])
    }).collect();
    let mut cloth = Cloth { grid: Grid::new(near, lo, hi), under: Vec::new(), bare: Vec::new(), inside: Near::default(), cells: [[FREE; N]; 2] };
    let heights: Vec<f32> = skin().filter_map(|(_, _, p)| cloth.grid.lowest(p.0, p.1)).collect();
    if heights.len() < LEAST {
        return (Over::Nothing, None);
    }
    if heights.iter().filter(|h| h.abs() < 0.0002).count() * 2 > heights.len() {
        return (Over::Skin, None);
    }
    for (p, n) in samples() {
        match cloth.grid.lowest(p, n) {
            Some(_) => cloth.under.push((p, n)),
            None => cloth.bare.push((p, n)),
        }
    }
    let mut bare = Near::default();
    cloth.bare.iter().for_each(|q| bare.put(q.0, 0.0));
    for (p, _) in &cloth.under {
        cloth.inside.put(*p, bare.around(*p).map(|(way, _)| way).fold(WIDE, f32::min));
    }
    for (side, i, p) in skin() {
        cloth.cells[side][i] = cloth.cell(p.0, p.1);
    }
    (Over::Cloth(cloth.cells), Some(cloth))
}

/// Two garments over one place: the closer cloth counts, and a bare place has the nearer edge.
fn both(a: Cell, b: Cell) -> Cell {
    match (a.height, b.height) {
        (Some(x), Some(y)) => Cell { height: Some(x.min(y)), rim: x.min(y), ..if a.edge >= b.edge { a } else { b } },
        (Some(_), None) => a,
        (None, Some(_)) => b,
        (None, None) => if a.edge <= b.edge { a } else { b },
    }
}

/// All that is worn over the breasts.
pub fn together(worn: &[Cells]) -> Option<Cells> {
    let mut out = *worn.first()?;
    for c in &worn[1..] {
        out.iter_mut().flatten().zip(c.iter().flatten()).for_each(|(o, c)| *o = both(*o, *c));
    }
    Some(out)
}

/// The same over any places on the skin, each with the way it faces.
pub fn cells_at(worn: &[Cloth], places: &[(V, V)]) -> Vec<Cell> {
    places.iter().map(|&(p, n)| worn.iter().map(|c| c.cell(p, n)).fold(FREE, both)).collect()
}

/// `true` when two readings are of one outfit: ogc-cloth moves the points of the clothes she wears by a millimetre or
/// two, and nothing should follow that.
pub fn alike(a: &Cells, b: &Cells) -> bool {
    let (mut flips, mut off) = (0, 0);
    for (a, b) in a.iter().flatten().zip(b.iter().flatten()) {
        match (a.height, b.height) {
            (Some(x), Some(y)) => off += usize::from((x - y).abs() > 0.003),
            (None, None) => {}
            _ => flips += 1,
        }
    }
    flips + off <= N / 8
}

/// How deep a tight top presses at the game's own size, and how much more for each time that size on top (metres shown).
const PRESS: f32 = 0.002;
const PRESS_BIG: f32 = 0.010;
/// The line an edge makes: how deep, and how far inside the edge it fades out.
const CREASE: f32 = 0.005;
const CREASE_WIDE: f32 = 0.014;
/// Cloth this close to the skin as made is tight; that far off it hangs loose.
const TIGHT: f32 = 0.006;
const LOOSE: f32 = 0.022;
/// No top presses more than this.
const MOST_TIGHT: f32 = 2.5;
/// Flesh comes out within about this way of an edge.
const SPILL: f32 = 0.018;
/// Share of what is pressed away that shows again; the rest goes up and back into the chest.
const KEEPS: f32 = 0.8;
/// The same for skin beside an edge of a garment, where it has to show: only a strap or a string presses less away than
/// the whole roll needs.
const KEEPS_BESIDE: f32 = 20.0;
/// How high the roll beside the cloth is for a top that is as tight as such a top is, on breasts of [`ROLL_SIZE`]
/// times the game's size. It grows with both, up to about 5 cm.
const OVER_EDGE: f32 = 0.018;
const ROLL_SIZE: f32 = 1.6;
const ROLL_MOST: f32 = 0.042;
/// Breasts this small have nothing that could come out.
const ROLL_NONE: f32 = 0.8;
/// The roll is highest this many times its height from the edge, a round lip, but no closer than this; and it is gone
/// this much further on.
const ROLL_ROUND: f32 = 1.4;
const ROLL_RISE: f32 = 0.010;
const ROLL_GONE: f32 = 0.085;
/// Cloth that stands higher than this over the skin as made has no edge that presses.
const HIGH_EDGE: f32 = 0.009;
/// Skin stays this far under cloth.
const BELOW: f32 = 0.0015;
/// Way over which the skin turns in at an edge.
const ROLL: f32 = 0.020;
/// No point goes further than this in, and out (as shown).
const MOST_IN: f32 = 0.025;
const MOST_OUT: f32 = 0.014;
/// How strongly neighbours hold together.
const SHEET: f32 = 0.35;
const ROUNDS: usize = 60;

pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A roll that is `high`, at this way from the edge of the cloth, 0..1: it comes up out of the edge in a round bow, then
/// stays full and round up to the chest.
pub fn rolls(edge: f32, high: f32) -> f32 {
    let rise = (high * ROLL_ROUND).max(ROLL_RISE);
    let up = 1.0 - (edge / rise).min(1.0);
    let on = ((edge - rise) / ROLL_GONE).clamp(0.0, 1.0);
    (1.0 - up * up) * (1.0 - on * on)
}

/// How deep a top presses away from its edges, and how much deeper at `edge` from one. Metres in the mesh as made.
fn deep(tight: f32, size: f32) -> f32 {
    tight * (PRESS + PRESS_BIG * (size - 1.0).max(0.0)) / size
}
fn line(tight: f32, size: f32, edge: f32) -> f32 {
    tight * CREASE / size * (1.0 - ease(edge / CREASE_WIDE))
}
/// 1 for cloth that lies on the skin, 0 for cloth that hangs off it.
fn snug(height: f32) -> f32 {
    1.0 - ease((height - TIGHT) / (LOOSE - TIGHT))
}
/// How much skin gives that the breast bones hold with this share: skin on the ribs has little to give.
fn gives(share: f32) -> f32 {
    ease((share - 0.2) / 0.4)
}

/// Which breast a place on the skin belongs to, and how much it gives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub side: usize,
    /// How far it goes in under cloth, and how far it comes out beside cloth: soft skin above the breast bulges too,
    /// though the breast bones hardly hold it.
    pub gives: f32,
    pub swells: f32,
}

/// Past the known points the skin stops giving within this way.
const FADE: f32 = 0.014;
const FADE_OUT: f32 = 0.060;

/// `None`: this place is not on a breast and never moves.
pub fn held(p: V) -> Option<Held> {
    let (mut near, mut side, mut sum, mut all) = (f32::MAX, 0, 0.0f32, 0.0f32);
    for (s, _, q) in skin() {
        let d = len(sub(q.0, p));
        if d < near {
            (near, side) = (d, s);
        }
        let w = 1.0 / (d * d + 9e-6).powi(2);
        sum += w * q.3;
        all += w;
    }
    let gives = gives(sum / all) * (1.0 - ease((near - 0.004) / FADE));
    let swells = ease((sum / all + 0.1) / 0.5) * (1.0 - ease((near - 0.004) / FADE_OUT));
    (gives.max(swells) > 1e-3).then_some(Held { side, gives, swells })
}

/// How far each point of the skin moves along its outward direction, metres in the space of the mesh as made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    pub way: [[f32; N]; 2],
    /// How much of the full bulge there is beside the cloth, 0..1.
    swell: [f32; 2],
    tight: f32,
    size: f32,
}

impl Field {
    /// `tight`: 0 presses nothing, 1 as such a top does, 2 far too small. `size`: of the breasts, 1 = the game's own.
    pub fn solve(cells: &Cells, tight: f32, size: f32) -> Field {
        let size = size.clamp(0.5, 4.0);
        let tight = tight.clamp(0.0, MOST_TIGHT);
        let mut out = Field { way: [[0.0; N]; 2], swell: [1.0; 2], tight, size };
        for (side, points) in [&LEFT, &RIGHT].into_iter().enumerate() {
            let cells = &cells[side];
            let deep = deep(tight, size);
            // Skin that hangs on the ribs has little to give.
            let gives: [f32; N] = std::array::from_fn(|i| gives(points[i].3));
            let mut want = [0.0f32; N];
            let mut spill = [0.0f32; N];
            for i in 0..N {
                match cells[i].height {
                    Some(h) => want[i] = -(deep + line(tight, size, cells[i].edge)) * snug(h) * gives[i] * cells[i].wide.max(STRING_PRESS),
                    None => spill[i] = gives[i] * (-cells[i].edge / SPILL).exp(),
                }
            }
            let area = |i: usize| points[i].2;
            let gone: f32 = (0..N).map(|i| -want[i] * area(i)).sum();
            let open: f32 = (0..N).map(|i| spill[i] * area(i)).sum();
            let (most_in, most_out) = (MOST_IN / size, MOST_OUT / size);
            if gone <= 0.0 {
                continue;
            }
            let d = &mut out.way[side];
            *d = want;
            let mut swell = if open > 1e-7 { (KEEPS * gone / open).min(most_out) } else { 0.0 };
            for _ in 0..ROUNDS {
                for i in 0..N {
                    let nb = points[i].4.iter().map(|&k| k as usize).filter(|&k| k != i);
                    let (sum, n) = nb.fold((0.0, 0.0), |(s, n), k| (s + d[k], n + 1.0));
                    let goal = if cells[i].height.is_some() { want[i] } else { swell * spill[i] };
                    let hold = if n > 0.0 { SHEET } else { 0.0 };
                    let mut v = goal * (1.0 - hold) + sum / f32::max(n, 1.0) * hold;
                    // Cloth stays where it is: flesh does not come through it.
                    if cells[i].height.is_some() {
                        v = v.min(want[i] * 0.6);
                    }
                    d[i] = v.clamp(-most_in, most_out);
                }
                if open > 1e-7 {
                    let moved: f32 = (0..N).map(|i| d[i] * area(i)).sum();
                    let pressed: f32 = (0..N).map(|i| (-d[i]).max(0.0) * area(i)).sum();
                    swell = (swell - 0.5 * (moved + (1.0 - KEEPS) * pressed) / open).clamp(0.0, most_out);
                }
            }
        }
        out
    }

    /// How much bare skin comes out: what the cloth presses away on each breast goes to the skin beside it, and where the
    /// cloth presses little, little comes out. `cells`: over [`patch`].
    pub fn swell(&mut self, cells: &[Cell]) {
        let (mut gone, mut open) = ([0.0f32; 2], [0.0f32; 2]);
        self.swell = [1.0; 2];
        for (&(held, area), cell) in patch_holds().iter().zip(cells) {
            let Some(held) = held else { continue };
            let way = self.at(held, *cell);
            if way > 0.0 { open[held.side] += way * area } else { gone[held.side] -= way * area }
        }
        self.swell = std::array::from_fn(|s| if open[s] > 1e-7 { (KEEPS_BESIDE * gone[s] / open[s]).min(1.0) } else { 0.0 });
    }

    /// The way of any place on the skin. The 130 points are too far apart to show an edge, so a finer mesh gets the
    /// shape itself, with the swelling that was found for the breast it belongs to.
    pub fn at(&self, held: Held, cell: Cell) -> f32 {
        self.level(held, cell) + if cell.height.is_none() {
            let high = self.roll(held, cell);
            high * rolls(cell.edge, high)
        } else {
            0.0
        }
    }

    /// The same without the roll beside the cloth.
    pub fn level(&self, held: Held, cell: Cell) -> f32 {
        // The skin comes up to the edge of the cloth there.
        let edge = self.swell[held.side] * snug(cell.rim) * cell.rim.clamp(0.0, HIGH_EDGE) * self.tight.min(1.0) * cell.wide;
        let way = match cell.height {
            // Under it the skin turns in over some way, and stays below the cloth.
            Some(h) => {
                let deep = (deep(self.tight, self.size) + line(self.tight, self.size, cell.edge)) * snug(h) * cell.wide.max(STRING_PRESS);
                let (inside, below) = (ease(cell.edge / ROLL), edge.min(h - BELOW).max(-deep));
                below * (1.0 - inside) - deep.min(MOST_IN / self.size) * inside
            }
            None => edge * (-cell.edge / SPILL).exp(),
        };
        way * if way > 0.0 { held.swells } else { held.gives }
    }

    /// Skin under cloth that stands this high over the skin as made comes no higher than this. A top that presses nothing
    /// lets it be as it was made.
    pub fn under(&self, height: f32) -> f32 {
        (height - BELOW).max(-MOST_IN / self.size) * ease(self.tight / 0.5)
    }

    /// How high a roll stands beside the cloth here. The tighter the top and the bigger the breast, the higher.
    pub fn roll(&self, held: Held, cell: Cell) -> f32 {
        self.swell[held.side] * cell.wide * snug(cell.rim) * (OVER_EDGE * self.tight * ((self.size - ROLL_NONE) / (ROLL_SIZE - ROLL_NONE)).clamp(0.0, 1.4)).min(ROLL_MOST) * held.swells
    }

    /// What the breast bones can show of it: the way along the chest (up, together). A bone cannot flatten a breast,
    /// so the way in and out is left out.
    pub fn press(&self, size: f32) -> Press {
        let mut way = [[0.0; 3]; 2];
        for (side, (points, turn)) in [(&LEFT, &TO_PARENT_L), (&RIGHT, &TO_PARENT_R)].into_iter().enumerate() {
            let (mut sum, mut face, mut all, mut held) = ([0.0; 3], [0.0; 3], 0.0, 0.0);
            for (p, d) in points.iter().zip(&self.way[side]) {
                sum = add(sum, mul(p.1, d * p.2));
                face = add(face, mul(p.1, p.2));
                all += p.2;
                held += p.2 * p.3;
            }
            let face = mul(face, 1.0 / len(face).max(1e-9));
            let sum = sub(sum, mul(face, dot(sum, face)));
            // The middle of the skin moves this far; the bone holds only a share of that skin.
            let w = mul(sum, size / held.max(all * 0.2));
            let w = mul(w, (MOST_BONE / len(w).max(1e-9)).min(1.0));
            way[side] = [dot(turn[0], w), dot(turn[1], w), dot(turn[2], w)];
        }
        Press { way }
    }
}

/// The breast bones go no further than this for a top.
const MOST_BONE: f32 = 0.020;

/// Way of each breast (left, right) in the axes of the bone its spring bone hangs on, metres.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Press {
    pub way: [V; 2],
}
