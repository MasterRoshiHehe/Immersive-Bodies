//! Pieces that are stuck on her skin: pasties, tape. They hold nothing, so the flesh under them moves as if it were bare,
//! and they go where the skin under them goes.
//!
//! The game hangs them on bones of their own, and on breasts of twice the size those take them up to a centimetre off her
//! skin or into it. So each point is put where the skin's bones take the spot it was made on, and that place is taken back
//! through its own bones.

use super::super::sits::{Hold, Place, holds, names};
use super::along::{On, closest, lies};
use super::*;

/// All of such a piece was made at most this far from her skin, in the middle mesh and in the others, which are coarser.
pub(super) const ON_HER: [f32; 2] = [0.010, 0.020];
pub(super) const MOST_POINTS: usize = 3_000;
/// Each part that hangs together is at most this large: what goes from one breast to the other or around her holds them.
const MOST_WIDE: f32 = 0.16;
/// Its faces are larger than those of the skin, so where that is rounder now than it was made, it would come through. What
/// was made this close to one of its faces is held this far under it, and no further off than the last.
const BESIDE: f32 = 0.006;
const CLEAR: f32 = 0.0004;
const DEEPEST: f32 = 0.025;
const PRESSES: usize = 5;
/// Skin that faces away from where it did by more than this lies in folds.
const CRUMPLED: f32 = 0.7;
/// A nipple was made no deeper under it than this.
const UNDER: (f32, f32) = (-0.001, 0.012);
/// Her nipples end this far under a piece that lies over them.
const PRESSED: f32 = 0.0003;
/// They stand out through it by no more than this as made.
const STANDS_OUT: f32 = 0.015;

type Bones = [(u16, f32); 8];

/// What must stay under a piece: the number of each point, the way her skin faces there, and the numbers of the faces that can
/// come to lie over it.
#[derive(Default)]
struct Hidden(Vec<(u32, V, Vec<u32>)>);

/// Where a face of a piece is, the way it faces, and the middle and size of the ball around it.
struct Face([V; 3], V, V, f32);

fn placed(faces: &[[u32; 3]], to: &[V]) -> Vec<Face> {
    faces.iter().map(|f| {
        let c = f.map(|i| to[i as usize]);
        let middle: V = std::array::from_fn(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
        let size = c.iter().map(|p| { let d = sub(*p, middle); dot(d, d) }).fold(0.0, f32::max).sqrt() + 1e-4;
        Face(c, unit(face_normal(c)), middle, size)
    }).collect()
}

impl Hidden {
    fn new(points: impl Iterator<Item = (u32, V, V)>, at: &[V], faces: &[[u32; 3]]) -> Hidden {
        Hidden(points.filter_map(|(i, p, n)| {
            let near = |f: &[u32; 3]| {
                let c = f.map(|i| at[i as usize]);
                if (0..3).any(|k| p[k] < c[0][k].min(c[1][k]).min(c[2][k]) - BESIDE || p[k] > c[0][k].max(c[1][k]).max(c[2][k]) + BESIDE) {
                    return false;
                }
                let s = closest(c, p);
                let d = sub(p, std::array::from_fn(|k| (0..3).map(|i| c[i][k] * s[i]).sum()));
                dot(d, d) < BESIDE * BESIDE
            };
            let faces: Vec<u32> = (0..).zip(faces).filter(|(_, f)| near(f)).map(|(k, _)| k).collect();
            (!faces.is_empty()).then_some((i, n, faces))
        }).collect())
    }

    /// The same where the skin is so crumpled that it faces anywhere: straight in from the face it stands out of.
    fn down_from(faces: &[u32], all: &[Face], p: V) -> Option<V> {
        let over = faces.iter().filter_map(|f| {
            let Face(c, out, middle, size) = &all[*f as usize];
            let far = dot(sub(c[0], p), *out);
            let hit: V = std::array::from_fn(|k| p[k] + out[k] * far);
            let off = sub(hit, *middle);
            if far.abs() > DEEPEST || dot(off, off) > size * size {
                return None;
            }
            let s = closest(*c, hit);
            let off = sub(hit, std::array::from_fn(|k| (0..3).map(|i| c[i][k] * s[i]).sum()));
            (dot(off, off) < 1e-8).then_some((far, out))
        }).max_by(|a, b| a.0.total_cmp(&b.0));
        over.filter(|o| o.0 < CLEAR).map(|(far, out)| out.map(|v| v * (far - CLEAR)))
    }

    /// `all`: the faces of the piece. `p`, `n`: where one that must stay under it is and where the skin faces. How far it has to go for that.
    fn down(faces: &[u32], all: &[Face], p: V, n: V) -> Option<V> {
        let over = faces.iter().filter_map(|f| {
            let Face(c, out, middle, size) = &all[*f as usize];
            let far = dot(sub(c[0], p), *out) / Some(dot(*out, n)).filter(|s| *s > 0.3)?;
            let hit: V = std::array::from_fn(|k| p[k] + n[k] * far);
            let off = sub(hit, *middle);
            if far.abs() > DEEPEST || dot(off, off) > size * size {
                return None;
            }
            let s = closest(*c, hit);
            let off = sub(hit, std::array::from_fn(|k| (0..3).map(|i| c[i][k] * s[i]).sum()));
            (dot(off, off) < 1e-8).then_some(far)
        }).max_by(f32::total_cmp);
        over.filter(|far| *far < CLEAR).map(|far| n.map(|v| v * (far - CLEAR)))
    }
}

pub(super) struct Stuck {
    /// The bones that it and the skin under it hang on.
    pub(super) bones: Vec<u32>,
    own: Vec<Bones>,
    at: Vec<V>,
    /// The places of her skin that count, and what each hangs on.
    spots: Vec<(u32, V, Bones)>,
    /// The spots around each point, their shares, how far out it is and the way from the skin to it.
    on: Vec<([u32; 3], V, f32, V)>,
    faces: Vec<[u32; 3]>,
    /// The spots under it, or its own points under what lies over it.
    hidden: Hidden,
    /// The faces of her skin around each of those spots.
    around: Vec<Vec<[u32; 3]>>,
    /// Does it get larger with the breast in thickness too, as her nipples do?
    grows: Vec<bool>,
    /// The mesh that lies over it.
    over: usize,
}

/// Is this a piece that is stuck on her? Her own skin has a stream for the tangents of its relief, nothing else has it.
pub fn is_stuck(piece: &Piece, own: &[Arc<Level>]) -> bool {
    let Some(middle) = own.iter().find(|l| l.middle) else { return false };
    let mut all = true;
    let mut any = false;
    each_geometry(std::slice::from_ref(piece), |_, kind, _, geometry| {
        if kind == MIDDLE && all {
            any = true;
            all = is_on(geometry, middle).is_some();
        }
    });
    any && all
}

fn is_on(geometry: usize, level: &Level) -> Option<()> {
    let b = Buffers::of(geometry).filter(|b| b.count <= MOST_POINTS && b.tangents.is_none())?;
    let mut mesh = shape::Mesh::default();
    super::super::geometry(geometry, None, &mut mesh)?;
    // Nothing of it is far from her breasts.
    let near = |p: &V| (0..3).all(|k| {
        let of = level.places.iter().map(|q| q.0[k]);
        (of.clone().fold(f32::MAX, f32::min) - ON_HER[0]..of.fold(f32::MIN, f32::max) + ON_HER[0]).contains(&p[k])
    });
    if ![0, mesh.points.len() / 2, mesh.points.len() - 1].iter().all(|&i| near(&mesh.points[i])) || !is_small(&mesh) {
        return None;
    }
    let own = super::super::other::original(b.points, b.count).or_else(|| read_words(b.points + HEADER - 8 * super::super::other::BOX, super::super::other::BOX + b.count))?;
    lies(&own, level, ON_HER[0]).map(|_| ())
}

/// Do all parts that hang together lie on one breast each?
fn is_small(mesh: &shape::Mesh) -> bool {
    let mut place: HashMap<[u32; 3], u32> = HashMap::new();
    let of: Vec<u32> = mesh.points.iter().enumerate().map(|(i, p)| *place.entry(p.map(f32::to_bits)).or_insert(i as u32)).collect();
    let mut part: Vec<u32> = (0..mesh.points.len() as u32).collect();
    fn root(part: &mut [u32], mut i: u32) -> u32 {
        while part[i as usize] != i {
            part[i as usize] = part[part[i as usize] as usize];
            i = part[i as usize];
        }
        i
    }
    for f in &mesh.faces {
        let [a, b, c] = f.map(|i| root(&mut part, of[i as usize]));
        part[b as usize] = a;
        let c = root(&mut part, c);
        part[c as usize] = root(&mut part, a);
    }
    let mut boxes: HashMap<u32, (V, V)> = HashMap::new();
    for f in mesh.faces.iter().flatten() {
        let (p, b) = (mesh.points[*f as usize], boxes.entry(root(&mut part, of[*f as usize])).or_insert(([f32::MAX; 3], [f32::MIN; 3])));
        (0..3).for_each(|k| (b.0[k], b.1[k]) = (b.0[k].min(p[k]), b.1[k].max(p[k])));
    }
    !boxes.is_empty() && boxes.values().all(|(lo, hi)| (0..3).all(|k| hi[k] - lo[k] < MOST_WIDE))
}

/// Her nipples among these are pressed flat under what is stuck over them, and are as they were where nothing is.
pub fn press_under(all: &mut [Arc<Along>], own: &[Arc<Level>]) {
    let pieces: Vec<Arc<Along>> = all.iter().filter(|a| a.is_piece()).cloned().collect();
    for a in all.iter_mut().filter(|a| !a.is_piece()) {
        let pressed = own.iter().find(|l| l.points == a.under).and_then(|level| pieces.iter().filter(|p| p.under == a.under).find_map(|p| a.pressed(p, level)));
        if pressed.is_some() || a.stuck.is_some() {
            *a = Arc::new(a.with(pressed));
        }
    }
}

impl Stuck {
    /// `at`, `on`: its points as made and where they lie on her.
    pub(super) fn new(geometry: usize, model: usize, at: Vec<V>, on: &[On], level: &Level) -> Option<Stuck> {
        let (own, skin) = (holds(geometry, &names(model)?, at.len())?, level.holds.as_ref()?);
        let mut mesh = shape::Mesh::default();
        super::super::geometry(geometry, None, &mut mesh)?;
        let mut bones: Vec<u32> = Vec::new();
        let mut number = |hold: &Hold| -> Bones {
            hold.map(|(name, share)| {
                if !(share > 0.0) {
                    return (0, 0.0);
                }
                let k = bones.iter().position(|b| *b == name).unwrap_or_else(|| {
                    bones.push(name);
                    bones.len() - 1
                });
                (k as u16, share)
            })
        };
        let own = own.iter().map(&mut number).collect();
        let (mut spots, mut known): (Vec<(u32, V, Bones)>, HashMap<u32, u32>) = (Vec::new(), HashMap::new());
        let mut spot = |i: u32| -> Option<u32> {
            if let Some(k) = known.get(&i) {
                return Some(*k);
            }
            spots.push((i, level.places.get(i as usize)?.0, number(skin.get(i as usize)?)));
            known.insert(i, spots.len() as u32 - 1);
            Some(spots.len() as u32 - 1)
        };
        let on = on.iter().zip(&at).map(|(o, p)| {
            let under: V = o.face.iter().zip(o.shares).fold([0.0; 3], |a, (i, s)| std::array::from_fn(|k| a[k] + level.places.get(*i as usize).map_or(0.0, |q| q.0[k]) * s));
            Some(([spot(o.face[0])?, spot(o.face[1])?, spot(o.face[2])?], o.shares, o.out, sub(*p, under)))
        }).collect::<Option<Vec<_>>>()?;
        let near = Hidden::new(level.places.iter().enumerate().map(|(i, p)| (i as u32, p.0, p.1)), &at, &mesh.faces);
        let which: HashMap<u32, usize> = near.0.iter().enumerate().map(|(k, h)| (h.0, k)).collect();
        let mut around = vec![Vec::new(); near.0.len()];
        for f in level.faces.iter().filter(|f| f.iter().any(|i| which.contains_key(i))) {
            let corners = [spot(f[0])?, spot(f[1])?, spot(f[2])?];
            f.iter().filter_map(|i| which.get(i)).for_each(|k| around[*k].push(corners));
        }
        let hidden = Hidden(near.0.into_iter().map(|(i, n, f)| Some((spot(i)?, n, f))).collect::<Option<_>>()?);
        let grows = vec![false; at.len()];
        Some(Stuck { bones, own, at, spots, on, faces: mesh.faces, hidden, around, grows, over: 0 })
    }

    /// Her nipples under `over`: pressed flat there, and as they are beside it. `faces`: of `over`. `false`: it lies beside them.
    pub(super) fn under(&mut self, (points, over): (usize, &Stuck), faces: &[[u32; 3]], level: &Level) -> bool {
        let mut any = false;
        self.grows = vec![true; self.at.len()];
        self.over = points;
        self.hidden = Hidden::new(self.at.iter().zip(&self.on).enumerate().map(|(i, (p, on))| (i as u32, *p, level.places[self.spots[on.0[0] as usize].0 as usize].1)), &over.at, faces);
        for (i, p) in self.at.iter().enumerate() {
            let (corners, shares, out, from) = &mut self.on[i];
            let n = unit(corners.iter().zip(*shares).fold([0.0; 3], |a, (c, s)| {
                let n = level.places[self.spots[*c as usize].0 as usize].1;
                std::array::from_fn(|k| a[k] + n[k] * s)
            }));
            // The lowest of its faces over this spot of her skin, and how high it lies.
            let foot = sub(*p, *from);
            let high = faces.iter().filter_map(|f| {
                let c = f.map(|i| over.at[i as usize]);
                let face = unit(face_normal(c));
                let far = dot(sub(c[0], foot), face) / Some(dot(face, n)).filter(|s| s.abs() > 0.3)?;
                let hit: V = std::array::from_fn(|k| foot[k] + n[k] * far);
                let s = closest(c, hit);
                let off = sub(hit, std::array::from_fn(|k| (0..3).map(|i| c[i][k] * s[i]).sum()));
                ((UNDER.0..UNDER.1).contains(&far) && dot(off, off) < 1e-10).then_some(far)
            }).min_by(f32::total_cmp);
            let Some(high) = high.filter(|h| *out < h + STANDS_OUT) else { continue };
            any = true;
            self.grows[i] = false;
            let by = ((high - PRESSED).max(0.0) / out.max(1e-6)).min(1.0);
            (*from, *out) = (from.map(|v| v * by), *out * by);
        }
        any
    }

    fn place(b: &Bones, bones: &[Place]) -> Place {
        let mut out = Place([[0.0; 3]; 4]);
        b.iter().filter(|h| h.1 > 0.0).for_each(|h| out.add(&bones[h.0 as usize], h.1));
        out
    }

    /// Where each point goes. `bones`: how each of [`Stuck::bones`] takes what hangs on it. `way`, `bent`: what her skin does.
    pub(super) fn stands(&self, bones: &[Place], way: &[V], bent: &[Bent]) -> Vec<V> {
        let spots: Vec<(Place, V)> = self.spots.iter().map(|(i, p, b)| {
            let (b, w) = (Stuck::place(b, bones), way.get(*i as usize).copied().unwrap_or_default());
            (b, b.point(std::array::from_fn(|k| p[k] + w[k])))
        }).collect();
        self.on.iter().zip(&self.grows).map(|((corners, shares, out, from), grows)| {
            let c = corners.map(|i| &spots[i as usize]);
            // What stands on the skin tips over with it.
            let mut from = *from;
            for (i, share) in corners.iter().zip(shares) {
                if let Some(b) = bent.get(self.spots[*i as usize].0 as usize) {
                    (0..3).for_each(|k| from[k] += b[k] * share * out);
                }
            }
            // Her bones make it larger with the breast, but not thicker, and not further off her.
            let way = c.iter().zip(shares).fold([0.0; 3], |a, (s, share)| { let w = s.0.way(from); std::array::from_fn(|k| a[k] + w[k] * share) });
            let by = if *grows { 1.0 } else { (dot(from, from) / dot(way, way).max(1e-12)).sqrt().min(1.0) };
            c.iter().zip(shares).fold(way.map(|v| v * by), |a, (s, share)| std::array::from_fn(|k| a[k] + s.1[k] * share))
        }).collect()
    }

    /// Her skin under it, which nobody sees, stays under it. `to`: its faces now.
    fn presses(&self, bones: &[Place], to: &[Face], way: &mut [V]) {
        let mut at: Vec<(Place, V)> = self.spots.iter().map(|(i, p, b)| {
            let (b, w) = (Stuck::place(b, bones), way.get(*i as usize).copied().unwrap_or_default());
            (b, b.point(std::array::from_fn(|k| p[k] + w[k])))
        }).collect();
        // The way the skin faces changes with it, so what moved is looked at again, with what is around it.
        let mut moved = vec![true; at.len()];
        for _ in 0..PRESSES {
            let was: Vec<V> = at.iter().map(|a| a.1).collect();
            let before = std::mem::replace(&mut moved, vec![false; at.len()]);
            for ((spot, made, faces), around) in self.hidden.0.iter().zip(&self.around) {
                if !around.iter().flatten().any(|i| before[*i as usize]) {
                    continue;
                }
                let n = unit(around.iter().fold([0.0; 3], |a, f| { let n = face_normal(f.map(|i| was[i as usize])); std::array::from_fn(|k| a[k] + n[k]) }));
                let (b, p) = &mut at[*spot as usize];
                let down = Hidden::down(faces, to, *p, n).or_else(|| if dot(n, unit(b.way(*made))) < CRUMPLED { Hidden::down_from(faces, to, *p) } else { None });
                let (Some(down), Some(back), Some(w)) = (down, b.inverse(), way.get_mut(self.spots[*spot as usize].0 as usize)) else { continue };
                let by = back.way(down);
                (0..3).for_each(|k| (p[k], w[k]) = (p[k] + down[k], w[k] + by[k]));
                moved[*spot as usize] = true;
            }
        }
    }

    /// Its own points stay under `over`, the faces of what lies over it.
    fn stays_under(&self, bones: &[Place], over: &[Face], to: &mut [V]) {
        for (i, n, faces) in &self.hidden.0 {
            let skin = Stuck::place(&self.spots[self.on[*i as usize].0[0] as usize].2, bones);
            if let Some(down) = Hidden::down(faces, over, to[*i as usize], unit(skin.way(*n))) {
                (0..3).for_each(|k| to[*i as usize][k] += down[k]);
            }
        }
    }

    /// How far each point goes in the mesh, to be at `to` in the end.
    pub(super) fn ways(&self, bones: &[Place], to: &[V]) -> Vec<V> {
        to.iter().zip(&self.own).zip(&self.at).map(|((to, own), at)| Stuck::place(own, bones).inverse().map_or([0.0; 3], |b| sub(b.point(*to), *at))).collect()
    }
}

/// What is stuck on her and how its bones stand, with her nipples under it: their words. `way`: what her skin does, held under
/// them afterwards.
pub(super) fn sit(all: &[&(Arc<Along>, Vec<Place>)], way: &mut [V], bent: &[Bent]) -> Vec<(Arc<Along>, Words)> {
    let mut out = Vec::new();
    let mut over: Vec<(usize, Vec<Face>)> = Vec::new();
    for (mesh, bones) in all.iter().filter(|a| a.0.is_piece()) {
        let Some(stuck) = &mesh.stuck else { continue };
        let to = stuck.stands(bones, way, bent);
        out.push((mesh.clone(), mesh.stuck_at(&stuck.ways(bones, &to), bent)));
        over.push((mesh.points, placed(&stuck.faces, &to)));
    }
    for (mesh, bones) in all.iter().filter(|a| a.0.is_piece()) {
        if let (Some(stuck), Some(to)) = (&mesh.stuck, over.iter().find(|o| o.0 == mesh.points)) {
            stuck.presses(bones, &to.1, way);
        }
    }
    for (mesh, bones) in all.iter().filter(|a| !a.0.is_piece()) {
        let Some(stuck) = &mesh.stuck else { continue };
        let mut to = stuck.stands(bones, way, bent);
        if let Some(o) = over.iter().find(|o| o.0 == stuck.over) {
            stuck.stays_under(bones, &o.1, &mut to);
        }
        out.push((mesh.clone(), mesh.stuck_at(&stuck.ways(bones, &to), bent)));
    }
    out
}
