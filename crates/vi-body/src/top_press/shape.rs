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
/// Fewer covered points than this is a necklace or a strap.
const LEAST: usize = 5;

/// A garment over one point of the skin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    /// Height of the cloth over the skin as made. `None`: not covered.
    pub height: Option<f32>,
    /// Way to the nearest edge of the cloth.
    pub edge: f32,
}

const FREE: Cell = Cell { height: None, edge: f32::MAX };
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

pub fn cells(mesh: &Mesh) -> Over {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for (_, _, p) in skin() {
        (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p.0[k] - AROUND), hi[k].max(p.0[k] + AROUND)));
    }
    let near: Vec<[V; 3]> = mesh.faces.iter().map(|f| f.map(|i| mesh.points.get(i as usize).copied().unwrap_or([f32::NAN; 3]))).filter(|[a, b, c]| {
        (0..3).all(|k| a[k].min(b[k]).min(c[k]) <= hi[k] && a[k].max(b[k]).max(c[k]) >= lo[k])
    }).collect();
    let grid = Grid::new(near, lo, hi);
    let mut out = [[FREE; N]; 2];
    let (mut covered, mut on_skin) = (0, 0);
    for (side, i, p) in skin() {
        out[side][i].height = grid.lowest(p.0, p.1);
        if let Some(h) = out[side][i].height {
            covered += 1;
            on_skin += usize::from(h.abs() < 0.0002);
        }
    }
    if covered < LEAST {
        return Over::Nothing;
    }
    if on_skin * 2 > covered {
        return Over::Skin;
    }
    let (under, bare): (Vec<_>, Vec<_>) = samples().into_iter().map(|(p, n)| (p, grid.lowest(p, n).is_some())).partition(|s| s.1);
    for (side, i, p) in skin() {
        let other = if out[side][i].height.is_some() { &bare } else { &under };
        let way = other.iter().map(|(q, _)| len(sub(*q, p.0))).fold(f32::MAX, f32::min);
        out[side][i].edge = if way < f32::MAX { (way - STEP * 0.5).max(0.0) } else { way };
    }
    Over::Cloth(out)
}

/// All that is worn over the breasts: the closest cloth at each point, and for the bare ones the nearest edge.
pub fn together(worn: &[Cells]) -> Option<Cells> {
    let mut out = *worn.first()?;
    for c in &worn[1..] {
        for (o, c) in out.iter_mut().flatten().zip(c.iter().flatten()) {
            *o = match (o.height, c.height) {
                (Some(a), Some(b)) => Cell { height: Some(a.min(b)), edge: o.edge.max(c.edge) },
                (Some(_), None) => *o,
                (None, Some(_)) => *c,
                (None, None) => Cell { height: None, edge: o.edge.min(c.edge) },
            };
        }
    }
    Some(out)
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
/// Flesh comes out within about this way of an edge.
const SPILL: f32 = 0.022;
/// Share of what is pressed away that shows again; the rest goes up and back into the chest.
const KEEPS: f32 = 0.8;
/// No point goes further than this in, and out (as shown).
const MOST_IN: f32 = 0.025;
const MOST_OUT: f32 = 0.014;
/// How strongly neighbours hold together.
const SHEET: f32 = 0.35;
const ROUNDS: usize = 60;

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How far each point of the skin moves along its outward direction, metres in the space of the mesh as made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field(pub [[f32; N]; 2]);

impl Field {
    /// `tight`: 0 presses nothing, 1 as such a top does, 2 far too small. `size`: of the breasts, 1 = the game's own.
    pub fn solve(cells: &Cells, tight: f32, size: f32) -> Field {
        let size = size.clamp(0.5, 4.0);
        let mut out = Field([[0.0; N]; 2]);
        for (side, points) in [&LEFT, &RIGHT].into_iter().enumerate() {
            let cells = &cells[side];
            let deep = tight.max(0.0) * (PRESS + PRESS_BIG * (size - 1.0).max(0.0)) / size;
            // Skin that hangs on the ribs has little to give.
            let gives: [f32; N] = std::array::from_fn(|i| ease((points[i].3 - 0.2) / 0.4));
            let mut want = [0.0f32; N];
            let mut spill = [0.0f32; N];
            for i in 0..N {
                match cells[i].height {
                    Some(h) => {
                        let near = 1.0 - ease((h - TIGHT) / (LOOSE - TIGHT));
                        let line = tight.max(0.0) * CREASE / size * (1.0 - ease(cells[i].edge / CREASE_WIDE));
                        want[i] = -(deep + line) * near * gives[i];
                    }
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
            let d = &mut out.0[side];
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

    /// What the breast bones can show of it: the way along the chest (up, together). A bone cannot flatten a breast,
    /// so the way in and out is left out.
    pub fn press(&self, size: f32) -> Press {
        let mut way = [[0.0; 3]; 2];
        for (side, (points, turn)) in [(&LEFT, &TO_PARENT_L), (&RIGHT, &TO_PARENT_R)].into_iter().enumerate() {
            let (mut sum, mut face, mut all, mut held) = ([0.0; 3], [0.0; 3], 0.0, 0.0);
            for (p, d) in points.iter().zip(&self.0[side]) {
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
