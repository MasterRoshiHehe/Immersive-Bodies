//! Pieces of skin that are meshes of their own and lie on her body mesh: where a top presses the skin in or out, they go
//! with it, or they would stand off it.
//!
//! They have no mark, so these rules hold in place of it: such a piece is small, all of it lies on her skin as made,
//! nothing is written unless the mesh holds what was left in it, and what the game had there comes back with her shape.

use super::super::other::BOX;
use super::stuck::{self, Stuck};
use super::*;

/// Points of one mesh.
const FEWEST: usize = 10;
const MOST_POINTS: usize = 600;
/// All of it is at most this far from her skin.
const ON_IT: f32 = 0.008;
/// Its points are packed in a box that fits it as made. This much is added on every side.
const ROOM: f32 = 0.250;
/// From the start of a vertex buffer to its box.
const BOX_AT: usize = HEADER - 8 * BOX;

/// Where a point lies on her skin: the corners of the face under it, as numbers of places, their shares, and how far
/// out from there the point is.
#[derive(Clone, Copy)]
pub(super) struct On {
    pub(super) face: [u32; 3],
    pub(super) shares: V,
    pub(super) out: f32,
}

#[derive(Clone)]
pub struct Along {
    word: usize,
    model: usize,
    geometry: usize,
    pub points: usize,
    count: usize,
    pub(super) len: usize,
    /// The box and the points as the game has them, and the points in a box with room.
    own: Vec<u64>,
    roomy: Vec<u64>,
    packing: Packing,
    normals: Run,
    tangents: Option<Run>,
    slopes: Option<(usize, Run)>,
    /// The points of the body mesh it lies on.
    pub(super) under: usize,
    pub(super) on: Vec<On>,
    /// For pasties and tape, and for her nipples under those.
    pub(super) stuck: Option<Arc<Stuck>>,
}

/// The point of a face that is closest to `p`, as shares of its corners.
pub(super) fn closest([a, b, c]: [V; 3], p: V) -> V {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let n = cross(ab, ac);
    let area = dot(n, n);
    if area > 1e-20 {
        let (y, z) = (dot(cross(ap, ac), n) / area, dot(cross(ab, ap), n) / area);
        if y >= 0.0 && z >= 0.0 && y + z <= 1.0 {
            return [1.0 - y - z, y, z];
        }
    }
    let line = |a: V, b: V| {
        let l = sub(b, a);
        (dot(sub(p, a), l) / dot(l, l).max(1e-20)).clamp(0.0, 1.0)
    };
    let (x, y, z) = (line(a, b), line(b, c), line(c, a));
    let far = |s: V| { let d = sub(p, std::array::from_fn(|k| a[k] * s[0] + b[k] * s[1] + c[k] * s[2])); dot(d, d) };
    [[1.0 - x, x, 0.0], [0.0, 1.0 - y, y], [z, 0.0, 1.0 - z]].into_iter().min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap_or([1.0, 0.0, 0.0])
}

/// Where each point of these words lies on this body mesh. `None`: some are further than `most` from it.
pub(super) fn lies(own: &[u64], level: &Level, most: f32) -> Option<(Vec<V>, Vec<On>)> {
    let mut head = vec![0u8; BOX_AT];
    head.extend(own[..BOX].iter().flat_map(|w| w.to_le_bytes()));
    let at = super::super::positions(&head, &own[BOX..])?;
    let corner = |i: u32| level.places.get(i as usize).map(|p| p.0).or_else(|| level.fixed.get(i as usize - level.places.len()).copied()).unwrap_or_default();
    let faces: Vec<[V; 3]> = level.faces.iter().map(|f| f.map(corner)).collect();
    let on = at.iter().map(|&p| {
        let mut best = (most * most, None);
        for (f, c) in level.faces.iter().zip(&faces) {
            if (0..3).any(|k| p[k] < c[0][k].min(c[1][k]).min(c[2][k]) - most || p[k] > c[0][k].max(c[1][k]).max(c[2][k]) + most) {
                continue;
            }
            let shares = closest(*c, p);
            let off = sub(p, std::array::from_fn(|k| (0..3).map(|i| c[i][k] * shares[i]).sum()));
            if dot(off, off) < best.0 {
                best = (dot(off, off), Some(On { face: *f, shares, out: dot(off, unit(face_normal(*c))) }));
            }
        }
        best.1
    }).collect::<Option<_>>()?;
    Some((at, on))
}

impl Along {
    /// `stuck`: is it a piece that is stuck on her?
    fn read(word: usize, (model, geometry): (usize, usize), level: &Level, stuck: bool) -> Option<Along> {
        let b = Buffers::of(geometry)?;
        if !(FEWEST..=if stuck { stuck::MOST_POINTS } else { MOST_POINTS }).contains(&b.count) || marked(&read_words(b.points + HEADER, b.count)?) {
            return None;
        }
        let own = super::super::other::original(b.points, b.count).or_else(|| read_words(b.points + BOX_AT, BOX + b.count))?;
        let (at, on) = lies(&own, level, if stuck { stuck::ON_HER[usize::from(!level.middle)] } else { ON_IT })?;
        let made = Packing::of(&own[..BOX])?;
        let packing = made.with_room(ROOM);
        let stuck = if stuck { Some(Arc::new(Stuck::new(geometry, model, at.clone(), &on, level)?)) } else { None };
        let run = |from: usize| Some(Run { at: from, own: read_u32(b.points + from, b.count)? });
        Some(Along {
            word,
            model,
            geometry,
            points: b.points,
            count: b.count,
            len: b.len(),
            roomy: packing.boxed(&own[..BOX]).into_iter().chain(at.iter().map(|p| packing.word(*p))).collect(),
            own,
            packing,
            normals: run(b.normals)?,
            tangents: b.tangents.and_then(run),
            slopes: b.slopes.and_then(|(n, at)| Some((n, Run { at, own: read_u32(b.points + at, n * b.count)? }))),
            under: level.points,
            on,
            stuck,
        })
    }

    /// The same on another body mesh: hers was loaded again.
    fn on(&self, level: &Level) -> Option<Along> {
        let (at, on) = lies(&self.own, level, if self.is_piece() { stuck::ON_HER[usize::from(!level.middle)] } else { ON_IT })?;
        let stuck = if self.is_piece() { Some(Arc::new(Stuck::new(self.geometry, self.model, at, &on, level)?)) } else { None };
        Some(Along { under: level.points, on, stuck, ..self.clone() })
    }

    /// Is it stuck on her, and no skin of hers?
    pub(super) fn is_piece(&self) -> bool {
        self.stuck.is_some() && self.tangents.is_none()
    }

    pub(super) fn with(&self, stuck: Option<Stuck>) -> Along {
        Along { stuck: stuck.map(Arc::new), ..self.clone() }
    }

    /// How this lies under `over`. `None`: beside it.
    pub(super) fn pressed(&self, over: &Along, level: &Level) -> Option<Stuck> {
        let (at, on) = lies(&self.own, level, ON_IT)?;
        let mut out = Stuck::new(self.geometry, self.model, at, &on, level)?;
        let mut mesh = shape::Mesh::default();
        super::super::geometry(over.geometry, None, &mut mesh)?;
        out.under((over.points, over.stuck.as_ref()?), &mesh.faces, level).then_some(out)
    }

    /// Its words when her skin has gone these ways and is bent like this.
    pub(super) fn shaped(&self, way: &[V], bent: &[Bent]) -> Words {
        let mut out = Words {
            points: self.own.clone(),
            normals: self.normals.own.clone(),
            tangents: self.tangents.as_ref().map(|t| t.own.clone()),
            slopes: self.slopes.as_ref().map(|t| t.1.own.clone()),
        };
        if way.iter().all(|w| *w == [0.0; 3]) {
            return out;
        }
        out.points.clone_from(&self.roomy);
        for (i, on) in self.on.iter().enumerate() {
            let mut b: Bent = [0.0; 12];
            let mut goes = [0.0f32; 3];
            for (&f, share) in on.face.iter().zip(on.shares) {
                if let (Some(w), Some(of)) = (way.get(f as usize), bent.get(f as usize)) {
                    (0..3).for_each(|k| goes[k] += w[k] * share);
                    (0..12).for_each(|k| b[k] += of[k] * share);
                }
            }
            // What stands on the skin tips over with it.
            let goes = std::array::from_fn(|k| goes[k] + b[k] * on.out);
            out.points[BOX + i] = self.packing.moved(self.roomy[BOX + i], goes);
            out.light(i, &b, &self.normals, self.tangents.as_ref(), self.slopes.as_ref());
        }
        out
    }

    /// Its words when it is stuck on skin that does this, with its points these ways from where they were made.
    pub(super) fn stuck_at(&self, ways: &[V], bent: &[Bent]) -> Words {
        let mut out = self.shaped(&[], &[]);
        out.points.clone_from(&self.roomy);
        for (i, (on, way)) in self.on.iter().zip(ways).enumerate() {
            let mut b: Bent = [0.0; 12];
            for (&f, share) in on.face.iter().zip(on.shares) {
                if let Some(of) = bent.get(f as usize) {
                    (0..12).for_each(|k| b[k] += of[k] * share);
                }
            }
            out.points[BOX + i] = self.packing.moved(self.roomy[BOX + i], *way);
            out.light(i, &b, &self.normals, self.tangents.as_ref(), self.slopes.as_ref());
        }
        out
    }

    #[cfg(test)]
    pub(super) fn lies_on(&self, level: &Level) -> bool {
        self.under == level.points
    }

    pub(super) fn is_worn(&self, worn: &[Piece]) -> bool {
        worn.iter().any(|p| DRAWABLES.iter().any(|&w| p[w] as usize == self.word)) && self.there()
    }

    fn there(&self) -> bool {
        pointer(self.geometry + 8).and_then(|b| pointer(b + 0x18)) == Some(self.points)
    }

    fn in_memory(&self) -> Option<Vec<u64>> {
        read_words(self.points + BOX_AT, BOX + self.count)
    }

    fn write(&self, w: &Words) -> bool {
        write_words(self.points + BOX_AT, &w.points)
            && write_u32(self.points + self.normals.at, &w.normals)
            && self.tangents.as_ref().zip(w.tangents.as_ref()).is_none_or(|(run, t)| write_u32(self.points + run.at, t))
            && self.slopes.as_ref().zip(w.slopes.as_ref()).is_none_or(|((_, run), t)| write_u32(self.points + run.at, t))
    }
}

/// Is a mesh of this piece one of those looked after? `soft`: her soft tissue is on. Without it a piece that is stuck on
/// her is a top like any other.
pub fn goes_along(piece: &Piece, known: &[Arc<Along>], soft: bool) -> bool {
    let mut is = false;
    each_geometry(std::slice::from_ref(piece), |_, _, _, geometry| {
        let points = pointer(geometry + 8).and_then(|b| pointer(b + 0x18)).unwrap_or(0);
        is |= known.iter().any(|a| a.points == points && a.geometry == geometry && (soft || !a.is_piece()));
    });
    is
}

/// The meshes of a piece that lie on her skin, each on the body mesh that is shown with it. `known`: those looked after.
/// `stuck`: see [`stuck::is_stuck`].
pub fn find(piece: &Piece, own: &[Arc<Level>], known: &[Arc<Along>], stuck: bool) -> Vec<Arc<Along>> {
    let Some(middle) = own.iter().find(|l| l.middle) else { return Vec::new() };
    let stuck = stuck || known.iter().any(|a| a.is_piece() && DRAWABLES.iter().any(|&w| piece[w] as usize == a.word));
    let mut out: Vec<Arc<Along>> = Vec::new();
    each_geometry(std::slice::from_ref(piece), |word, kind, model, geometry| {
        let points = pointer(geometry + 8).and_then(|b| pointer(b + 0x18)).unwrap_or(0);
        if out.iter().any(|a| a.points == points) {
            return;
        }
        let level = own.iter().find(|l| l.kind == kind).unwrap_or(middle);
        // One that is known can hold our shape: what the game had there is not read again.
        out.extend(match known.iter().find(|a| a.points == points && a.geometry == geometry) {
            Some(a) if a.under == level.points => Some(a.clone()),
            Some(a) => a.on(level).map(Arc::new),
            None => Along::read(word, (model, geometry), level, stuck).map(Arc::new),
        });
    });
    out
}

/// Such a mesh in memory and what is in it.
pub(super) struct Rider {
    pub(super) mesh: Arc<Along>,
    /// The box and points as left in memory.
    left: Vec<u64>,
    /// The turn of the body mesh that it followed last. `None`: of another one.
    turn: Option<u32>,
    pub(super) told: Told,
    next: u64,
    strange: bool,
    /// Her soft tissue takes it along: see [`Rider::sticks`].
    held: bool,
}

impl Rider {
    pub(super) fn add(all: &mut Vec<Rider>, mesh: &Arc<Along>) {
        if let Some(r) = all.iter_mut().find(|r| r.mesh.points == mesh.points && r.mesh.geometry == mesh.geometry) {
            if !Arc::ptr_eq(&r.mesh, mesh) {
                (r.mesh, r.turn, r.held) = (mesh.clone(), None, r.held && mesh.stuck.is_some());
            }
            return;
        }
        tracing::info!("vi_body [top press]: a piece of skin with {} points lies on her body mesh and goes with it", mesh.count);
        all.push(Rider { mesh: mesh.clone(), left: mesh.own.clone(), turn: Some(0), told: Told::default(), next: 0, strange: false, held: false });
    }

    /// Goes where her skin went, if it is not there yet.
    pub(super) fn follow(&mut self, shown: &[Shown], worn: &[Piece], now: u64) -> bool {
        let Some(m) = shown.iter().find(|m| m.level.points == self.mesh.under) else { return false };
        if self.held || self.turn == Some(m.turn) || now < self.next || !self.mesh.is_worn(worn) || !self.is_ours(now) {
            return false;
        }
        // Without soft tissue a piece that is stuck on her is as the game has it.
        let way = if self.mesh.is_piece() { Vec::new() } else { soft::tucked(&m.level, m.soft.as_ref().unwrap_or(&m.now), &m.tucks) };
        let words = self.mesh.shaped(&way, &m.bent);
        self.mesh.write(&words);
        (self.left, self.turn) = (words.points, Some(m.turn));
        self.told.again(now);
        true
    }

    /// Every frame that her soft tissue is on: a piece that is stuck on her goes where that found her skin to be.
    pub(super) fn sticks(&mut self, mesh: &Arc<Along>, words: &Words, worn: &[Piece], now: u64) -> bool {
        if now < self.next || !Arc::ptr_eq(&self.mesh, mesh) || !mesh.is_worn(worn) || (self.held && words.points == self.left) || !self.is_ours(now) {
            return false;
        }
        mesh.write(words);
        self.left.clone_from(&words.points);
        self.held = true;
        true
    }

    /// Her soft tissue went off.
    pub(super) fn lets_go(&mut self) {
        if std::mem::take(&mut self.held) {
            self.turn = None;
        }
    }

    /// Is in memory what was left there, or what the game loads?
    fn is_ours(&mut self, now: u64) -> bool {
        // As left, or loaded again.
        if !self.mesh.in_memory().is_some_and(|w| w == self.left || w == self.mesh.own) {
            self.next = now + CHECK_MS;
            if !std::mem::replace(&mut self.strange, true) {
                tracing::warn!("vi_body [top press]: something else moves a piece of skin with {} points that lies on her, it waits", self.mesh.count);
            }
            return false;
        }
        self.strange = false;
        true
    }

    /// One that was loaded again gets its shape again. `false`: it is gone.
    pub(super) fn check(&mut self) -> bool {
        if self.left != self.mesh.own && self.mesh.in_memory().as_ref() == Some(&self.mesh.own) {
            (self.turn, self.left) = (None, self.mesh.own.clone());
        }
        self.mesh.there()
    }
}

#[cfg(test)]
pub(in super::super) mod tests {
    use super::*;

    /// Where the points of these words are.
    pub fn places(words: &[u64]) -> Vec<V> {
        let mut head = vec![0u8; BOX_AT];
        head.extend(words[..BOX].iter().flat_map(|w| w.to_le_bytes()));
        super::super::super::positions(&head, &words[BOX..]).unwrap()
    }

    /// How far each mesh stands off her skin as both are in memory now, against as made: the check for every build.
    pub fn off_her_skin(all: &[Rider], shown: &[Shown]) -> String {
        all.iter().map(|r| {
            let m = &shown.iter().find(|m| m.level.points == r.mesh.under).unwrap().level;
            let skin: Vec<V> = m.places.iter().zip(&shown.iter().find(|s| s.level.points == r.mesh.under).unwrap().now).map(|((p, _), w)| std::array::from_fn(|k| p[k] + w[k])).chain(m.fixed.iter().copied()).collect();
            let was: Vec<V> = m.places.iter().map(|p| p.0).chain(m.fixed.iter().copied()).collect();
            let far = |at: &[V], skin: &[V]| -> Vec<f32> {
                at.iter().map(|&p| m.faces.iter().map(|f| {
                    let c = f.map(|i| skin[i as usize]);
                    let s = closest(c, p);
                    let d = sub(p, std::array::from_fn(|k| (0..3).map(|i| c[i][k] * s[i]).sum()));
                    dot(d, d).sqrt() * 1e3
                }).fold(f32::MAX, f32::min)).collect()
            };
            let (made, now, left) = (far(&places(&r.mesh.own), &was), far(&places(&r.mesh.in_memory().unwrap()), &skin), far(&places(&r.mesh.own), &skin));
            let most = |v: &[f32]| v.iter().zip(&made).map(|(v, m)| (v - m).abs()).fold(0.0, f32::max);
            let rim = |v: &[f32]| v.iter().zip(&made).filter(|(_, m)| **m < 1.0).map(|(v, _)| *v).fold(0.0, f32::max);
            assert!(rim(&now) < 1.5 && most(&now) < 6.0, "{} points: {:.1} mm off her skin, its rim {:.1}", r.mesh.count, most(&now), rim(&now));
            format!(" | {}: made {:.1}, left {:.2} rim {:.2}, follows {:.2} rim {:.2}", r.mesh.count, made.iter().copied().fold(0.0, f32::max), most(&left), rim(&left), most(&now), rim(&now))
        }).collect()
    }

    /// The first mesh of this piece, as one that is looked after.
    pub fn looked_after(piece: &Piece) -> Arc<Along> {
        let mut at = None;
        each_geometry(std::slice::from_ref(piece), |word, _, _, geometry| at = at.or(Some((word, geometry))));
        let (word, geometry) = at.unwrap();
        let points = pointer(pointer(geometry + 8).unwrap() + 0x18).unwrap();
        let own = read_words(points + BOX_AT, BOX).unwrap();
        let normals = Run { at: 0, own: Vec::new() };
        Arc::new(Along { word, model: 0, geometry, points, count: 0, len: 0, roomy: own.clone(), packing: Packing::of(&own).unwrap(), own, normals, tangents: None, slopes: None, under: 0, on: Vec::new(), stuck: None })
    }

    pub fn as_made(r: &Rider) -> bool {
        r.mesh.in_memory().as_ref() == Some(&r.mesh.own) && read_u32(r.mesh.points + r.mesh.normals.at, r.mesh.count).as_ref() == Some(&r.mesh.normals.own)
    }
}
