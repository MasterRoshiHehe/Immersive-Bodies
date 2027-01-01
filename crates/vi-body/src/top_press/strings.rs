//! The strings of a small bikini are pulled tight (user 2026-12-30): her skin goes in under each and stands up beside it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::shape::V;

/// So far to each side of its middle a string presses her in, and so deep (metres, as made).
const WIDE: f32 = 0.009;
const DEEP: f32 = 0.006;
/// Beside it she stands up so high, out to three times as far.
const BULGE: f32 = 0.0035;
/// Skin further behind or before a string is none of its business.
const OFF: f32 = 0.035;

static TAUT: Mutex<Option<Arc<Vec<[V; 2]>>>> = Mutex::new(None);

/// The strings of the clothes she wears now.
pub fn set(all: Vec<[V; 2]>) {
    if let Ok(mut t) = TAUT.lock() { *t = Some(Arc::new(all)) }
}

pub fn taut() -> Arc<Vec<[V; 2]>> {
    TAUT.lock().ok().and_then(|t| t.clone()).unwrap_or_default()
}

fn sub(a: V, b: V) -> V {
    std::array::from_fn(|k| a[k] - b[k])
}

fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Where a garment is a string, as lines: the sides of its faces that have every corner on an edge, as ribbons do, on her
/// front and sides.
pub fn of(points: &[V], faces: &[[u32; 3]]) -> Vec<[V; 2]> {
    let key = |i: u32| points[i as usize].map(|v| (v * 1e4).round() as i32);
    let pair = |a: u32, b: u32| { let (a, b) = (key(a), key(b)); (a.min(b), a.max(b)) };
    let sides = |f: &[u32; 3]| [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])];
    let good: Vec<&[u32; 3]> = faces.iter().filter(|f| f.iter().all(|&i| (i as usize) < points.len())).collect();
    let mut times = HashMap::new();
    good.iter().flat_map(|f| sides(f)).for_each(|(a, b)| *times.entry(pair(a, b)).or_insert(0) += 1);
    let edge: std::collections::HashSet<[i32; 3]> = times.iter().filter(|t| *t.1 == 1).flat_map(|(k, _)| [k.0, k.1]).collect();
    good.iter().filter(|f| f.iter().all(|&i| edge.contains(&key(i)) && points[i as usize][1] < 0.0))
        .flat_map(|f| sides(f)).map(|(a, b)| [points[a as usize], points[b as usize]]).collect()
}

/// How far a place of her skin that faces `out` goes that way: in under the nearest string, out beside it.
pub fn cut(strings: &[[V; 2]], at: V, out: V) -> f32 {
    let mut near = f32::MAX;
    for [a, b] in strings {
        let (ab, ap) = (sub(*b, *a), sub(at, *a));
        let t = (dot(ap, ab) / dot(ab, ab).max(1e-9)).clamp(0.0, 1.0);
        let d: V = std::array::from_fn(|k| ap[k] - ab[k] * t);
        let behind = dot(d, out);
        if behind.abs() > OFF { continue }
        near = near.min((dot(d, d) - behind * behind).max(0.0).sqrt());
    }
    if near < WIDE {
        -DEEP * (1.0 - (near / WIDE).powi(2))
    } else if near < 3.0 * WIDE {
        BULGE * (std::f32::consts::PI * (near - WIDE) / (2.0 * WIDE)).sin()
    } else {
        0.0
    }
}

/// A small string bikini presses nothing flat and moves nothing aside: the breasts keep their own shape. How much is left of what a top does otherwise, for cups made smaller by `small`.
pub fn of_the_press(small: f32) -> f32 {
    (1.0 - 3.0 * small).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_cups_leave_her_as_she_is_and_none_does_so_at_once() {
        assert_eq!(of_the_press(0.0), 1.0);
        assert!(of_the_press(0.045) > 0.8);
        assert_eq!(of_the_press(0.45), 0.0);
    }

    #[test]
    fn a_string_cuts_in_and_the_skin_beside_it_stands_up() {
        // A ribbon of 4 mm, 5 mm in front of her.
        let points = [[0.0, -0.105, 0.20], [0.1, -0.105, 0.20], [0.0, -0.105, 0.204], [0.1, -0.105, 0.204]];
        let lines = of(&points, &[[0, 1, 2], [1, 3, 2]]);
        assert_eq!(lines.len(), 6);
        let skin = |z: f32| cut(&lines, [0.05, -0.10, z], [0.0, -1.0, 0.0]);
        assert!(skin(0.202) < -0.005, "{}", skin(0.202));
        assert!(skin(0.222) > 0.002, "{}", skin(0.222));
        assert_eq!(skin(0.26), 0.0);
        assert_eq!(cut(&lines, [0.05, 0.05, 0.202], [0.0, 1.0, 0.0]), 0.0);
    }
}
