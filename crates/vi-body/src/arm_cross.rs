//! An arm across her chest makes room for bigger breasts. The game folds her arms for the body it made, so with bigger
//! breasts they cut into their sides. Here the elbow goes out to her side, further the bigger she is: the upper arm turns
//! in its shoulder, the forearm and hand come along, and a hand that lies on the other arm stays on it. With one arm across,
//! the other's elbow gives way too and its hand stays where it is. Bones keep their length. (Forward does not help: the
//! breasts fall through behind the arms.) Plain numbers only, in metres.

type V = [f32; 3];

/// How far the elbows go out for each size of the game's own breasts she has on top of those, and at most.
const EACH: f32 = 0.060;
const MOST: f32 = 0.050;
/// A wrist this far over her middle is not crossed yet, and at the second it is.
const OVER: (f32, f32) = (0.02, 0.07);
/// So far in front of her shoulders the wrists must be, and so far below them: behind her back or over her head is no
/// crossed arm.
const FRONT: (f32, f32) = (0.05, 0.09);
const BELOW: (f32, f32) = (0.05, 0.11);
/// An elbow this far on its own side: one that is pulled across her, to stretch, stays.
const OWN_SIDE: (f32, f32) = (0.08, 0.13);
/// Hands this close to each other hold something together, and at the second they don't.
const HOLD: (f32, f32) = (0.12, 0.17);
/// While one arm is across, the other's elbow gives way by this share, around the line from its shoulder to its hand, which
/// stays where it is (at her chin, or with something in it), if it is this far in front of her shoulders.
const OTHER: f32 = 0.6;
const IN_FRONT: (f32, f32) = (0.03, 0.08);
/// A wrist this near to the other arm lies on it, further than the second it does not. It goes this share of the way over it.
const LIES: (f32, f32) = (0.12, 0.17);
const OVER_ARM: f32 = 1.1;

fn add(a: V, b: V, by: f32) -> V {
    std::array::from_fn(|c| a[c] + b[c] * by)
}
fn sub(a: V, b: V) -> V {
    add(a, b, -1.0)
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: V) -> f32 {
    dot(a, a).sqrt()
}
fn ramp(x: f32, (from, to): (f32, f32)) -> f32 {
    let x = ((x - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
/// `b` at `long` from `a`, on the way to where it is.
fn at_length(a: V, b: V, long: f32) -> V {
    let way = sub(b, a);
    add(a, way, long / len(way).max(1e-6))
}

/// Shoulder, elbow and wrist.
pub type Limb = [V; 3];

/// 1 for an arm (left, right) that lies across in front of her, from an elbow on its own side, 0 when it does something else.
pub fn crossed(arms: &[Limb; 2], up: V, front: V) -> [f32; 2] {
    let middle = add(arms[0][0], arms[1][0], 1.0).map(|v| v * 0.5);
    let across = sub(arms[0][0], arms[1][0]);
    let across = across.map(|v| v / len(across).max(1e-6));
    let free = ramp(len(sub(arms[0][2], arms[1][2])), HOLD);
    std::array::from_fn(|k| {
        let side = if k == 0 { 1.0 } else { -1.0 };
        let [wrist, elbow] = [arms[k][2], arms[k][1]].map(|p| sub(p, middle));
        free * ramp(-side * dot(wrist, across), OVER) * ramp(dot(wrist, front), FRONT) * ramp(-dot(wrist, up), BELOW) * ramp(side * dot(elbow, across), OWN_SIDE)
    })
}

/// How far out for breasts of this size (1: the game's own).
pub fn room(size: f32) -> f32 {
    if !size.is_finite() { return 0.0; }
    MOST * (1.0 - (-(size - 1.0).max(0.0) * EACH / MOST).exp())
}

/// The arms with the elbows of those that lie across (`crossed`) this much further out to her sides.
pub fn apart(arms: &[Limb; 2], front: V, across_by: [f32; 2], by: f32) -> [Limb; 2] {
    let across = sub(arms[0][0], arms[1][0]);
    let across = across.map(|v| v / len(across).max(1e-6));
    std::array::from_fn(|k| {
        let [shoulder, elbow, wrist] = arms[k];
        let o = 1 - k;
        let side = if k == 0 { 1.0 } else { -1.0 };
        // Turned in its shoulder.
        let out = by * across_by[k];
        let new = at_length(shoulder, add(elbow, across, side * out), len(sub(elbow, shoulder)));
        // The hand comes along. One that lies on the other arm goes over it, or its fingers would go into it.
        let line = sub(arms[o][1], arms[o][0]);
        let along = (dot(sub(wrist, arms[o][0]), line) / dot(line, line).max(1e-6)).clamp(0.0, 1.0);
        let lies = 1.0 - ramp(len(sub(wrist, add(arms[o][0], line, along))), LIES);
        let hand = add(add(wrist, sub(new, elbow), 1.0), front, OVER_ARM * out * lies);
        let hand = at_length(new, hand, len(sub(wrist, elbow)));
        // Not across itself: around its line, to where its elbow is further out.
        let gives = by * OTHER * across_by[o] * (1.0 - across_by[k]) * ramp(dot(sub(elbow, shoulder), front), IN_FRONT);
        let new = around([shoulder, new, hand], across.map(|v| v * side), gives);
        [shoulder, new, hand]
    })
}

/// The elbow turned around the line from shoulder to hand until it is `by` further `out`, as far as that goes.
fn around([shoulder, elbow, hand]: Limb, out: V, by: f32) -> V {
    let line = sub(hand, shoulder);
    let long = len(line);
    if by <= 0.0 || long < 0.05 { return elbow; }
    let line = line.map(|v| v / long);
    let middle = add(shoulder, line, dot(sub(elbow, shoulder), line));
    let way = sub(elbow, middle);
    let turn = [line[1] * way[2] - line[2] * way[1], line[2] * way[0] - line[0] * way[2], line[0] * way[1] - line[1] * way[0]];
    let (a, b) = (dot(way, out), dot(turn, out));
    let most = (a * a + b * b).sqrt();
    if most < 0.02 { return elbow; }
    // It turns the short way, and less the nearer it is to as far out as it can be.
    let to = b.atan2(a);
    let need = to.abs() - ((a + by) / most).clamp(-1.0, 1.0).acos();
    let angle = need.clamp(0.0, 0.35) * to.signum() * ramp(to.abs(), (0.0, 0.5));
    add(add(middle, way, angle.cos()), turn, angle.sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: V = [1.0, 0.0, 0.0];
    const FRONT_: V = [0.0, 1.0, 0.0];
    /// The game's own, seen from SKEL_Spine4: up, front, left.
    const CROSSED: [Limb; 2] = [[[0.148, 0.035, 0.158], [-0.084, 0.177, 0.179], [-0.099, 0.162, -0.083]], [[0.149, 0.037, -0.157], [-0.073, 0.194, -0.162], [-0.049, 0.234, 0.097]]];

    #[test]
    fn only_arms_across_her_give_way() {
        assert_eq!(crossed(&CROSSED, UP, FRONT_), [1.0; 2]);
        // Both hands at a burger; one arm across and the other hand at her chin; hanging; holding a can.
        let burger = [[[0.168, 0.033, 0.153], [-0.084, -0.007, 0.248], [-0.111, 0.224, 0.126]], [[0.152, 0.033, -0.159], [-0.098, -0.026, -0.246], [-0.114, 0.202, -0.116]]];
        let chin = [CROSSED[0], [[0.145, 0.047, -0.162], [-0.059, 0.227, -0.172], [0.199, 0.257, -0.125]]];
        let can = [[[0.148, 0.044, 0.156], [-0.116, 0.002, 0.209], [-0.361, 0.097, 0.225]], [[0.137, 0.027, -0.157], [-0.118, -0.028, -0.233], [-0.118, 0.221, -0.147]]];
        for other in [burger, can] { assert_eq!(crossed(&other, UP, FRONT_), [0.0; 2]); }
        assert_eq!(crossed(&chin, UP, FRONT_), [1.0, 0.0]);
        // The hand at her chin stays there, both elbows go out.
        let new = apart(&chin, FRONT_, [1.0, 0.0], 0.03);
        assert!(len(sub(new[1][2], chin[1][2])) < 1e-5);
        assert!(new[1][1][2] < chin[1][1][2] - 0.008 && new[0][1][2] > chin[0][1][2] + 0.02, "{new:?}");
        for j in 0..2 { assert!((len(sub(new[1][j + 1], new[1][j])) - len(sub(chin[1][j + 1], chin[1][j]))).abs() < 1e-4); }
        // An arm pulled across her chest to stretch.
        let pulled = [[[0.15, 0.04, 0.16], [0.07, 0.20, -0.055], [0.03, 0.26, -0.31]], burger[1]];
        assert_eq!(crossed(&pulled, UP, FRONT_), [0.0; 2]);
    }

    #[test]
    fn bigger_breasts_more_room_and_nothing_gets_longer() {
        assert_eq!(room(1.0), 0.0);
        assert_eq!(room(0.6), 0.0);
        assert!(room(1.5) > 0.020 && (0.028..0.034).contains(&room(1.81)) && room(4.0) < MOST);
        let by = room(1.81);
        let new = apart(&CROSSED, FRONT_, [1.0; 2], by);
        for k in 0..2 {
            assert_eq!(new[k][0], CROSSED[k][0], "the shoulder stays");
            let went = sub(new[k][1], CROSSED[k][1]);
            assert!(went[2] * [1.0, -1.0][k] > 0.85 * by && len(went) < 1.05 * by, "elbow {went:?} of {by}");
            for j in 0..2 { assert!((len(sub(new[k][j + 1], new[k][j])) - len(sub(CROSSED[k][j + 1], CROSSED[k][j]))).abs() < 1e-4, "bones keep their length"); }
            assert!(new[k][2][1] > CROSSED[k][2][1] + 0.015, "the hand goes over the arm it lies on");
        }
    }
}
