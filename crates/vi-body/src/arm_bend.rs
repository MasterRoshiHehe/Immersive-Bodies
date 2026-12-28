//! Where her elbow goes when her upper arm hangs in her own side: around the line from her shoulder to her wrist, so
//! that both stay where the game has them. Plain numbers only, in the skeleton's own space (metres, z up).

type V = [f32; 3];

/// How far the skin of the upper arm is from its bone on the side of her body.
pub const ARM: f32 = 0.050;
/// Nearer to the shoulder than this the arm is joined to her.
const JOINED: f32 = 0.045;
/// Skin deeper than this is on the arm's other side.
const THROUGH: f32 = 0.10;
/// The elbow turns no further than this, looked at in so many steps to each side.
const MOST: f32 = 1.05;
const STEPS: i32 = 12;
/// What a full turn costs, in square metres of depth: a touch of the skin alone does not move the arm.
const COST: f32 = 0.00045;
/// An elbow this close to the line does nothing there, and from the second on it does all.
const STRAIGHT: (f32, f32) = (0.010, 0.025);
/// How far the arm may be from hanging down (cosines, upper arm and forearm): not at all from the first on, and fully at
/// the second. An arm that aims, steers, or holds something is further up.
const HANGS: [(f32, f32); 2] = [(0.80, 0.92), (0.72, 0.88)];
/// The same for a leg, thigh against down: one that sits, crouches or rides is not standing.
const STANDS: (f32, f32) = (0.80, 0.92);
/// Hands this close to each other hold something together, and at the second they don't.
const APART: (f32, f32) = (0.24, 0.32);
/// It gets there in about this many seconds.
const EASE: f32 = 0.18;
/// And never faster than this, in radians a second.
const FASTEST: f32 = 2.5;

fn add(a: V, b: V, by: f32) -> V {
    [a[0] + b[0] * by, a[1] + b[1] * by, a[2] + b[2] * by]
}
fn sub(a: V, b: V) -> V {
    add(a, b, -1.0)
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
fn ramp(x: f32, (from, to): (f32, f32)) -> f32 {
    let x = ((x - from) / (to - from)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// One arm as the game has it.
#[derive(Clone, Copy, Debug)]
pub struct Arm {
    pub shoulder: V,
    pub elbow: V,
    pub wrist: V,
}

impl Arm {
    /// The line the elbow turns around, and its way from there: where it is now, and a quarter turn further.
    fn circle(&self) -> Option<(V, V, V)> {
        let line = sub(self.wrist, self.shoulder);
        let long = len(line);
        if !(long > 0.05) {
            return None;
        }
        let line = line.map(|v| v / long);
        let middle = add(self.shoulder, line, dot(sub(self.elbow, self.shoulder), line));
        let way = sub(self.elbow, middle);
        Some((middle, way, cross(line, way)))
    }

    /// The elbow turned by this much. Both bones keep their length.
    pub fn turned(&self, by: f32) -> V {
        let Some((middle, way, across)) = self.circle() else { return self.elbow };
        add(add(middle, way, by.cos()), across, by.sin())
    }

    /// How deep `skin` lies in the upper arm with the elbow there, all squares together over their number.
    fn deep(&self, elbow: V, skin: &[V], thick: f32) -> f32 {
        let bone = sub(elbow, self.shoulder);
        let long = len(bone).max(1e-4);
        let bone = bone.map(|v| v / long);
        let sum: f32 = skin.iter().map(|p| {
            let p = sub(*p, self.shoulder);
            let along = dot(p, bone);
            let off = len(add(p, bone, -along));
            let deep = (ARM * thick - off).clamp(0.0, THROUGH);
            // It counts more and more from where the arm leaves her, and less and less past the elbow.
            deep * deep * ramp(along, (JOINED, JOINED + 0.03)) * ramp(long - along, (-0.02, 0.02))
        }).sum();
        sum / skin.len().max(1) as f32
    }

    /// How far its elbow should turn. `thick`: how much thicker the arm is than as made.
    pub fn wants(&self, skin: &[V], thick: f32) -> f32 {
        let Some((_, way, _)) = self.circle() else { return 0.0 };
        let does = ramp(len(way), STRAIGHT);
        if does <= 0.0 || self.deep(self.elbow, skin, thick) <= 0.0 {
            return 0.0;
        }
        let cost = |by: f32| self.deep(self.turned(by), skin, thick) + COST * 0.01 * (by / MOST).powi(2);
        let step = MOST / STEPS as f32;
        let all: Vec<f32> = (-STEPS..=STEPS).map(|k| cost(k as f32 * step)).collect();
        let (i, _) = all.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1)).unwrap();
        let mut by = (i as i32 - STEPS) as f32 * step;
        // Between the steps: the lowest place of the curve through three of them.
        if i > 0 && i + 1 < all.len() {
            let (a, b, c) = (all[i - 1], all[i], all[i + 1]);
            let bend = a - 2.0 * b + c;
            if bend > 1e-12 {
                by += (0.5 * (a - c) / bend).clamp(-0.5, 0.5) * step;
            }
        }
        by * does
    }

    /// 1 for an arm that hangs, 0 for one that does something.
    pub fn hangs(&self) -> f32 {
        let down = |a: V, b: V| -sub(b, a)[2] / len(sub(b, a)).max(1e-4);
        ramp(down(self.shoulder, self.elbow), HANGS[0]) * ramp(down(self.elbow, self.wrist), HANGS[1])
    }
}

/// 1 while she stands or walks upright with her hands apart. `legs`: hip and knee of both.
pub fn free(arms: &[Arm; 2], legs: &[[V; 2]; 2]) -> f32 {
    let down = |[hip, knee]: [V; 2]| -sub(knee, hip)[2] / len(sub(knee, hip)).max(1e-4);
    ramp(down(legs[0]).max(down(legs[1])), STANDS) * ramp(len(sub(arms[0].wrist, arms[1].wrist)), APART)
}

/// From `now` towards `to` in `dt` seconds.
pub fn eased(now: f32, to: f32, dt: f32) -> f32 {
    let dt = dt.clamp(0.0, 0.1);
    let way = (to - now) * (1.0 - (-dt / EASE).exp());
    let next = now + way.clamp(-FASTEST * dt, FASTEST * dt);
    if to == 0.0 && next.abs() < 1e-3 { 0.0 } else { next }
}

/// The shortest turn (x, y, z, w) that brings the way `a` to the way `b`.
pub fn between(a: V, b: V) -> [f32; 4] {
    let (la, lb) = (len(a), len(b));
    if !(la > 1e-6 && lb > 1e-6) {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let (a, b) = (a.map(|v| v / la), b.map(|v| v / lb));
    let c = cross(a, b);
    let w = 1.0 + dot(a, b);
    let n = (dot(c, c) + w * w).sqrt();
    if n < 1e-4 { [0.0, 0.0, 0.0, 1.0] } else { [c[0] / n, c[1] / n, c[2] / n, w / n] }
}
