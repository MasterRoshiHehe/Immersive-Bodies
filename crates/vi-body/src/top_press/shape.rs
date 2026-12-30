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
fn sq(a: V, b: V) -> f32 {
    let d = sub(a, b);
    dot(d, d)
}

/// A garment's mesh as made: model axes, metres.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub points: Vec<V>,
    pub faces: Vec<[u32; 3]>,
    /// How high each point is over the skin as made. Nothing for a mesh that is itself as made.
    pub hang: Vec<f32>,
    /// What each point hangs on. Nothing when that could not be read.
    pub holds: Vec<super::sits::Hold>,
    /// The same before the garment got another size, if it did: the game goes on moving the points of its mesh by these.
    pub own_holds: Vec<super::sits::Hold>,
    /// Where ogc-cloth has the points now. Nothing where it leaves them.
    pub lifted: Vec<V>,
}

impl Mesh {
    /// The same garment in another size, 1 as made. A point that moved hangs on what the cloth hung on that lay there.
    pub fn sized(&self, size: f32) -> Mesh {
        let fit = super::fit::Fit::new(&self.points, &self.faces, size);
        if fit == super::fit::Fit::default() {
            return self.clone();
        }
        let points: Vec<V> = self.points.iter().map(|p| fit.moved(*p)).collect();
        let mut holds = self.holds.clone();
        for ((hold, to), from) in holds.iter_mut().zip(&points).zip(&self.points).filter(|((_, to), from)| to != from) {
            // Straps and the like leave all cloth behind: they keep their own.
            let Some((f, share)) = super::fit::holds(&self.points, &self.faces, *to) else { continue };
            let there: Vec<_> = self.faces[f].iter().map(|&i| self.holds[i as usize]).collect();
            let at: V = std::array::from_fn(|k| (0..3).map(|c| self.points[self.faces[f][c] as usize][k] * share[c]).sum());
            if sq(at, *to) < FOLLOWS * FOLLOWS && sq(*from, *to) > 1e-8 {
                *hold = super::sits::mixed(&there, &share);
            }
        }
        Mesh { points, faces: self.faces.clone(), hang: Vec::new(), holds, own_holds: self.holds.clone(), lifted: self.lifted.clone() }
    }

    /// The same garment with its points where they come to lie on her, taken back to her skin as made. How tight it is
    /// stays what it was made as.
    pub fn sits(&self, points: Vec<V>) -> Mesh {
        let all = samples();
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        all.iter().for_each(|q| (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(q.0[k] - OVER), hi[k].max(q.0[k] + OVER))));
        let hang = self.points.iter().map(|p| {
            if (0..3).any(|k| p[k] < lo[k] || p[k] > hi[k]) {
                return OVER;
            }
            let near = all.iter().map(|q| (sq(*p, q.0), q)).fold(None, |a: Option<(f32, &(V, V))>, b| a.filter(|a| a.0 <= b.0).or(Some(b)));
            near.map_or(0.0, |(_, q)| dot(sub(*p, q.0), q.1))
        }).collect();
        Mesh { points, faces: self.faces.clone(), hang, holds: Vec::new(), own_holds: Vec::new(), lifted: Vec::new() }
    }
}

/// A point takes over the bones of cloth no further away than this.
const FOLLOWS: f32 = 0.015;
/// How far under the skin as made cloth can lie (the game tucks pieces in), and how far over it and still cover it.
const UNDER: f32 = 0.022;
/// On breasts far bigger than the game's a cup lies deeper than that. It is still the cup over this skin when it faces the
/// same way, at least this much: the other side of the breast has cloth too, and a thick cup has an inside. Faces are only
/// drawn from the side they run round as hers do.
const DEEP: f32 = 0.080;
/// ogc-cloth has lifted its cloth out of her, so what still lies deeper than this is cloth of another place: that of the
/// front, seen from the underside of the breast.
const LIFTED_DEEP: f32 = 0.020;
const FACING: f32 = 0.6;
/// Below a big breast a loose top lies in deep creases that face less than that. A gap in the cloth all around which there is
/// cloth, and most of which has cloth that faces this much the same way, is such a crease and no hole.
const CREASED: f32 = 0.1;
const CREASES: f32 = 0.8;
/// Cloth is looked for this far around a place that a line finds none over, the nearest first.
const PINS: [f32; 3] = [0.0015, 0.003, 0.005];
/// What covers her as she stands now faces at least this much the same way.
const COVERS: f32 = 0.35;
/// A cup is a thick shell, and its rim turns in towards her. That wall is not cloth over the skin: from this deep on cloth
/// has to face the same way.
const SHALLOW: f32 = 0.006;
const OVER: f32 = 0.060;
/// Room around the breasts in which a garment's faces are looked at.
const AROUND: f32 = 0.05;
/// The skin is looked at in steps of about this much to find where cloth ends.
const STEP: f32 = 0.006;
/// The places found on an edge are at least about the first apart, and those within the second are one line.
const RIMS_APART: f32 = 0.0015;
const EDGE_STEP: f32 = 0.008;
/// Cloth no wider than twice the first is a string, and from twice the second on it holds a breast.
const STRING: f32 = 0.007;
const WIDE: f32 = 0.014;
/// The edge of a cup counts before the edge of a strap that is this much closer.
const PAST_STRAPS: f32 = 0.060;
/// The line a strap draws in the skin goes this far beside it.
const LINE_WIDE: f32 = 0.006;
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
    /// How high up on her that edge is.
    pub ends: f32,
    /// How high the cloth was made over the skin, here or at that edge: whether it is a tight piece or hangs loose.
    pub hang: f32,
    /// 0 for a string, 1 where the cloth at that edge is wide enough to hold a breast.
    pub wide: f32,
    /// 1 under a strap, 0 away from one.
    pub line: f32,
    /// How high the outermost cloth or strap lies over the skin as she stands now, seen the way the skin faces there, and
    /// how far that way a point goes that goes out by one in the mesh.
    pub cover: f32,
    pub grows: f32,
    /// How firmly the cloth here or at that edge holds a breast: 1 tight, 0 hanging loose. Below 0: it does not follow her skin.
    pub holds: f32,
}

pub(crate) const FREE: Cell = Cell { height: None, edge: f32::MAX, rim: 0.0, to: [0.0; 3], ends: 0.0, hang: 0.0, wide: 1.0, line: 0.0, cover: f32::MAX, grows: 1.0, holds: -1.0 };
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

/// The skin around the breasts, for [`cells_at`].
pub fn patch() -> &'static [(V, V)] {
    &SKIN
}

/// A place on her skin, what lies over it, and the area that goes with it.
#[derive(Clone, Copy)]
pub struct Spot {
    pub at: V,
    /// The way the skin goes when it goes out, and the way it faces as she stands: big breasts are far steeper than they
    /// were made.
    pub out: V,
    pub faces: V,
    pub held: Held,
    pub area: f32,
    pub cell: Cell,
    /// How far it comes out where the breasts are pressed together all the way.
    pub meets: f32,
}

/// The places of the patch, for [`Field::swell`] where her own skin is not known. `cells`: over [`patch`].
pub fn patch_spots(cells: &[Cell]) -> impl Iterator<Item = Spot> {
    patch_holds().iter().zip(patch()).zip(cells).filter_map(|((&(held, area), &(at, out)), &cell)| Some(Spot { at, out, faces: out, held: held?, area, cell, meets: 0.0 }))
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

/// Where the line from `o` along `n` meets the face: how high, and the shares of its second and third corner.
fn meets(o: V, n: V, [a, b, c]: [V; 3]) -> Option<(f32, f32, f32)> {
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
    (u >= -1e-4 && v >= -1e-4 && u + v <= 1.0002).then(|| (dot(f, q) / det, u, v))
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
    hang: Vec<[f32; 3]>,
    /// Places in creases of the cloth, see [`CREASED`].
    creases: Near,
    /// Cloth this far under her skin still covers it.
    deep: f32,
}

/// Cloth over a place: how high it is there now, and how high it was made.
#[derive(Clone, Copy)]
struct Hit {
    height: f32,
    hang: f32,
}

const CELL: f32 = 0.02;

impl Grid {
    fn new(faces: Vec<[V; 3]>, hang: Vec<[f32; 3]>, lo: V, hi: V) -> Grid {
        let n: [usize; 3] = std::array::from_fn(|k| ((hi[k] - lo[k]) / CELL) as usize + 1);
        let mut g = Grid { lo, n, cells: vec![Vec::new(); n[0] * n[1] * n[2]], faces: Vec::new(), hang, creases: Near::default(), deep: DEEP };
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
    fn lowest(&self, o: V, n: V) -> Option<Hit> {
        self.lowest_face(o, n).map(|h| h.0)
    }

    fn lowest_face(&self, o: V, n: V) -> Option<(Hit, u32)> {
        // Around a crease too: beside it the line meets cloth further off, and there would be a step.
        let creased = !self.creases.0.is_empty() && self.creases.around(o).next().is_some();
        self.lowest_facing(o, n, if creased { CREASED } else { FACING })
    }

    /// A line can slip through a fold of the cloth. Away from every edge it is over this place when it is around it.
    fn around_pin(&self, o: V, n: V, edge: f32) -> Option<Hit> {
        let aside = cross(n, if n[2].abs() < 0.8 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] });
        let aside = mul(aside, 1.0 / len(aside).max(1e-6));
        let up = cross(n, aside);
        PINS.iter().filter(|&&far| edge > far * 2.0).find_map(|&far| {
            let around = [aside, mul(aside, -1.0), up, mul(up, -1.0)].map(|by| self.lowest(add(o, mul(by, far)), n));
            let mut hits: Vec<Hit> = around.into_iter().flatten().collect();
            hits.sort_unstable_by(|a, b| a.height.total_cmp(&b.height));
            (hits.len() > 2).then(|| hits[1])
        })
    }

    /// Finds the creases of the cloth.
    fn find_creases(&mut self) {
        let bare: Vec<(V, V)> = samples().into_iter().filter(|(p, n)| self.lowest(*p, *n).is_none()).collect();
        let mut near = Near::default();
        bare.iter().enumerate().for_each(|(i, q)| near.put(q.0, i as f32));
        let mut seen = vec![false; bare.len()];
        for from in 0..bare.len() {
            if std::mem::replace(&mut seen[from], true) {
                continue;
            }
            // All bare skin that hangs together with this.
            let (mut gap, mut next) = (vec![from], 0);
            while next < gap.len() {
                for (_, i) in near.around(bare[gap[next]].0).filter(|(way, _)| *way < STEP * 1.3) {
                    if !std::mem::replace(&mut seen[i as usize], true) {
                        gap.push(i as usize);
                    }
                }
                next += 1;
            }
            let creased = gap.iter().filter(|&&i| self.lowest_facing(bare[i].0, bare[i].1, CREASED).is_some()).count();
            if creased as f32 >= gap.len() as f32 * CREASES {
                gap.iter().for_each(|&i| self.creases.put(bare[i].0, 0.0));
            }
        }
    }

    fn lowest_facing(&self, o: V, n: V, facing: f32) -> Option<(Hit, u32)> {
        let mut best: Option<(Hit, u32)> = None;
        self.along(o, n, |f, &[a, b, c]| {
            let along = || { let face = cross(sub(b, a), sub(c, a)); dot(face, n) > facing * len(face) };
            let hit = meets(o, n, [a, b, c]).filter(|h| (-SHALLOW..=OVER).contains(&h.0) || (-self.deep..-SHALLOW).contains(&h.0) && along()).map(|(height, u, v)| {
                let hang = self.hang.get(f as usize).map_or(height, |h| h[0] * (1.0 - u - v) + h[1] * u + h[2] * v);
                (Hit { height, hang }, f)
            });
            // The lowest of those near her skin, else the one closest to it.
            let far = |h: &(Hit, u32)| if h.0.height >= -UNDER { h.0.height } else { OVER - h.0.height };
            best = match (best.take(), hit) { (Some(a), Some(b)) => Some(if far(&a) <= far(&b) { a } else { b }), (a, b) => a.or(b) };
        });
        best
    }

    /// Every face near the line through `o` along `n`, some more than once.
    fn along(&self, o: V, n: V, mut each: impl FnMut(u32, &[V; 3])) {
        let steps = ((OVER + DEEP) / (CELL * 0.5)) as usize + 1;
        let mut last = usize::MAX;
        for s in 0..=steps {
            let h = -DEEP + (OVER + DEEP) * s as f32 / steps as f32;
            let p = sub(add(o, mul(n, h)), self.lo);
            if (0..3).any(|k| p[k] < 0.0 || (p[k] / CELL) as usize >= self.n[k]) {
                continue;
            }
            let c = ((p[0] / CELL) as usize * self.n[1] + (p[1] / CELL) as usize) * self.n[2] + (p[2] / CELL) as usize;
            if c != std::mem::replace(&mut last, c) {
                self.cells[c].iter().for_each(|&f| each(f, &self.faces[f as usize]));
            }
        }
    }
}

/// A garment where it is now: its points and faces.
pub type Lies = (Vec<V>, Vec<[u32; 3]>);

/// The same by where its faces are.
pub struct Worn(Grid);

impl Worn {
    /// `skin`: places of hers now, each with the way it faces.
    pub fn new((points, faces): &Lies, skin: &[(V, V)]) -> Worn {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        skin.iter().for_each(|(p, _)| (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p[k] - DEEP), hi[k].max(p[k] + DEEP))));
        let near = faces.iter().map(|f| f.map(|i| points.get(i as usize).copied().unwrap_or([f32::NAN; 3])))
            .filter(|[a, b, c]| (0..3).all(|k| a[k].min(b[k]).min(c[k]) <= hi[k] && a[k].max(b[k]).max(c[k]) >= lo[k])).collect();
        Worn(Grid::new(near, Vec::new(), lo, hi))
    }

    /// How high the outermost cloth lies over skin at `o` that faces `n`.
    pub fn outmost(&self, o: V, n: V) -> Option<f32> {
        let mut out = f32::MIN;
        self.0.along(o, n, |_, face| {
            let turn = cross(sub(face[1], face[0]), sub(face[2], face[0]));
            if dot(turn, n) > COVERS * len(turn) && let Some((h, ..)) = meets(o, n, *face).filter(|h| (-DEEP..=OVER).contains(&h.0)) {
                out = out.max(h);
            }
        });
        (out > f32::MIN).then_some(out)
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
    /// The same garment as ogc-cloth has lifted it: that is the cloth one sees, so it ends where this ends. How deep the
    /// skin may be pressed still goes by the garment itself, or the two would lift each other.
    lifted: Option<Grid>,
    rims: Vec<Rim>,
    pub cells: Cells,
    /// See [`Cell::holds`].
    pub holds: f32,
}

/// A place where the cloth ends.
#[derive(Clone, Copy)]
struct Rim {
    at: V,
    hit: Hit,
    wide: f32,
}

impl Cloth {
    /// The garment over a place on the skin that faces `n`.
    fn cell(&self, p: V, n: V) -> Cell {
        let near = self.nearest(p, |_| 0.0);
        let over = |g: &Grid| g.lowest(p, n).or_else(|| g.around_pin(p, n, near.map_or(f32::MAX, |e| e.0)));
        let made = over(&self.grid);
        let there = self.lifted.as_ref().map_or(made, over);
        // Where only lifted cloth lies it is as high as at the edge.
        let here = there.and(made.or(near.map(|n| n.1.hit)).or(there));
        let (mut height, hang) = (here.map(|h| h.height), here.map_or(0.0, |h| h.hang));
        let Some((way, mut rim)) = near else { return Cell { height, rim: height.unwrap_or(0.0), hang, holds: self.holds, ..FREE } };
        // A strap holds nothing: what comes out of the cup goes on past it and under it, and it draws a line there.
        let strap = 1.0 - ease(rim.wide * 2.0 - 0.5);
        let mut edge = way;
        let mut line = strap;
        if height.is_none() || strap > 0.5 {
            line *= if height.is_some() { 1.0 } else { 1.0 - ease(way / LINE_WIDE) };
            height = None;
            (edge, rim) = self.nearest(p, |r| (1.0 - r.wide) * PAST_STRAPS).unwrap_or((way, rim));
        }
        Cell { height, edge, rim: rim.hit.height, to: sub(rim.at, p), ends: rim.at[2], hang: if height.is_some() { hang } else { rim.hit.hang }, wide: rim.wide, line, cover: f32::MAX, grows: 1.0, holds: self.holds }
    }

    /// The nearest place where the cloth ends, and the way to it. `more`: such a place counts as this much further off.
    fn nearest(&self, p: V, more: impl Fn(&Rim) -> f32) -> Option<(f32, Rim)> {
        let mut near = [(f32::MAX, usize::MAX); 5];
        for (i, r) in self.rims.iter().enumerate() {
            let d = len(sub(r.at, p)) + more(r);
            if d < near[4].0 {
                near[4] = (d, i);
                near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            }
        }
        // The edge runs from one such place to the next.
        let mut best = (near[0].0, *self.rims.get(near[0].1)?);
        let known = || near.iter().filter_map(|n| self.rims.get(n.1));
        for (i, a) in known().enumerate() {
            for b in known().skip(i + 1) {
                let line = sub(b.at, a.at);
                let long = dot(line, line);
                if long < 1e-10 || long > EDGE_STEP * EDGE_STEP {
                    continue;
                }
                let on = (dot(sub(p, a.at), line) / long).clamp(0.0, 1.0);
                let at = add(a.at, mul(line, on));
                let mix = |a: f32, b: f32| a + (b - a) * on;
                let rim = Rim { at, hit: Hit { height: mix(a.hit.height, b.hit.height), hang: mix(a.hit.hang, b.hit.hang) }, wide: mix(a.wide, b.wide) };
                let d = len(sub(at, p)) + more(&rim);
                if d < best.0 {
                    best = (d, rim);
                }
            }
        }
        Some((len(sub(best.1.at, p)), best.1))
    }

    /// Finds where the cloth ends.
    fn find_rims(&mut self) {
        self.rims = rims(&self.grid);
        let Some(lifted) = &self.lifted else { return };
        let mut rims = rims(lifted);
        for r in &mut rims {
            if let Some((_, made)) = self.nearest(r.at, |_| 0.0) {
                r.hit = made.hit;
            }
        }
        if !rims.is_empty() {
            self.rims = rims;
        }
    }
}

/// Between places on the skin with this cloth over them and places without.
fn rims(grid: &Grid) -> Vec<Rim> {
    let mut rims: Vec<Rim> = Vec::new();
    {
        let (mut under, mut bare) = (Vec::new(), Vec::new());
        for (p, n) in samples() {
            if grid.lowest(p, n).is_some() { under.push((p, n)) } else { bare.push((p, n)) }
        }
        let mut open = Near::default();
        bare.iter().enumerate().for_each(|(i, q)| open.put(q.0, i as f32));
        // The places under it, each with its way to bare skin.
        let mut inside = Near::default();
        under.iter().for_each(|(p, _)| inside.put(*p, open.around(*p).map(|(way, _)| way).fold(WIDE, f32::min)));
        let mut seen = std::collections::HashSet::new();
        for &(p, n) in &under {
            for (_, i) in open.around(p).filter(|(way, _)| *way < STEP * 1.3) {
                let (q, face) = bare[i as usize];
                // Halve the way until it is known to a tenth of a millimetre.
                let (mut low, mut high, mut rim) = (0.0f32, 1.0f32, None);
                for _ in 0..7 {
                    let half = (low + high) * 0.5;
                    let mix = |a: V, b: V| add(mul(a, 1.0 - half), mul(b, half));
                    let face = mix(n, face);
                    let there = grid.lowest(mix(p, q), mul(face, 1.0 / len(face).max(1e-6)));
                    rim = there.or(rim);
                    if there.is_some() { low = half } else { high = half }
                }
                let at = add(p, mul(sub(q, p), (low + high) * 0.5));
                let Some(hit) = rim.or_else(|| grid.lowest(p, n)) else { continue };
                if seen.insert(at.map(|v| (v / RIMS_APART).floor() as i32)) {
                    let inside = inside.around(at).map(|(_, inside)| inside).fold(0.0, f32::max);
                    rims.push(Rim { at, hit, wide: ease((inside - STRING) / (WIDE - STRING)) });
                }
            }
        }
        // The seam of a garment is made of short straight pieces, each of which would show in the skin beside it.
        for _ in 0..2 {
            let old = rims.clone();
            let mut near = Near::default();
            old.iter().enumerate().for_each(|(i, r)| near.put(r.at, i as f32));
            for r in &mut rims {
                let (mut at, mut height, mut hang, mut wide, mut all) = ([0.0; 3], 0.0, 0.0, 0.0, 0.0);
                for (way, i) in near.around(r.at) {
                    let (o, share) = (old[i as usize], (1.0 - way / WIDE).powi(2));
                    at = add(at, mul(o.at, share));
                    (height, hang, wide, all) = (height + o.hit.height * share, hang + o.hit.hang * share, wide + o.wide * share, all + share);
                }
                *r = Rim { at: mul(at, 1.0 / all), hit: Hit { height: height / all, hang: hang / all }, wide: wide / all };
            }
        }
    }
    rims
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
    let near = |points: &[V]| {
        let near = mesh.faces.iter().map(|f| {
            (f.map(|i| points.get(i as usize).copied().unwrap_or([f32::NAN; 3])), f.map(|i| mesh.hang.get(i as usize).copied().unwrap_or(0.0)))
        }).filter(|([a, b, c], _)| (0..3).all(|k| a[k].min(b[k]).min(c[k]) <= hi[k] && a[k].max(b[k]).max(c[k]) >= lo[k]));
        let (near, hang): (Vec<_>, Vec<_>) = near.unzip();
        Grid::new(near, if mesh.hang.is_empty() { Vec::new() } else { hang }, lo, hi)
    };
    let lifted = (!mesh.lifted.is_empty()).then(|| Grid { deep: LIFTED_DEEP, ..near(&mesh.lifted) });
    let mut cloth = Cloth { grid: near(&mesh.points), lifted, rims: Vec::new(), cells: [[FREE; N]; 2], holds: -1.0 };
    let heights: Vec<f32> = skin().filter_map(|(_, _, p)| cloth.grid.lowest(p.0, p.1)).map(|h| h.hang).collect();
    if heights.len() < LEAST {
        return (Over::Nothing, None);
    }
    if heights.iter().filter(|h| h.abs() < 0.0002).count() * 2 > heights.len() {
        return (Over::Skin, None);
    }
    cloth.grid.find_creases();
    if let Some(lifted) = &mut cloth.lifted {
        lifted.find_creases();
    }
    cloth.find_rims();
    for (side, i, p) in skin() {
        cloth.cells[side][i] = cloth.cell(p.0, p.1);
    }
    (Over::Cloth(cloth.cells), Some(cloth))
}

/// 1 for a top that lies so close to her as made that it carries the breasts, 0 for a loose one.
fn carries(off: f32) -> f32 {
    1.0 - ease((off - HOLDS_EASE[0]) / (HOLDS_EASE[1] - HOLDS_EASE[0]))
}

/// How far off her skin a top lies in this size that was made to lie `ease` off: the smallest one lies on her all around.
pub fn ease_in(ease: f32, size: f32) -> f32 {
    ease + (ease.min(EASE_SMALLEST) - ease) * ((1.0 - size) / 0.5).clamp(0.0, 1.0)
}

/// A top that is closed in front holds her a little, however loose. Only an open jacket holds nothing at all.
const LEAST_HOLDS: f32 = 0.001;

/// How firmly a top holds a breast that moves, 0 to 1. `ease`: [`ease_of`] it; one that leaves the underside bare, as a bikini
/// does, holds half. `size`: as shown, a smaller one holds more and a larger one less.
/// `band`: [`has_band`]. `heavy`: [`heavy`], a jacket lies on them with its weight, but for an open one ([`is_open`]).
pub fn holds(ease: Option<f32>, band: bool, size: f32, heavy: f32, open: bool) -> f32 {
    if open { return 0.0 }
    (ease.map_or(HOLDS_BARE, |e| if band { 1.0 } else { carries(e) }) + (1.0 - size) * HOLDS_SMALLER + HEAVY_HOLDS * heavy).clamp(LEAST_HOLDS, 1.0)
}

/// Nothing of a garment runs across the middle of her front, from her hips up to the collarbones: an open jacket. It hangs from
/// her shoulders, and holds nothing. A bikini has a string there, and a swimsuit that is cut deep her belly.
pub fn is_open(points: &[V], faces: &[[u32; 3]]) -> bool {
    const FROM: f32 = -0.20;
    /// Above this a collar can go around her neck.
    const TO: f32 = 0.30;
    /// Halves that meet at a seam are joined.
    const APART: f32 = 0.003;
    !faces.iter().any(|f| {
        let t = f.map(|i| points[i as usize]);
        t.iter().all(|p| p[1] <= -0.02) && t.iter().any(|p| p[0] <= APART) && t.iter().any(|p| p[0] >= -APART) && t.iter().any(|p| p[2] > FROM) && t.iter().any(|p| p[2] < TO)
    })
}

/// How heavy a garment is, 0 for a t-shirt or less, 1 for a jacket: by how much cloth is in it above her hips, inside and
/// lining too. The game's jackets have 0.9 to 1.2 square metres, its t-shirts 0.6 and its bikinis 0.15.
pub fn heavy(points: &[V], faces: &[[u32; 3]]) -> f32 {
    let area = |f: &[u32; 3]| {
        let [a, b, c] = f.map(|i| points[i as usize]);
        if a[2] + b[2] + c[2] < 0.0 { return 0.0 }
        let n = cross(sub(b, a), sub(c, a));
        dot(n, n).sqrt() / 2.0
    };
    ease((faces.iter().map(area).sum::<f32>() - HEAVY.0) / HEAVY.1)
}

/// How far a garment was made to lie off her skin below the nipples, on four fifths of it. `None`: it leaves some of it bare.
pub fn ease_of(made: &Mesh) -> Option<f32> {
    let (_, cloth) = look(&Mesh { points: made.points.clone(), faces: made.faces.clone(), ..Mesh::default() });
    let grid = cloth?.grid;
    let below = patch().iter().filter(|([x, y, z], _)| *y < -0.06 && (0.02..0.14).contains(&x.abs()) && (0.19..0.245).contains(z));
    let (mut all, mut off) = (0, Vec::new());
    for (p, n) in below {
        all += 1;
        off.extend(grid.lowest(*p, *n).map(|h| h.height));
    }
    off.sort_by(f32::total_cmp);
    (off.len() * 10 >= all * 9).then(|| off.get(off.len() * 4 / 5).copied()).flatten()
}

/// A garment that ends right under her breasts and lies close to her ribs there: the band of a bra or a sports top. It holds
/// them, also where its cloth spans the fold below them.
pub fn has_band(made: &Mesh) -> bool {
    let (_, cloth) = look(&Mesh { points: made.points.clone(), faces: made.faces.clone(), ..Mesh::default() });
    let Some(grid) = cloth.map(|c| c.grid) else { return false };
    let off = |from: f32, to: f32| { let mut off: Vec<f32> = patch().iter().filter(|(p, _)| p[1] < -0.06 && (from..to).contains(&p[2])).filter_map(|(p, n)| Some(grid.lowest(*p, *n)?.height)).collect(); off.sort_by(f32::total_cmp); off };
    let band = off(0.16, 0.19);
    off(0.0, 0.16).is_empty() && band.len() > 3 && band[band.len() / 5] < BAND
}

/// How open a garment is below a breast that it holds at the front, 0 to 1: a halter or a bra top that ends on the breast. What
/// covers the underside or leaves the front bare does not count, nor strings and cloth that hangs loose.
pub fn opens_below(cells: &[Cell; N], points: &[MadePoint; N]) -> f32 {
    let share = |(low, high): (f32, f32), of: &dyn Fn(&Cell) -> f32| {
        let (sum, all) = points.iter().zip(cells).filter(|((p, ..), _)| p[1] < -0.06 && (0.02..0.14).contains(&p[0].abs()) && (low..high).contains(&p[2]))
            .fold((0.0, 0.0), |(sum, all), (p, c)| (sum + p.2 * of(c), all + p.2));
        sum / f32::max(all, 1e-9)
    };
    let front = share(FRONT, &|c| if c.height.is_some() { c.wide * snug(c.hang) } else { 0.0 });
    let below = share(BENEATH, &|c| if c.height.is_none() && c.edge < f32::MAX { lower(*c) * c.wide } else { 0.0 });
    ease((front - OPEN_FRONT.0) / OPEN_FRONT.1) * ease((below - OPEN_BELOW.0) / OPEN_BELOW.1)
}

/// How much a top this tight pushes a breast up, 0 to 1: only one that covers all of it, front and underside. And how much it brings
/// it to her body: any that covers some of its front.
fn pushes(cells: &[Cell; N], points: &[MadePoint; N], tight: f32) -> [f32; 4] {
    let (over, all) = points.iter().zip(cells).filter(|((p, ..), _)| p[1] < -0.06 && (0.02..0.14).contains(&p[0].abs()) && (PUSHED.0..PUSHED.1).contains(&p[2]))
        .fold((0.0, 0.0), |(sum, all), (p, c)| (sum + if c.height.is_some() { p.2 * c.wide } else { 0.0 }, all + p.2));
    #[cfg(test)]
    if std::env::var("COVERS").is_ok() { let any = points.iter().zip(cells).filter(|((p, ..), _)| p[1] < -0.06 && (0.02..0.14).contains(&p[0].abs()) && (PUSHED.0..PUSHED.1).contains(&p[2])).map(|(p, c)| if c.height.is_some() { p.2 } else { 0.0 }).sum::<f32>(); println!("LIVE covers {:.2} any {:.2} tight {tight:.2}", over / all, any / all) }
    let [push, brings, flat] = [PUSH_COVERS, BRINGS_FROM, FLAT_FROM].map(|(from, over_so_much)| ease((over / f32::max(all, 1e-9) - from) / over_so_much) * ((tight - PUSH_TIGHT.0) / PUSH_TIGHT.1).clamp(0.0, 1.0));
    let covers = ease((over / f32::max(all, 1e-9) - BRINGS_FROM.0) / BRINGS_FROM.1);
    [push, brings, flat, covers * (1.0 - push) * ((tight - SQUEEZE_TIGHT.0) / SQUEEZE_TIGHT.1).clamp(0.0, 1.0)]
}

/// Two garments over one place: the closer cloth counts, and a bare place has the nearer edge.
fn both(a: Cell, b: Cell) -> Cell {
    match (a.height, b.height) {
        (Some(x), Some(y)) => Cell { height: Some(x.min(y)), hang: a.hang.min(b.hang), holds: a.holds.max(b.holds), ..if a.edge >= b.edge { a } else { b } },
        (Some(_), None) => a,
        (None, Some(_)) => b,
        (None, None) => if a.edge <= b.edge { a } else { b },
    }
}

/// What a place that is under a top is under with a jacket over that: the top, but both hold it. A bare one is under the jacket.
pub fn under_both(top: Cell, jacket: Cell) -> Cell {
    match (top.height, jacket.height) {
        (Some(_), Some(_)) => Cell { holds: top.holds.max(jacket.holds), ..top },
        (None, Some(_)) => jacket,
        _ => top,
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

/// `true` when two readings are of one outfit as it was made, hardly moved by the way she stands.
pub fn alike(a: &[Cloth], b: &[Cloth]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| {
        let off = skin().filter(|(_, _, p)| match (a.grid.lowest(p.0, p.1), b.grid.lowest(p.0, p.1)) {
            (Some(x), Some(y)) => (x.height - y.height).abs() > 0.003,
            (None, None) => false,
            _ => true,
        }).count();
        off <= N / 8
    })
}

/// How far the edges moved from one reading of the same clothes to the next, at all but a tenth of the places beside them.
pub fn edges_moved(a: &[Cloth], b: &[Cloth]) -> f32 {
    const BESIDE: f32 = 0.025;
    if a.len() != b.len() {
        return f32::MAX;
    }
    let mut off: Vec<f32> = a.iter().zip(b).flat_map(|(a, b)| skin().filter_map(move |(side, i, _)| {
        // Inside the edge it counts below nothing, so that a place the edge went over counts in full.
        let [x, y] = [a, b].map(|c| c.cells[side][i]).map(|c| if c.height.is_some() { -c.edge } else { c.edge });
        (x.abs().min(y.abs()) < BESIDE).then(|| (x.clamp(-BESIDE, BESIDE) - y.clamp(-BESIDE, BESIDE)).abs())
    })).collect();
    off.sort_unstable_by(f32::total_cmp);
    off.get(off.len() * 9 / 10).copied().unwrap_or(0.0)
}

/// Has ogc-cloth moved any of these?
pub fn is_lifted(worn: &[Cloth]) -> bool {
    worn.iter().any(|c| c.lifted.is_some())
}

/// How deep a tight top presses at the game's own size, and how much more for each time that size on top (metres shown).
const PRESS: f32 = 0.002;
const PRESS_BIG: f32 = 0.009;
/// The line an edge makes: how deep, and how far inside the edge it fades out.
const CREASE: f32 = 0.003;
const CREASE_WIDE: f32 = 0.014;
/// The line of a strap is this share as deep.
const STRAP: f32 = 0.5;
/// Cloth this close to the skin as made is tight; that far off it hangs loose.
const TIGHT: f32 = 0.006;
const LOOSE: f32 = 0.022;
/// No top presses more than this.
pub const MOST_TIGHT: f32 = 2.5;
/// Flesh comes out within about this way of an edge.
const SPILL: f32 = 0.018;
/// Share of what is pressed away that shows again in [`Field::solve`]; the rest goes up and back into the chest.
const KEEPS: f32 = 0.8;
/// How high the roll beside the cloth is for a top that is as tight as such a top is, on breasts of [`ROLL_SIZE`]
/// times the game's size. It grows with both. The volume that is pressed away says how high it really is, but a narrow
/// top cuts in deeper than it is wide: no less than this share.
const OVER_EDGE: f32 = 0.018;
const ROLL_LEAST: f32 = 0.35;
const ROLL_SIZE: f32 = 1.6;
/// The highest it gets, as shown. The skin itself comes out by about three quarters of it: 5 cm.
const ROLL_MOST: f32 = 0.066;
const STANDS_OFF: f32 = 0.25;
/// A breast that is bare on less than this share of its skin is covered all over, on twice that it is not.
const CLOSED: f32 = 0.10;
/// There the cloth presses by so much more.
const CLOSED_MORE: f32 = 0.6;
/// The mesh is evened out afterwards: less of a roll is left than was asked for, and more goes in along the edges. Measured
/// on 56 tops of the game.
const EVENED: f32 = 1.25;
/// A top this tight presses the breasts together all the way, and no more than this share of the volume goes there.
const MEETS_TIGHT: f32 = 1.25;
const MEETS_TAKES: f32 = 0.6;
/// How far cloth was made to lie off her skin below the nipples, on most of it: a top that covers all of that and lies this
/// close holds the breasts as made, and one that lies this far off hangs loose from them.
const HOLDS_EASE: [f32; 2] = [0.012, 0.0155];
/// See [`holds`].
const HOLDS_BARE: f32 = 0.5;
/// Square metres of cloth from which on a garment is heavy, how many more until it is a jacket, and how much more that holds.
const HEAVY: (f32, f32) = (0.6, 0.5);
const HEAVY_HOLDS: f32 = 0.5;
/// See [`ease_in`].
const EASE_SMALLEST: f32 = 0.006;
/// A band lies no farther off her ribs than this.
const BAND: f32 = 0.005;
const HOLDS_SMALLER: f32 = 2.0;
/// Such a top carries them: it is no less tight than this, and presses them together all the way.
const HOLDS: f32 = 0.6;
/// And lifts them by this much, as shown.
const LIFTS: f32 = 0.010;
/// What finds no room beside the cloth stays under it, flatter in front, and comes out between the breasts and at the sides:
/// by no more than this, as shown. ogc-cloth keeps the cloth on it.
const SPREAD_MOST: f32 = 0.030;
const SPREADS: f32 = 0.2;
/// From this far in from the edge.
const SPREAD_FROM: f32 = 0.030;
/// If that is not enough either, the cloth presses no less deep than this share.
const IN_LEAST: f32 = 0.4;
/// Breasts this small have nothing that could come out.
const ROLL_NONE: f32 = 0.8;
/// The skin comes out right at the edge, steep there and ever flatter to the top, like the side of something round: up
/// after this share of its height, but no closer and no further than this. Slow at first it is a flat strip along the edge
/// with a ridge behind it, and too steep a fold.
const ROLL_ROUND: f32 = 0.5;
const ROLL_RISE: [f32; 2] = [0.006, 0.014];
/// It starts this far under the cloth, which lies on it and ends on its slope: what shows beside the edge is the bulge, also
/// where the cloth slides a little while she moves.
const ROLL_BEFORE: f32 = 0.008;
const ROLL_STEEP: f32 = 0.7;
/// From there it goes down to the chest over this way.
const ROLL_GONE: f32 = 0.090;
/// More than 1: full for longer, a round breast from the chest down and no lip on a flat one.
const ROLL_FULL: f32 = 1.4;
/// The skin comes up to the edge of the cloth from no further below than this.
const GAP: f32 = 0.030;
/// Skin stays this far under cloth.
const BELOW: f32 = 0.0015;
/// And no further under it than this more.
const SLACK: f32 = 0.0015;
/// Way over which the skin leaves the line of the edge for the cloth itself.
const EDGE_WIDE: f32 = 0.014;
/// Way over which the skin turns in at an edge: ever slower, so that the breast gets flat there and not hollow. Right at the
/// edge it begins softly.
const ROLL: f32 = 0.040;
const ROLL_FROM: f32 = 0.010;
/// A top in the smallest size pulls its edge in by this much, as shown, and by no less than this share of how deep it presses
/// further in: a cup that only presses in its middle takes the round shape away, and the breast is a plate.
const DIGS: f32 = 0.006;
const DIGS_SHARE: f32 = 0.5;
/// An edge that lies in her skin is lifted out of it by ogc-cloth: no more of that counts, in the mesh as made.
const RIM_IN: f32 = 0.002;
/// No point goes further than this in, and out (as shown).
const MOST_IN: f32 = 0.045;
const MOST_OUT: f32 = 0.014;
/// Under cloth that nothing lifts it goes in this far.
const MOST_BACK: f32 = 0.050;
/// How strongly neighbours hold together.
const SHEET: f32 = 0.35;
const ROUNDS: usize = 60;

pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// The round lip at this way from the edge of the cloth, 0..1, for skin that comes up by `high` there.
fn lip(edge: f32, high: f32) -> f32 {
    let on = (edge / (high * ROLL_ROUND).clamp(ROLL_RISE[0], ROLL_RISE[1])).min(1.0);
    // A high one would be a fold, not a roll, as steep as that.
    (on * (2.0 - on)).powf(ROLL_STEEP + (1.0 - ROLL_STEEP) * ease((high - 0.012) / 0.014))
}

/// Below a band the roll is over after this way: there the ribs begin sooner.
const LOWER_GONE: f32 = 0.055;
/// What is pressed away goes up where it can. Below a cup the skin then goes in with it and comes back over this way, and only
/// this share of the roll is left there: a lip makes a square corner of the round underside. Where there is no room above, it
/// goes down.
const LOWER_GOES: f32 = 0.050;
const LOWER_ROLL: f32 = 0.4;
/// That is for an edge down here. One as high as the second leaves enough of the breast bare below to come out there too.
const LOW_EDGE: [f32; 2] = [0.240, 0.270];

/// How high her nipples are in the mesh as made.
const APEX: f32 = 0.2635;
/// She stands upright, and the breast weighs: at the bottom it comes out by this share more than at the height of the
/// nipple, at the top by as much less. That far off is the bottom.
const WEIGHT: f32 = 0.15;
const WEIGHT_WAY: f32 = 0.08;
/// So much less comes out at the side of a breast, and where it faces down and lies on the ribs.
const AT_THE_SIDE: f32 = 0.35;
const UNDERNEATH: f32 = 0.8;
/// How far what comes out sinks: where the skin faces down, and at the side.
const SINKS: f32 = 0.30;
const SINKS_ASIDE: f32 = 0.12;
/// Between the breasts there is no room to the middle, big ones touch. There they go to the front, and up or down.
const TOGETHER: f32 = 0.85;
const TOGETHER_UP: f32 = 0.35;

/// A roll may get this share as high as a top this tight gives at least, when it is more than what is pressed away. The rest
/// comes from the bare skin away from the edges: it goes back by this much at most, from this far from an edge on.
const KEPT_LEAST: f32 = 0.6;
const SETTLES: f32 = 0.003;
const SETTLES_FROM: f32 = 0.018;
const SETTLES_OVER: f32 = 0.022;
const KEEP_ROUNDS: usize = 7;

/// How far skin turns to the middle, 0..1.
pub fn inner(at: V, out: V) -> f32 {
    ease((-out[0] * at[0].signum() - 0.15) / 0.45)
}

/// How easily the breast comes out here, against the skin that faces forward at the height of the nipple.
fn room(at: V, out: V) -> f32 {
    let aside = ease((out[0] * at[0].signum() - 0.3) / 0.45);
    let weight = 1.0 - WEIGHT * ((at[2] - APEX) / WEIGHT_WAY).clamp(-1.0, 1.0);
    weight * (1.0 - AT_THE_SIDE * aside) * (1.0 - UNDERNEATH * ease((-out[2] - 0.1) / 0.5))
}

/// How much of a breast that is covered all over goes this way: together and to the sides, 0..1.
fn sideways(at: V, out: V) -> f32 {
    inner(at, out).max(ease((out[0] * at[0].signum() - 0.25) / 0.4))
}

/// Where the breast stands high when it is pushed up: from above the nipple to under the collarbone, 0..1.
fn above(at: V) -> f32 {
    ease((at[2] - PUSH_UP[0]) / PUSH_UP[1]) * (1.0 - ease((at[2] - PUSH_UP[2]) / PUSH_UP[3])) * (1.0 - ease((at[0].abs() - 0.105) / 0.040))
}

/// The way the breast goes where it comes out here. `faces`: see [`Spot`].
pub fn flow(at: V, out: V, faces: V) -> V {
    let inner = inner(at, faces);
    let up = ((at[2] - APEX + 0.02) / 0.04).clamp(-1.0, 1.0) * TOGETHER_UP * inner;
    let sinks = SINKS * ease(-faces[2] / 0.5) + SINKS_ASIDE * ease((faces[0] * at[0].signum() - 0.3) / 0.45);
    let to = [out[0] * (1.0 - TOGETHER * inner), out[1], out[2] + up - sinks];
    mul(to, 1.0 / len(to).max(1e-6))
}

/// How far bare skin goes at this way from the edge of the cloth: at the edge as far as the edge, from there up to a roll
/// that is `high`, which stays full and round and ends at the chest. `lower`: 1 below a band.
/// `round`: 1 where the skin goes in with the edge ([`LOWER_GOES`]).
/// `before`: how far under the cloth the roll began.
pub fn bare(way: f32, before: f32, edge: f32, high: f32, lower: f32, round: f32) -> f32 {
    let (low, over) = (edge.min(0.0), edge.max(0.0));
    let on = (way / (ROLL_GONE + (LOWER_GONE - ROLL_GONE) * lower)).min(1.0);
    let lip = lip(way + before, high - low);
    let out = high * lip * (1.0 - ease(on.powf(ROLL_FULL)));
    let goes = (1.0 - lip) * (1.0 - round) + (1.0 - ease(way / LOWER_GOES)) * round;
    low * goes + over * (-way / SPILL.max(over * 2.0)).exp() + out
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
/// 1 at the lower edge of a garment, 0 at the upper one and at the sides.
pub fn lower(cell: Cell) -> f32 {
    let up = cell.to[2] / cell.edge.max(1e-4) * if cell.height.is_some() { -1.0 } else { 1.0 };
    ease((up - 0.2) / 0.6)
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

/// Fat of the breast goes no further up her chest than this (just below the collarbone, metres in the mesh as made).
pub const COLLAR: f32 = 0.420;

/// How freely the fat between a breast and the collarbone moves, 0 to 1. 0 elsewhere: what lies at the side of her ribs only
/// gives way when she lies down, and nothing here knows that yet.
pub fn chest([x, y, z]: V) -> f32 {
    if z > 0.26 { ease((COLLAR - z) / 0.060) * (1.0 - ease((x.abs() - 0.125) / 0.045)) * ease(-y / 0.03) } else { 0.0 }
}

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
    /// How high the skin of each breast comes out beside the cloth, as shown, and what share of its way in is left to it.
    high: [f32; 2],
    goes_in: [f32; 2],
    /// 1 for a breast that is covered all over, 0 where more than a little of it is bare.
    closed: [f32; 2],
    /// Under the cloth, at the sides and between the breasts: how much less it goes in there, 0..1, and how far it comes out.
    less: [f32; 2],
    spread: [f32; 2],
    /// How much they are pressed together, 0..1.
    meets: [f32; 2],
    /// The lowest and the highest that `high` may be, and how far bare skin away from every edge goes back for what stands
    /// up beside the cloth ([`Field::keep`]).
    between: [f32; 2],
    settles: [f32; 2],
    /// How much of what is pressed away finds room above the cloth, 0..1: that much the underside keeps its shape.
    rises: [f32; 2],
    tight: f32,
    size: f32,
    /// Nothing lifts the cloth onto her: the skin has to stay under it wherever it lies.
    alone: bool,
    /// How much the top carries the breasts as it was made, 0..1.
    carries: f32,
    /// How open it is below them ([`opens_below`]), the same for both.
    opens: f32,
    /// How much it pushes them up, 0..1: a small top that covers all of a breast presses it to the body, in from the side, and what
    /// finds no room there stands high and round above.
    pushes: [f32; 2],
    /// How much it presses them together from the sides, 0..1: a small top that covers some of the front but not all, as a
    /// bikini. One that covers all does that by pushing.
    squeezes: [f32; 2],
    /// How much it brings them to her body, 0..1: every small top does.
    brings: [f32; 2],
    /// By how much of her front is under it: a few triangles of cloth press her flat hardly at all.
    flat: [f32; 2],
    /// How far she comes out where there is room for what that takes: above, and beside when nothing presses her there.
    fills: [f32; 2],
}

impl Field {
    /// `tight`: 0 presses nothing, 1 as such a top does, 2 far too small. `size`: of the breasts, 1 = the game's own.
    pub fn solve(cells: &Cells, tight: f32, size: f32) -> Field {
        let size = size.clamp(0.5, 4.0);
        let tight = tight.clamp(0.0, MOST_TIGHT);
        let [left, right] = [(&cells[0], &LEFT), (&cells[1], &RIGHT)].map(|(c, p)| { pushes(c, p, tight) });
        let mut out = Field { way: [[0.0; N]; 2], high: [(OVER_EDGE * tight).min(ROLL_MOST); 2], goes_in: [1.0; 2], closed: [0.0; 2], less: [0.0; 2], spread: [0.0; 2], meets: [0.0; 2], between: [0.0; 2], settles: [0.0; 2], rises: [1.0; 2], tight, size, alone: false, carries: 0.0, pushes: [left[0], right[0]], squeezes: [left[3], right[3]], brings: [left[1], right[1]], flat: [left[2], right[2]], fills: [0.0; 2], opens: (opens_below(&cells[0], &LEFT) + opens_below(&cells[1], &RIGHT)) / 2.0 };
        for (side, points) in [&LEFT, &RIGHT].into_iter().enumerate() {
            let cells = &cells[side];
            let deep = deep(tight, size);
            // Skin that hangs on the ribs has little to give.
            let gives: [f32; N] = std::array::from_fn(|i| gives(points[i].3));
            let mut want = [0.0f32; N];
            let mut spill = [0.0f32; N];
            for i in 0..N {
                match cells[i].height {
                    Some(_) => want[i] = -(deep + line(tight, size, cells[i].edge)) * snug(cells[i].hang) * gives[i] * cells[i].wide.max(STRING_PRESS),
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

    /// The same for a top that lies `ease` off her skin as made ([`ease_of`]).
    pub fn solve_for(cells: &Cells, tight: f32, size: f32, ease: Option<f32>) -> Field {
        let carries = ease.map_or(0.0, carries);
        Field { carries, ..Field::solve(cells, tight.max(HOLDS * carries), size) }
    }

    /// `alone`: ogc-cloth does not hold this outfit.
    pub fn alone(self, alone: bool) -> Field {
        Field { alone, ..self }
    }

    /// How far skin that would go `way` has to stay back to be under the cloth, as shown.
    pub fn back(&self, cell: Cell, way: f32) -> f32 {
        if self.alone { (way * cell.grows - cell.cover + BELOW).clamp(0.0, MOST_BACK) } else { 0.0 }
    }

    /// Where the breast goes. It keeps its volume: what the cloth presses away on each of them comes out of the skin that is
    /// bare, as high as that takes. The less room there is, the higher, and where there is none the cloth presses less in.
    pub fn swell(&mut self, spots: impl IntoIterator<Item = Spot>) {
        // Bare skin near the edge that comes out as far as the roll is high, and all other.
        let (mut gone, mut open, mut under): ([f32; 2], [Vec<(Spot, f32)>; 2], [f32; 2]) = Default::default();
        let (mut middle, mut aside_gone) = ([0.0f32; 2], [0.0f32; 2]);
        let spots: Vec<Spot> = spots.into_iter().collect();
        let mut areas = [[1e-9f32, 0.0]; 2];
        for s in &spots {
            let area = s.area * s.held.gives;
            areas[s.held.side][0] += area;
            areas[s.held.side][1] += if s.cell.height.is_none() { area } else { 0.0 };
        }
        self.closed = areas.map(|[all, bare]| if self.alone { 0.0 } else { 1.0 - ease((bare / all - CLOSED) / CLOSED) });
        for s in spots {
            middle[s.held.side] += s.meets * s.held.gives.max(s.held.swells) * s.area;
            match s.cell.height {
                Some(_) => {
                    let aside = self.aside(s.at, s.faces, s.cell);
                    // What goes in there. Where the cloth stands off her it is less than a top this tight presses away, but it
                    // is pulled tight all the same: some of that counts.
                    let deep = self.deep(s.held) * snug(s.cell.hang) * s.cell.wide.max(STRING_PRESS) * s.held.gives;
                    let goes = -self.level(s.held, s.cell, self.edge(s.cell), 0.0, 0.0);
                    let deep = goes.max(0.0) + (deep - goes).max(0.0) * STANDS_OFF;
                    gone[s.held.side] += deep * s.area;
                    aside_gone[s.held.side] += deep * aside * s.area;
                    under[s.held.side] += aside * s.held.swells * s.area * dot(s.out, flow(s.at, s.out, s.faces));
                }
                None => {
                    let room = self.lets_out(s.cell) * room(s.at, s.faces);
                    if room > 1e-3 && s.held.swells > 1e-3 {
                        open[s.held.side].push((s, room));
                    }
                }
            }
        }
        let grown = ((self.size - ROLL_NONE) / (ROLL_SIZE - ROLL_NONE)).max(0.0);
        let (least, most) = (OVER_EDGE * self.tight * grown.min(1.4) * ROLL_LEAST, ROLL_MOST * grown.min(1.0));
        self.between = if self.tight > 0.0 { [least * KEPT_LEAST, most] } else { [0.0; 2] };
        for side in 0..2 {
            gone[side] *= EVENED;
            aside_gone[side] *= EVENED;
            // First they are pressed together, as far as what is pressed away fills the room between them.
            let share = if middle[side] > 1e-9 { (gone[side] * MEETS_TAKES / middle[side]).min(1.0) } else { 1.0 };
            self.meets[side] = (((self.tight / MEETS_TIGHT).min(1.0) * share).max(self.carries) * (1.0 - OPEN_APART * self.opens)).max(self.squeezes[side]);
            gone[side] = (gone[side] - middle[side].max(0.0) * self.meets[side]).max(0.0);
            let rolls = |f: &Field, high: f32, above: bool| -> f32 {
                open[side].iter().map(|(s, room)| {
                    let share = if above { 1.0 - lower(s.cell) } else { f.rolls(s.held, s.cell) };
                    let high = (high * room * share).min(ROLL_MOST) / self.size.max(1.0);
                    bare(s.cell.edge, f.before(), 0.0, high, lower(s.cell) * s.cell.wide, f.round(s.held, s.cell)) * s.held.swells * s.area * dot(s.out, flow(s.at, s.out, s.faces))
                }).sum()
            };
            self.rises[side] = if gone[side] > 0.0 { (rolls(self, most, true) / gone[side]).min(1.0) } else { 1.0 };
            let of = *self;
            let out = |high: f32| rolls(&of, high, false);
            let (mut low, mut high) = (0.0, most);
            let full = out(most);
            if full > gone[side] {
                for _ in 0..8 {
                    let mid = (low + high) / 2.0;
                    if out(mid) < gone[side] { low = mid } else { high = mid }
                }
            }
            self.high[side] = if self.tight > 0.0 { high.max(least).min(most) } else { 0.0 };
            let left = (gone[side] - full).max(0.0);
            // Under the cloth it goes in less at the sides and in the middle, and some of it comes out there: all that is left
            // when that is not enough.
            let less = (left / aside_gone[side].max(1e-9)).min(1.0);
            let spread = if under[side] > 1e-9 { ((left - aside_gone[side]).max(left * SPREADS) / under[side]).min((SPREAD_MOST + PUSH_MORE * self.pushes[side]) / self.size.max(1.0)) } else { 0.0 };
            // Above it stands no less high than that.
            let spread = spread.max(PUSH_ROUND * self.pushes[side] * grown.min(1.0) / self.size.max(1.0));
            (self.less[side], self.spread[side]) = (less, spread);
            self.goes_in[side] = if left > 0.0 { ((full + spread * under[side] + less * aside_gone[side]) / gone[side]).clamp(IN_LEAST, 1.0) } else { 1.0 };
        }
    }

    #[cfg(test)]
    pub fn swells(&self) -> [[f32; 2]; 5] {
        [self.high, self.goes_in, self.spread, self.meets, self.settles]
    }

    /// The way of any place on the skin, `out` or as [`flow`] says. The 130 points are too far apart to show an edge, so a
    /// finer mesh gets the shape itself, with the swelling that was found for the breast it belongs to.
    #[cfg(test)]
    pub fn at(&self, (at, out): (V, V), held: Held, cell: Cell) -> f32 {
        self.level(held, cell, self.edge(cell), self.roll((at, out), held, cell), lower(cell))
    }

    /// How far the skin goes at the edge of the cloth to touch it. Into her only for a top that presses.
    pub fn edge(&self, cell: Cell) -> f32 {
        snug(cell.hang) * ((cell.rim - BELOW).max(-RIM_IN) - self.digs()).clamp(-self.deepest(), GAP) * cell.wide
    }

    /// How much further the edge goes in than the cloth lies as made: ogc-cloth keeps the cloth on her skin.
    fn digs(&self) -> f32 {
        if self.alone { 0.0 } else { (DIGS * self.tight / MOST_TIGHT / self.size.max(1.0)).max(DIGS_SHARE * deep(self.tight, self.size)) }
    }

    /// Breasts far bigger than the game's stick out of the cloth by centimetres, and ogc-cloth lifts the cloth onto them. So
    /// they go in only as deep as a top this tight presses.
    fn deepest(&self) -> f32 {
        (deep(self.tight, self.size) + line(self.tight, self.size, 0.0)).min(MOST_IN / self.size)
    }

    /// The same as [`Field::at`] for an edge that stands at `edge` and a roll that is `high` there, `lower` as [`lower`].
    pub fn level(&self, held: Held, cell: Cell, edge: f32, high: f32, lower: f32) -> f32 {
        let way = match cell.height {
            // Under it the skin turns in over some way, and stays below the cloth.
            Some(h) => {
                let deep = (self.deep(held) * self.goes_in[held.side] + line(self.tight, self.size, cell.edge)) * snug(cell.hang) * cell.wide.max(STRING_PRESS);
                let on = (cell.edge / ROLL).min(1.0);
                let (inside, below) = (on * (2.0 - on) * ease(cell.edge / ROLL_FROM), edge.min(self.top(cell, h, edge)).max(-self.deepest()));
                // ogc-cloth keeps the cloth on her skin, however deep that goes. Without it she goes no deeper than the cloth: she
                // would be smaller than her cup, and one could look into it.
                let least = if self.alone { (h - BELOW - SLACK).min(0.0) } else { f32::MIN };
                let deep = (-deep.min(MOST_IN / self.size)).max(least);
                below * (1.0 - inside) + deep * inside + self.starts(held, cell, edge, high)
            }
            None => bare(cell.edge, self.before(), edge, high, lower * cell.wide, self.round(held, cell)) - cell.line * CREASE * STRAP * self.tight / self.size,
        };
        way * if way > 0.0 { held.swells } else { held.gives }
    }

    /// Skin under cloth that stands this high over the skin as made comes no higher than this. A top that presses nothing
    /// lets it be as it was made. `high`: see [`Field::level`].
    pub fn under(&self, held: Held, cell: Cell, height: f32, edge: f32, high: f32) -> f32 {
        self.top(cell, height, edge).max(-self.deepest()) + self.starts(held, cell, edge, high)
    }

    /// Only cloth that is lifted onto her can lie on the roll.
    fn before(&self) -> f32 {
        if self.alone { 0.0 } else { ROLL_BEFORE }
    }

    /// How much higher skin under the cloth stands for the roll that starts there. At the edge it is as high as [`bare`] says.
    fn starts(&self, held: Held, cell: Cell, edge: f32, high: f32) -> f32 {
        if high <= 0.0 || cell.edge >= self.before() {
            return 0.0;
        }
        let low = edge.min(0.0);
        lip(self.before() - cell.edge, high - low) * (high - low * (1.0 - self.round(held, cell)))
    }

    /// Next to the edge it follows the edge, which is smooth, and the cloth further in. ogc-cloth lifts the cloth that
    /// little.
    fn top(&self, cell: Cell, height: f32, edge: f32) -> f32 {
        let inside = ease((cell.edge - 0.004) / EDGE_WIDE);
        (height - BELOW) * inside + (height - BELOW).max(edge) * (1.0 - inside)
    }

    /// How deep a top this tight presses. All of a breast that is covered all over is held.
    fn deep(&self, held: Held) -> f32 {
        deep(self.tight, self.size) * (1.0 + CLOSED_MORE * self.closed[held.side])
    }

    /// How much of [`Field::spread`] there is under the cloth here. None beside its edge, and none under cloth that nothing
    /// lifts.
    fn aside(&self, at: V, out: V, cell: Cell) -> f32 {
        if self.alone { return 0.0 }
        let push = self.pushes[usize::from(at[0] < 0.0)];
        (sideways(at, out) * (1.0 - push) + push * above(at).max(inner(at, out) * PUSH_BETWEEN)) * self.lets_out(cell) * ease(cell.edge / SPREAD_FROM)
    }

    /// How far skin comes out here under the cloth, and which share of its way in it does not go.
    pub fn spread(&self, (at, out): (V, V), held: Held, cell: Cell) -> (f32, f32) {
        let aside = if cell.height.is_some() && self.less[held.side].max(self.spread[held.side]) > 0.0 { self.aside(at, out, cell) } else { 0.0 };
        (self.spread[held.side] * aside * held.swells, aside * self.less[held.side])
    }

    /// The same, but each breast is as large as before: `grows` tells by how much one is larger with a field. The roll gets
    /// lower or higher for it, and when it is as low as it may be, the bare skin away from it goes back.
    pub fn keep(mut self, grows: impl Fn(&Field) -> [f32; 2]) -> Field {
        let [least, most] = self.between;
        if most <= 0.0 {
            return self;
        }
        // One number for both, per breast: below 0 the skin goes back, above it the roll grows.
        let with = |v: [f32; 2]| {
            let mut f = self;
            for side in 0..2 {
                f.high[side] = least + (most - least).max(0.0) * v[side].clamp(0.0, 1.0);
                f.fills[side] = FILLS / f.size.max(1.0) * (v[side] - 1.0).max(0.0);
                f.settles[side] = SETTLES * (-v[side]).max(0.0);
            }
            f
        };
        let (mut low, mut high) = ([-1.0f32; 2], self.brings.map(|b| if b > 0.0 && !self.alone { 2.0f32 } else { 1.0 }));
        let taken = [0, 1].map(|s| self.taken(s));
        for _ in 0..KEEP_ROUNDS {
            let mid = std::array::from_fn(|s| (low[s] + high[s]) / 2.0);
            let grown = grows(&with(mid));
            (0..2).for_each(|s| if grown[s] < taken[s] { low[s] = mid[s] } else { high[s] = mid[s] });
        }
        self = with(std::array::from_fn(|s| (low[s] + high[s]) / 2.0));
        self
    }

    /// How far bare skin goes back here, for the roll beside the cloth to be made of her own volume.
    pub fn settle(&self, held: Held, cell: Cell, inner: f32) -> f32 {
        if cell.height.is_some() { 0.0 } else { self.settles[held.side] * held.gives * ease((cell.edge - SETTLES_FROM) / SETTLES_OVER) * (1.0 - inner) }
    }

    /// How much of her there is less in front for being brought to her body (as made, cubic metres).
    fn taken(&self, side: usize) -> f32 {
        if self.alone { return 0.0 }
        let by = BRINGS_BACK * self.brings[side] * self.flat[side] * (self.size - ROLL_NONE).clamp(0.0, 1.0) / self.size.max(1.0);
        [&LEFT, &RIGHT][side].iter().map(|p| gives(p.3) * p.2 * (-p.1[1]).max(0.0) * by).sum()
    }

    /// How far any place comes out for that.
    pub fn filled(&self, (at, faces): (V, V), held: Held) -> f32 {
        let most = self.fills[held.side];
        if most <= 0.0 { return 0.0 }
        let beside = ease((faces[0] * at[0].signum() - 0.25) / 0.4) * (1.0 - self.pushes[held.side]);
        most * held.swells * above(at).max(beside).max(inner(at, faces) * PUSH_BETWEEN)
    }

    /// How far a place of the mesh as made goes to the middle of her from the side of a breast, for a top that presses them
    /// together from the sides: as shown [`SIDES_IN`], nothing in the middle and nothing on her arms.
    pub fn from_the_side(&self, at: V, side: usize) -> f32 {
        let aside = at[0].abs();
        let here = ease((aside - SIDES_FROM[0]) / SIDES_FROM[1]) * (1.0 - ease((aside - 0.16) / 0.04))
            * ease((at[2] - 0.17) / 0.05) * (1.0 - ease((at[2] - 0.32) / 0.06)) * ease(-at[1] / 0.05);
        -at[0].signum() * SIDES_IN * self.squeezes[side] * here / self.size.max(1.0)
    }

    /// How much of the way to the other breast this one is pressed.
    pub fn meets(&self, held: Held) -> f32 {
        self.meets[held.side]
    }

    /// How high the roll stands beside the cloth here.
    pub fn roll(&self, (at, out): (V, V), held: Held, cell: Cell) -> f32 {
        (self.high[held.side] * self.lets_out(cell) * room(at, out) * self.rolls(held, cell)).min(ROLL_MOST) / self.size.max(1.0)
    }

    /// How much the underside keeps its shape here, and which share of the roll there is.
    fn round(&self, held: Held, cell: Cell) -> f32 {
        lower(cell) * self.rises[held.side] * (1.0 - ease((cell.ends - LOW_EDGE[0]) / (LOW_EDGE[1] - LOW_EDGE[0])))
    }
    fn rolls(&self, held: Held, cell: Cell) -> f32 {
        1.0 - (1.0 - LOWER_ROLL) * self.round(held, cell)
    }

    /// 1 beside cloth that holds a breast, 0 beside a string or cloth that hangs loose.
    fn lets_out(&self, cell: Cell) -> f32 {
        cell.wide * snug(cell.hang)
    }

    /// What the breast bones can show of it: the way along the chest (up, together). A bone cannot flatten a breast,
    /// so the way in and out is left out.
    pub fn press(&self, size: f32) -> Press {
        let mut way = [[0.0; 3]; 2];
        // What is open below holds them from above: higher and further to the side, and they hang out of it.
        let big = (size - ROLL_NONE).clamp(0.0, 1.0);
        let open = if self.alone { 0.0 } else { self.opens * big };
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
            let push = if self.alone { 0.0 } else { self.pushes[side] * big };
            let bring = if self.alone { 0.0 } else { self.brings[side] * big };
            let squeeze = if self.alone { 0.0 } else { self.squeezes[side] * big };
            let aside = (OPEN_ASIDE * open * (1.0 - squeeze) - PUSH_IN * push - SQUEEZE_IN * squeeze) * points[0].0[0].signum();
            let w = mul(w, (MOST_BONE / len(w).max(1e-9)).min(1.0));
            // Pushed to the middle they are not let out to the sides by what presses there.
            let w = add([w[0] * (1.0 - push.max(squeeze)), w[1], w[2]], [aside, BRINGS_BACK * bring, (LIFTS * self.carries * big).max(OPEN_LIFTS * open).max(PUSH_LIFTS * push)]);
            way[side] = [dot(turn[0], w), dot(turn[1], w), dot(turn[2], w)];
        }
        Press { way }
    }
}

#[cfg(test)]
pub(super) fn to_parent() -> [[V; 3]; 2] {
    [TO_PARENT_L, TO_PARENT_R]
}

/// The front and the underside of a breast (heights in the mesh as made), and from what share of the one covered and of the
/// other bare on a top is open below, over how much more all the way.
const FRONT: (f32, f32) = (0.235, 0.290);
const BENEATH: (f32, f32) = (0.180, 0.225);
const OPEN_FRONT: (f32, f32) = (0.35, 0.35);
const OPEN_BELOW: (f32, f32) = (0.25, 0.35);
/// Such a top holds a big breast this much higher and further to its side, and presses them together so much less.
const OPEN_LIFTS: f32 = 0.014;
const OPEN_ASIDE: f32 = 0.010;
const OPEN_APART: f32 = 0.7;
/// What of a breast has to be covered to be pushed up, by which share and over how much more, and by a top how tight.
const PUSHED: (f32, f32) = (0.200, 0.290);
const PUSH_COVERS: (f32, f32) = (0.80, 0.15);
const PUSH_TIGHT: (f32, f32) = (0.90, 0.85);
/// Then the breasts themselves go so far up, to the middle and to the body, and what is pressed away in front and at the sides comes
/// out above, there, and so much of it between them.
const PUSH_LIFTS: f32 = 0.055;
const PUSH_IN: f32 = 0.016;
/// A small top that leaves part of the front bare moves each breast so far to the middle (user 2026-12-30: a bikini set small
/// is to press them more together from the sides), from this tight on and over so much more all the way.
const SQUEEZE_IN: f32 = 0.032;
const SQUEEZE_TIGHT: (f32, f32) = (0.25, 1.0);
/// And her skin goes in so far from the outside (user 2026-12-30: 5 cm more, then still more), ever more from so far off the middle on.
const SIDES_IN: f32 = 0.065;
const SIDES_FROM: [f32; 2] = [0.030, 0.080];
/// A small top of any kind brings them so far to her body: one that covers this share of the front, over so much more all the way.
const BRINGS_BACK: f32 = 0.058;
const BRINGS_FROM: (f32, f32) = (0.02, 0.10);
const FLAT_FROM: (f32, f32) = (0.05, 0.35);
const FILLS: f32 = 0.045;
const PUSH_UP: [f32; 4] = [0.275, 0.035, 0.375, 0.045];
const PUSH_BETWEEN: f32 = 0.8;
const PUSH_MORE: f32 = 0.040;
const PUSH_ROUND: f32 = 0.032;
/// The breast bones go no further than this for a top.
const MOST_BONE: f32 = 0.020;

/// Way of each breast (left, right) in the axes of the bone its spring bone hangs on, metres.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Press {
    pub way: [V; 2],
}
