// Ring Royale: how the wrestlers move. Key poses are local to each corner, in meters and radians.
// Every move runs on a clock from 0 to 1, so slow motion never changes where the hits connect.
use super::body::{ARM, BODY, FOOT, FOREARM, HAND, HEAD, HIPS, JOINTS, SHIN, THIGH};
use std::f64::consts::{FRAC_PI_2, PI};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Slap,
    Block,
    Dropkick,
    Bodyslam,
    Reverse,
    Finisher,
    Save,
    Pin,
    Cheer,
    Entrance,
    Win,
    Heal,
}

type A4 = [f64; 4];
/// Column-major 4 x 4 matrix.
pub type Mat = [f64; 16];

#[derive(Clone, Copy, Debug)]
struct P {
    x: f64,
    z: f64,
    yaw: f64,
    h: f64,
    tilt: f64,
    lean: f64,
    roll: f64,
    tw: f64,
    look: f64,
    nod: f64,
    bank: f64,
    reach: f64,
    trail: f64,
    front_y: f64,
    rear_y: f64,
    a: A4,
    b: A4,
    f: Option<A4>,
    r: Option<A4>,
}

const BASE_ARM: A4 = [-0.83, -1.87, 0.24, -0.12];
const FAR_ARM: A4 = [-1.15, -1.33, 0.13, -0.11];
const FLEX: A4 = [-0.25, -2.04, 0.47, 0.0];
const UP: A4 = [-0.34, -0.32, 2.55, 0.0];
const OPEN: A4 = [-0.18, -0.2, 1.37, 0.0];
const DROOP: A4 = [0.25, -0.30, 0.25, 0.0];
const GRAB: A4 = [-1.43, -0.47, 0.12, 0.0];
const GUARD: A4 = [-1.18, -1.89, 0.12, -0.34];
const LOOSE: A4 = [-0.4, -0.66, 0.39, 0.0];
const TUCK: A4 = [-1.83, 2.05, 0.04, 0.0];
const DRIVE: A4 = [-1.12, 1.97, 0.16, 0.23];
const FLIGHT: A4 = [0.18, 0.30, 0.46, 0.0];
/// Fighting stance.
const D: P = P {
    x: -1.15, z: 0.0, yaw: 1.05, h: 0.946, tilt: 0.0, lean: 0.17, roll: 0.0, tw: 0.0, look: 0.0, nod: -0.14, bank: 0.0,
    reach: 0.20, trail: -0.20, front_y: 0.0, rear_y: 0.0, a: BASE_ARM, b: FAR_ARM, f: None, r: None,
};

fn ease(x: f64) -> f64 {
    x * x * (3.0 - 2.0 * x)
}
fn fade(p: f64, a: f64, b: f64) -> f64 {
    ease(((p - a) / (b - a)).clamp(0.0, 1.0))
}

/// Two-link leg: hip and knee angles that put the ankle at a given spot.
fn step(h: f64, z: f64, foot_up: f64) -> A4 {
    let dy = (h - 0.11 - foot_up).max(0.03);
    let (l, m) = (0.47, 0.45);
    let k = ((dy * dy + z * z - l * l - m * m) / (2.0 * l * m)).clamp(-1.0, 1.0).acos();
    [-z.atan2(dy) - (m * k.sin()).atan2(l + m * k.cos()), k, 0.0, 0.075]
}

fn resolve(mut p: P) -> P {
    p.f = p.f.or_else(|| Some(step(p.h, p.reach, p.front_y)));
    p.r = p.r.or_else(|| Some(step(p.h, p.trail, p.rear_y)));
    p
}

fn blend(a: &P, b: &P, k: f64) -> P {
    let l = |x: f64, y: f64| x + (y - x) * k;
    let m = |x: A4, y: A4| [0, 1, 2, 3].map(|i| l(x[i], y[i]));
    let o = |x: Option<A4>, y: Option<A4>| Some(m(x.unwrap_or_default(), y.unwrap_or_default()));
    P {
        x: l(a.x, b.x), z: l(a.z, b.z), yaw: l(a.yaw, b.yaw), h: l(a.h, b.h), tilt: l(a.tilt, b.tilt), lean: l(a.lean, b.lean), roll: l(a.roll, b.roll), tw: l(a.tw, b.tw),
        look: l(a.look, b.look), nod: l(a.nod, b.nod), bank: l(a.bank, b.bank), reach: l(a.reach, b.reach), trail: l(a.trail, b.trail),
        front_y: l(a.front_y, b.front_y), rear_y: l(a.rear_y, b.rear_y), a: m(a.a, b.a), b: m(a.b, b.b), f: o(a.f, b.f), r: o(a.r, b.r),
    }
}

#[derive(Clone, Copy)]
enum Ramp {
    Smooth,
    In,
    Out,
    Flow,
}
use Ramp::{Flow, In, Out, Smooth};

/// Plays a list of key poses, each with the clock time it is reached, then returns to `base`.
fn seq(p: f64, base: &P, keys: &[(f64, P, Ramp)]) -> P {
    let mut prev = *base;
    let mut t = 0.0;
    for (end, frame, ramp) in keys {
        if p <= *end {
            let q = ((p - t) / (end - t)).clamp(0.0, 1.0);
            let u = match ramp {
                In => q * q,
                Out => 1.0 - (1.0 - q) * (1.0 - q),
                Flow => q,
                Smooth => ease(q),
            };
            return blend(&prev, &resolve(*frame), u);
        }
        prev = resolve(*frame);
        t = *end;
    }
    blend(&prev, base, fade(p, t, 1.0))
}

fn idle(t: f64, i: usize, showcase: bool) -> P {
    let i = i as f64;
    let a = t * 3.4 + i * 1.79;
    let b = t * 1.57 + i;
    let u = b.sin() * 0.063;
    let pick = |x: f64, y: f64| if showcase { x } else { y };
    resolve(P {
        x: -1.135 + u,
        z: 0.034 * b.cos(),
        h: 0.946 + 0.013 * a.sin() + 0.009 * (2.0 * a).sin(),
        yaw: pick(0.83, 1.10) + 0.026 * b.cos(),
        lean: 0.12 + 0.03 * (a + 0.9).sin(),
        tw: pick(-0.20, -0.12) + 0.048 * (a * 0.61).cos(),
        nod: -0.11 + 0.039 * a.cos(),
        look: pick(0.49, 0.40) + 0.045 * b.sin(),
        bank: 0.025 * b.sin(),
        reach: 0.19 - u * 0.75,
        trail: -0.21 - u * 0.75,
        a: [-0.85 + 0.10 * a.cos(), -1.87 - 0.09 * a.sin(), 0.26 + 0.055 * b.cos(), -0.17],
        b: [-1.19 + 0.12 * (a + 0.31).sin(), -1.45 + 0.08 * a.cos(), 0.21 + 0.043 * b.sin(), -0.22],
        ..D
    })
}

fn down(x: f64) -> P {
    P {
        x, yaw: 1.47, h: 0.245, tilt: -FRAC_PI_2, lean: 0.025, nod: 0.20, tw: -0.04, a: [-0.51, -0.28, 0.85, 0.25], b: [0.02, -0.33, 0.99, 0.02],
        f: Some([-0.07, 0.1, 0.25, 0.14]), r: Some([-0.43, 0.72, 0.12, -0.09]), ..D
    }
}
fn sit(x: f64) -> P {
    P {
        x, yaw: 1.40, h: 0.28, tilt: -1.16, lean: 0.75, nod: 0.30, a: [0.81, -0.12, 0.22, 0.2], b: [-1.11, -1.16, 0.4, 0.0],
        f: Some([-0.64, 0.50, 0.0, 0.0]), r: Some([-1.21, 1.47, 0.48, 0.0]), ..D
    }
}
fn kneel(x: f64) -> P {
    P {
        x, yaw: 1.3, h: 0.55, lean: 0.56, nod: -0.19, tw: -0.1, a: [-0.35, -0.2, 0.19, 0.0], b: [-0.63, -1.14, 0.35, 0.0],
        f: Some([-1.48, 1.56, 0.0, 0.12]), r: Some([0.06, 1.95, 1.28, 0.15]), ..D
    }
}
fn coil(x: f64) -> P {
    P { x, yaw: 1.34, h: 0.72, lean: 0.59, nod: -0.33, reach: 0.29, trail: -0.33, a: [0.85, -0.44, 0.39, 0.1], b: [0.65, -0.93, 0.38, 0.0], ..D }
}
fn stagger(x: f64) -> P {
    P { x, yaw: 1.32, h: 0.84, lean: -0.31, nod: -0.24, tw: -0.25, roll: -0.18, bank: -0.13, reach: 0.31, trail: -0.34, a: [0.12, -0.46, 1.46, 0.0], b: [-0.15, -0.76, 0.93, 0.22], ..D }
}

fn pin(t: f64, attacker: bool) -> P {
    if !attacker {
        return P {
            lean: 0.05 + 0.024 * (t * 7.0).sin(),
            nod: 0.23 + 0.10 * (t * 5.0).cos(),
            f: Some([-1.17 + 0.09 * (5.0 * t).cos(), 1.05, 0.03, 0.0]),
            r: Some([-0.16, 0.25, 0.16, 0.0]),
            a: [-0.35, -0.31, 1.26, 0.0],
            b: [-0.61, -0.51, 0.88, -0.08],
            ..down(-0.77)
        };
    }
    P {
        x: 0.93, z: 0.54, yaw: 2.72, h: 0.616, tilt: 1.22, lean: 0.39 + 0.022 * (5.0 * t).sin(), roll: 0.16, nod: -0.28, a: [0.43, -0.81, 0.15, -0.2], b: [0.70, -1.12, 0.72, -0.34],
        f: Some([-0.23, 0.63, 0.62, 0.17]), r: Some([0.02, 0.31, 0.5, 0.11]), ..D
    }
}

fn strike(p: f64, base: &P, attack: bool, blocked: bool) -> P {
    if attack {
        let contact = P { x: -0.385, z: 0.025, yaw: 1.43, h: 0.965, lean: 0.2, tw: 0.51, nod: -0.16, look: -0.37, reach: 0.28, trail: -0.18, a: [-1.95, -0.09, 0.08, -0.13], b: [-0.32, -1.37, 0.36, 0.06], ..D };
        return seq(p, base, &[
            (0.19, P { x: -0.91, h: 0.81, lean: 0.095, tw: -0.58, look: 0.64, reach: 0.38, trail: -0.32, a: [-0.2, -0.62, 1.43, 0.2], b: GUARD, ..D }, Smooth),
            (0.33, P { x: -0.55, h: 0.896, yaw: 1.39, lean: 0.29, tw: -0.23, front_y: 0.08, reach: 0.29, a: [-1.42, -0.81, 0.42, 0.35], b: BASE_ARM, ..D }, In),
            (0.43, contact, Flow),
            (0.53, P { x: -0.357, tw: 0.65, a: [-1.94, -0.19, 0.14, -0.25], ..contact }, Out),
            (0.70, P { x: -0.55, h: 0.862, lean: 0.32, tw: 0.21, nod: -0.19, trail: -0.36, rear_y: 0.05, a: [-1.21, -1.05, 0.13, -0.31], b: BASE_ARM, ..D }, Smooth),
        ]);
    }
    if blocked {
        return seq(p, base, &[
            (0.27, P { x: -0.83, yaw: 1.39, h: 0.938, lean: 0.07, tw: 0.12, a: GUARD, b: GUARD, ..D }, Smooth),
            (0.44, P { x: -0.80, yaw: 1.42, h: 0.887, lean: 0.15, nod: -0.02, tw: 0.15, a: GUARD, b: GUARD, ..D }, Smooth),
            (0.55, P { x: -0.93, yaw: 1.32, h: 0.82, lean: -0.06, nod: 0.07, trail: -0.36, a: GUARD, b: GUARD, ..D }, Out),
            (0.71, P { x: -0.98, yaw: 1.36, h: 0.88, lean: 0.19, a: GUARD, b: GUARD, ..D }, Smooth),
        ]);
    }
    seq(p, base, &[
        (0.34, P { x: -0.705, yaw: 1.34, h: 0.923, lean: 0.14, front_y: 0.03, tw: 0.04, a: [-1.3, -0.63, 0.2, 0.1], b: BASE_ARM, ..D }, Smooth),
        (0.423, P { x: -0.65, yaw: 1.36, h: 0.896, lean: 0.1, tw: 0.09, nod: -0.11, a: LOOSE, b: FAR_ARM, ..D }, Smooth),
        (0.535, P { lean: -0.21, look: -0.56, nod: -0.42, tw: -0.47, bank: 0.22, ..stagger(-0.795) }, Out),
        (0.70, P { x: -1.13, h: 0.809, lean: 0.18, tw: -0.44, nod: 0.13, look: 0.07, rear_y: 0.11, trail: -0.35, a: [-0.3, -1.18, 0.74, 0.0], b: GUARD, ..D }, Smooth),
        (0.81, P { x: -1.19, h: 0.847, lean: 0.39, tw: -0.20, nod: 0.11, look: 0.03, a: [-0.32, -1.46, 0.22, 0.0], b: GUARD, ..D }, Smooth),
    ])
}

fn fall(p: f64, base: &P, hit: f64) -> P {
    let ground = down(-1.32);
    seq(p, base, &[
        (hit - 0.12, P { x: -0.84, yaw: 1.27, lean: 0.21, h: 0.92, tw: 0.01, a: [-0.63, -1.34, 0.4, 0.0], b: FAR_ARM, ..D }, Smooth),
        (hit, P { x: -0.71, yaw: 1.34, h: 0.94, lean: 0.11, nod: -0.09, a: LOOSE, b: FAR_ARM, ..D }, Smooth),
        (hit + 0.06, P { yaw: 1.41, tilt: -0.38, h: 1.07, tw: 0.04, f: Some([-0.96, 0.65, 0.46, 0.0]), r: Some([0.06, 0.26, 0.0, 0.1]), ..stagger(-1.02) }, Out),
        (hit + 0.14, P { h: 0.85, tilt: -1.22, lean: -0.07, f: Some([-0.71, 0.51, 0.29, 0.0]), r: Some([-0.36, 0.34, 0.34, 0.0]), ..ground }, Flow),
        (hit + 0.21, P { f: Some([-0.42, 0.49, 0.03, 0.14]), r: Some([-0.23, 0.48, 0.17, 0.05]), ..ground }, In),
        (hit + 0.25, P { h: 0.30, nod: 0.30, ..ground }, Out),
        (hit + 0.28, ground, Smooth),
        (hit + 0.35, sit(-1.34), Smooth),
        (hit + 0.43, kneel(-1.31), Smooth),
    ])
}

fn kick(p: f64, base: &P, attack: bool) -> P {
    let impact = 0.47;
    if !attack {
        return fall(p, base, impact);
    }
    let full = P {
        x: -0.437, z: 0.02, yaw: 1.52, h: 1.63, tilt: -1.45, lean: 0.44, nod: 0.61, tw: -0.09, a: [0.44, -0.71, 1.12, 0.05], b: [-0.15, -0.79, 0.96, 0.21],
        f: Some([-0.19, 0.20, 0.05, 0.08]), r: Some([0.02, 0.15, 0.03, 0.055]), ..D
    };
    seq(p, base, &[
        (0.175, P { h: 0.694, ..coil(-1.02) }, Smooth),
        (0.285, P { x: -0.84, yaw: 1.34, h: 1.23, tilt: -0.47, lean: 0.22, nod: 0.13, f: Some(TUCK), r: Some([-0.29, 0.72, 0.39, -0.06]), a: [-1.61, -0.65, 0.28, 0.0], b: [-1.81, -0.43, 0.41, 0.05], ..D }, Out),
        (0.389, P { x: -0.62, h: 1.66, tilt: -1.09, lean: 0.52, f: Some([-1.27, 1.59, 0.37, 0.0]), r: Some([-1.46, 1.71, 0.32, 0.0]), ..full }, Flow),
        (impact, full, In),
        (0.545, P { x: -0.525, h: 1.39, tilt: -1.63, lean: 0.22, f: Some([-0.4, 0.63, 0.33, 0.13]), r: Some([-0.72, 0.82, 0.14, -0.04]), ..full }, Out),
        (0.64, P { x: -0.62, h: 0.84, tilt: -1.47, lean: 0.44, f: Some([-0.63, 1.18, 0.2, 0.08]), r: Some([-0.41, 1.01, 0.04, 0.0]), ..full }, Flow),
        (0.71, P { h: 0.37, tilt: -1.34, lean: 0.68, ..sit(-0.741) }, In),
        (0.76, sit(-0.89), Smooth),
        (0.88, kneel(-1.11), Smooth),
    ])
}

fn slam(p: f64, base: &P, attack: bool, heavy: bool) -> P {
    let q = p * if heavy { 0.63 / 0.65 } else { 1.0 };
    if attack {
        let grabber = P { x: -0.41, yaw: 1.42, h: 0.67, lean: 0.44, nod: -0.23, reach: 0.24, trail: -0.37, a: [-1.63, -0.42, 0.23, 0.12], b: [-1.12, -0.91, 0.09, -0.2], ..D };
        let press = P { x: -0.34, yaw: 1.40, h: 0.978, lean: -0.05, nod: -0.43, reach: 0.17, trail: -0.18, a: [-2.65, -0.24, 0.12, 0.04], b: [-2.55, -0.25, 0.11, -0.07], ..D };
        return seq(q, base, &[
            (0.14, P { x: -0.67, h: 0.88, lean: 0.26, front_y: 0.08, ..grabber }, Smooth),
            (0.232, grabber, Smooth),
            (0.315, P { h: 0.76, lean: 0.21, tw: -0.17, nod: -0.31, a: [-2.13, -0.76, 0.27, 0.05], b: [-2.06, -0.35, 0.24, -0.2], ..grabber }, In),
            (0.413, press, Out),
            (0.467, P { tw: if heavy { 0.25 } else { -0.04 }, h: 0.974, ..press }, Smooth),
            (0.551, P { x: -0.24, h: 0.89, lean: 0.32, nod: -0.22, tw: 0.31, reach: 0.33, a: [-2.25, -0.25, 0.26, 0.0], b: [-2.18, -0.25, 0.31, -0.2], ..press }, In),
            (0.63, P { lean: 0.86, nod: -0.37, a: [-1.14, -0.25, 0.04, 0.0], b: [-1.43, -0.37, 0.03, -0.08], ..kneel(-0.13) }, Flow),
            (0.707, P { lean: 0.71, nod: -0.26, ..kneel(-0.17) }, Out),
            (0.84, P { tw: -0.14, lean: 0.28, nod: -0.04, a: LOOSE, b: BASE_ARM, ..coil(-0.64) }, Smooth),
            (0.92, P { x: -0.89, h: 0.904, front_y: 0.08, tw: -0.18, ..D }, Smooth),
        ]);
    }
    let flying = P {
        x: -0.05, yaw: 0.15, h: 2.43, nod: 0.25, a: [-0.55, -0.9, 1.05, 0.25], b: [0.18, -0.99, 0.89, 0.2], f: Some([-0.55, 0.53, 0.15, 0.13]), r: Some([-0.05, 0.31, 0.63, 0.1]), ..down(-1.12)
    };
    let landed = P { f: Some([-0.53, 0.56, 0.18, 0.13]), r: Some([-0.27, 0.25, 0.13, 0.08]), ..down(-1.16) };
    seq(q, base, &[
        (0.17, P { x: -0.385, yaw: 1.32, lean: 0.24, h: 0.90, a: GRAB, b: LOOSE, ..D }, Smooth),
        (0.238, P { x: -0.37, yaw: 1.10, lean: 0.25, tw: 0.08, nod: -0.18, h: 0.795, a: [-1.05, -0.62, 0.43, 0.0], b: OPEN, ..D }, Smooth),
        (0.315, P { x: -0.33, h: 1.56, yaw: 0.38, tilt: -0.79, lean: 0.08, f: Some(DRIVE), r: Some([-0.42, 0.66, 0.39, 0.2]), ..flying }, In),
        (0.418, flying, Out),
        (0.47, P { yaw: if heavy { 0.64 } else { 0.28 }, x: -0.066, h: 2.45, ..flying }, Smooth),
        (0.55, P { x: -0.755, yaw: 1.17, h: 1.94, tilt: -1.87, lean: 0.05, f: Some([-0.15, 0.38, 0.02, 0.18]), r: Some([0.21, 0.12, 0.23, 0.07]), ..flying }, In),
        (0.63, landed, In),
        (0.672, P { h: 0.342, nod: 0.34, ..landed }, Out),
        (0.744, down(-1.27), Smooth),
        (0.831, sit(-1.31), Smooth),
        (0.926, kneel(-1.19), Smooth),
    ])
}

fn counter(p: f64, base: &P, attack: bool) -> P {
    if attack {
        return seq(p, base, &[
            (0.19, P { x: -0.71, h: 0.795, lean: 0.39, nod: -0.17, a: GUARD, b: GUARD, ..D }, Smooth),
            (0.324, P { x: -0.48, h: 0.572, yaw: 1.41, lean: 0.83, nod: -0.49, tw: -0.27, reach: 0.42, trail: -0.28, a: [0.03, -0.82, 0.47, 0.0], b: GRAB, ..D }, Smooth),
            (0.423, P { x: -0.52, h: 0.82, yaw: 1.51, tw: 0.22, nod: -0.1, f: Some([-0.58, 0.97, 0.0, 0.1]), r: Some([-0.34, 1.73, 0.65, 0.07]), a: OPEN, b: FAR_ARM, ..D }, Smooth),
            (0.50, P { x: -0.39, h: 0.987, yaw: 1.74, lean: -0.39, nod: 0.23, f: Some([-0.29, 0.57, 0.0, 0.07]), r: Some([-1.95, 0.08, 0.21, 0.09]), a: [0.17, -0.71, 1.28, 0.18], b: BASE_ARM, ..D }, In),
            (0.57, P { x: -0.51, h: 0.99, yaw: 1.64, lean: -0.28, nod: 0.23, f: Some([-0.32, 0.54, 0.0, 0.06]), r: Some([-1.67, 0.52, 0.17, 0.09]), a: [-0.6, -0.91, 1.0, 0.16], b: BASE_ARM, ..D }, Out),
            (0.73, P { x: -0.83, h: 0.85, rear_y: 0.11, lean: 0.13, nod: -0.04, a: LOOSE, b: FAR_ARM, ..D }, Smooth),
        ]);
    }
    seq(p, base, &[
        (0.205, P { x: -0.67, tw: -0.3, lean: 0.16, a: [-0.71, -0.21, 1.42, 0.26], b: GUARD, ..D }, Smooth),
        (0.318, P { x: -0.381, yaw: 1.47, tw: 0.57, lean: 0.26, look: -0.35, a: [-2.07, -0.05, 0.12, -0.26], b: LOOSE, ..D }, In),
        (0.465, P { x: -0.402, yaw: 1.52, tw: 0.23, lean: 0.34, nod: 0.06, a: LOOSE, b: FAR_ARM, ..D }, Smooth),
        (0.59, P { h: 0.974, front_y: 0.08, ..stagger(-0.85) }, Out),
        (0.735, P { x: -1.24, yaw: 1.21, lean: 0.57, nod: 0.08, h: 0.79, trail: -0.38, tw: 0.11, a: [-0.48, -2.15, 0.33, -0.34], b: LOOSE, ..D }, Smooth),
        (0.837, P { x: -1.29, h: 0.841, yaw: 1.25, lean: 0.46, tw: 0.12, nod: 0.08, a: GUARD, b: LOOSE, ..D }, Smooth),
    ])
}

/// Four signature styles: leaping lariat, overhead press, spinning high kick and diving two-foot strike.
fn finisher(p: f64, base: &P, attack: bool, wrestler: usize) -> P {
    let style = wrestler % 4;
    if style == 1 {
        return slam(p, base, attack, true);
    }
    if p < 0.246 {
        return seq(p, base, &[
            (0.131, P { x: -1.34, yaw: 0.72, tw: -0.21, h: 0.995, reach: 0.12, trail: -0.13, nod: -0.18, a: if style % 2 == 1 { FLEX } else { UP }, b: if attack { UP } else { GUARD }, ..D }, Smooth),
            (0.246, *base, Smooth),
        ]);
    }
    if style == 3 {
        return kick((p - 0.34) / 0.66, base, attack);
    }
    if !attack {
        let rest = down(-1.29);
        return seq(p, base, &[
            (0.246, *base, Smooth),
            (0.49, P { x: -1.01, h: 0.81, lean: 0.41, nod: -0.29, a: GUARD, b: GUARD, ..D }, Smooth),
            (0.65, P { x: -0.7, yaw: 1.28, h: 0.91, lean: 0.22, tw: 0.11, nod: -0.22, a: LOOSE, b: FAR_ARM, ..D }, Smooth),
            (0.707, P { h: 1.06, tilt: -0.29, f: Some([-0.84, 1.16, 0.63, 0.0]), r: Some(FLIGHT), ..stagger(-1.04) }, Out),
            (0.761, P { h: 0.63, tilt: -1.32, f: Some([-0.7, 0.62, 0.33, 0.14]), r: Some([-0.28, 0.42, 0.26, 0.12]), ..rest }, Flow),
            (0.79, rest, In),
            (0.82, P { h: 0.293, lean: 0.17, ..rest }, Out),
            (0.869, sit(-1.31), Smooth),
            (0.94, kneel(-1.22), Smooth),
        ]);
    }
    let lariat = style == 0;
    let turn = if lariat { 0.0 } else { 2.0 * PI };
    let launch = P { z: 0.04, ..coil(-1.30) };
    let impact = P {
        x: -0.438, yaw: 1.43, h: 1.25, lean: 0.23, tw: 0.36, nod: -0.28, look: -0.2, a: [-1.58, -0.13, 0.19, -0.26], b: [0.37, -0.41, 0.66, 0.05],
        f: Some([-1.47, 1.57, 0.49, 0.04]), r: Some(FLIGHT), ..D
    };
    let high = P {
        x: -0.4, yaw: 1.92, h: 1.14, tilt: -0.47, lean: 0.17, nod: 0.29, tw: -0.14, a: OPEN, b: BASE_ARM, f: Some([-0.08, 0.37, 0.09, 0.06]), r: Some([-1.82, 0.11, 0.31, 0.09]), ..D
    };
    seq(p, base, &[
        (0.246, *base, Smooth),
        (0.35, launch, Smooth),
        (0.46, P { x: -0.89, h: 0.84, lean: 0.28, yaw: if lariat { 1.34 } else { -1.31 }, tw: -0.38, front_y: 0.06, a: [-0.2, -0.46, 1.47, 0.31], b: BASE_ARM, ..launch }, In),
        (0.55, if lariat {
            P { x: -0.64, h: 1.47, tw: -0.48, a: [-0.23, -0.69, 1.41, 0.23], b: FAR_ARM, ..impact }
        } else {
            P { x: -0.87, yaw: -2.93, tilt: -0.13, h: 1.34, f: Some(TUCK), r: Some(DRIVE), ..high }
        }, Out),
        (0.65, if lariat { impact } else { P { yaw: high.yaw - 2.0 * PI, ..high } }, In),
        (0.72, if lariat {
            P { x: -0.09, h: 1.08, tw: 0.55, ..impact }
        } else {
            P { x: -0.38, h: 1.02, yaw: 1.68 - 2.0 * PI, f: Some([-0.13, 0.27, 0.0, 0.09]), r: Some([-1.5, 0.79, 0.34, 0.05]), ..high }
        }, Out),
        (0.82, P { yaw: 1.33 - turn, ..kneel(-0.34) }, Smooth),
        (0.91, P { yaw: 1.27 - turn, a: LOOSE, b: FAR_ARM, ..coil(-0.822) }, Smooth),
        (1.0, P { yaw: base.yaw - turn, ..*base }, Smooth),
    ])
}

fn show(t: f64, p: f64, base: &P, attacker: bool, act: Act, style: usize) -> P {
    let win = act == Act::Win;
    let enter = act == Act::Entrance;
    if win && !attacker {
        return seq(p, base, &[
            (0.35, P { h: 0.77, nod: 0.1, a: DROOP, b: LOOSE, ..coil(-1.33) }, Smooth),
            (0.57, P { nod: 0.03, lean: 0.45, yaw: 0.92, a: LOOSE, b: LOOSE, ..kneel(-1.42) }, Smooth),
            (1.0, P { nod: 0.22 + 0.02 * (t * 3.0).cos(), lean: 0.56, yaw: 0.92, a: LOOSE, b: LOOSE, ..kneel(-1.45) }, Smooth),
        ]);
    }
    if !enter && !attacker {
        return *base;
    }
    let x = if win { -0.24 } else { -1.155 };
    let (a, b) = [(UP, FLEX), (FLEX, UP), (OPEN, UP), (UP, UP)][style % 4];
    let peak = P {
        x, h: 0.99 + 0.009 * (t * 4.0).sin(), yaw: if win { 0.28 } else { 0.48 }, tw: -0.16, lean: -0.042, nod: -0.11 + 0.071 * (t * 4.0).sin(), bank: 0.07 * (t * 3.5).cos(),
        look: 0.15 * (t * 2.0).cos(), reach: 0.13, trail: -0.15, a, b, ..D
    };
    if enter {
        if p < 0.39 {
            let walk = p / 0.39;
            let s = walk * 4.0 * PI;
            let advance = resolve(P {
                x: -1.87 + 0.715 * walk, z: -0.26 * (1.0 - walk), h: 0.958 + 0.029 * (2.0 * s).cos(), yaw: 0.98, lean: 0.06, tw: -0.18 + 0.18 * s.sin(), nod: -0.09, look: 0.36,
                reach: 0.163 * s.cos(), trail: -0.163 * s.cos(), front_y: 0.119 * s.sin().max(0.0), rear_y: 0.119 * (-s.sin()).max(0.0),
                a: [0.38 * s.cos(), -0.6, 0.28, 0.07], b: [-0.38 * s.cos(), -0.6, 0.28, 0.07], ..D
            });
            return blend(&advance, base, fade(p, 0.31, 0.39));
        }
        return seq((p - 0.39) / 0.61, base, &[
            (0.16, P { lean: 0.27, tw: -0.21, a: FLEX, b: FLEX, ..coil(-1.10) }, Smooth),
            (0.39, peak, Smooth),
            (0.66, peak, Smooth),
        ]);
    }
    if win {
        return seq(p, base, &[
            (0.22, P { x: -0.896, h: 0.89, yaw: 0.92, front_y: 0.09, reach: 0.29, tw: -0.19, a: LOOSE, b: BASE_ARM, ..D }, Smooth),
            (0.43, P { x: -0.56, h: 0.972, yaw: 0.71, rear_y: 0.11, tw: -0.21, a: BASE_ARM, b: LOOSE, ..D }, Smooth),
            (0.59, P { x, h: 0.786, yaw: 0.42, tw: -0.18, lean: 0.32, nod: -0.13, a: FLEX, b: FLEX, ..D }, Smooth),
            (0.734, peak, Out),
            (1.0, peak, Smooth),
        ]);
    }
    let held = if act == Act::Heal { P { a: OPEN, b: OPEN, nod: -0.275, ..peak } } else { peak };
    seq(p, base, &[
        (0.197, P { yaw: 0.73, tw: -0.26, lean: 0.32, a: FLEX, b: FLEX, ..coil(-1.135) }, Smooth),
        (0.414, held, Out),
        (0.652, held, Smooth),
    ])
}

/// What is happening in the ring: the move, the corner that makes it, its clock and whose style it uses.
#[derive(Clone, Copy, Debug)]
pub struct Action {
    pub act: Act,
    pub side: usize,
    pub p: f64,
    pub wrestler: usize,
}

fn choose(t: f64, i: usize, action: Option<Action>, showcase: bool) -> P {
    let base = idle(t, i, showcase);
    let Some(a) = action else { return base };
    let p = a.p.clamp(0.0, 1.0);
    let att = i == a.side;
    match a.act {
        Act::Slap => strike(p, &base, att, false),
        Act::Block => strike(p, &base, !att, true),
        Act::Dropkick => kick(p, &base, att),
        Act::Bodyslam => slam(p, &base, att, false),
        Act::Reverse => counter(p, &base, att),
        Act::Finisher => finisher(p, &base, att, a.wrestler),
        Act::Pin => blend(&base, &resolve(pin(t, att)), fade(p, 0.0, 0.23)),
        Act::Save => {
            let hold = resolve(pin(t, !att));
            let burst = if att {
                P { tilt: -1.24, lean: 0.22, h: 0.558, roll: 0.21, f: Some([-1.26, 0.61, 0.19, 0.19]), r: Some([-1.64, 0.24, 0.05, 0.17]), a: OPEN, b: GRAB, ..down(-0.74) }
            } else {
                P { h: 0.962, z: 0.31, yaw: 2.25, tilt: -0.26, f: Some(DRIVE), r: Some([-0.12, 0.64, 0.21, 0.14]), ..stagger(-0.29) }
            };
            seq(p, &hold, &[
                (0.15, hold, Smooth),
                (0.34, burst, Out),
                (0.50, if att { sit(-0.91) } else { P { z: 0.28, ..sit(-0.86) } }, Smooth),
                (0.73, kneel(-1.07), Smooth),
                (1.0, base, Smooth),
            ])
        }
        Act::Win | Act::Cheer | Act::Heal | Act::Entrance => show(t, p, &base, att, a.act, a.wrestler + i),
    }
}

fn mul(a: &Mat, b: &Mat) -> Mat {
    std::array::from_fn(|i| (0..4).map(|k| a[k * 4 + i % 4] * b[i / 4 * 4 + k]).sum())
}

#[derive(Clone, Copy)]
enum Order {
    Xyz,
    Yxz,
    Yzx,
}

fn place(at: [f64; 3], [x, y, z]: [f64; 3], order: Order) -> Mat {
    let (sx, cx) = x.sin_cos();
    let (sy, cy) = y.sin_cos();
    let (sz, cz) = z.sin_cos();
    let rx: Mat = [1.0, 0.0, 0.0, 0.0, 0.0, cx, sx, 0.0, 0.0, -sx, cx, 0.0, 0.0, 0.0, 0.0, 1.0];
    let ry: Mat = [cy, 0.0, -sy, 0.0, 0.0, 1.0, 0.0, 0.0, sy, 0.0, cy, 0.0, 0.0, 0.0, 0.0, 1.0];
    let rz: Mat = [cz, sz, 0.0, 0.0, -sz, cz, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    let mut m = match order {
        Order::Xyz => mul(&mul(&rx, &ry), &rz),
        Order::Yxz => mul(&mul(&ry, &rx), &rz),
        Order::Yzx => mul(&mul(&ry, &rz), &rx),
    };
    (m[12], m[13], m[14]) = (at[0], at[1], at[2]);
    m
}

/// World matrices of all fifteen joints of one wrestler.
pub type Skeleton = [Mat; JOINTS];

fn build(p: &P, i: usize) -> Skeleton {
    let d = if i == 0 { 1.0 } else { -1.0 };
    let root = place([d * p.x, 0.0, p.z], [0.0, d * p.yaw, 0.0], Order::Xyz);
    assemble(p, i, d, &root)
}

fn assemble(p: &P, i: usize, d: f64, root: &Mat) -> Skeleton {
    let mut s: Skeleton = [[0.0; 16]; JOINTS];
    s[HIPS] = mul(root, &place([0.0, p.h, 0.0], [p.tilt, 0.0, 0.0], Order::Yxz));
    s[BODY] = mul(&s[HIPS], &place([0.0, 0.1, 0.0], [p.lean, d * p.tw, d * p.roll], Order::Yxz));
    s[HEAD] = mul(&s[BODY], &place([0.0, 0.67, 0.0], [p.nod, d * p.look, d * p.bank], Order::Yxz));
    for j in 0..2 {
        let sg = if j == 1 { 1.0 } else { -1.0 };
        let near = i == j;
        let [x, e, f, w] = if near { p.a } else { p.b };
        s[ARM + j] = mul(&s[BODY], &place([sg * 0.31, 0.54, 0.0], [x, sg * w, sg * f], Order::Yzx));
        s[FOREARM + j] = mul(&s[ARM + j], &place([0.0, -0.37, 0.0], [e, 0.0, 0.0], Order::Xyz));
        s[HAND + j] = mul(&s[FOREARM + j], &place([0.0, -0.33, 0.0], [-0.06, 0.0, 0.0], Order::Xyz));
        let [a, k, foot, splay] = (if near { p.r } else { p.f }).unwrap_or_default();
        s[THIGH + j] = mul(&s[HIPS], &place([sg * 0.15, 0.0, 0.0], [a, sg * splay, 0.0], Order::Yxz));
        s[SHIN + j] = mul(&s[THIGH + j], &place([0.0, -0.47, 0.0], [k, 0.0, 0.0], Order::Xyz));
        s[FOOT + j] = mul(&s[SHIN + j], &place([0.0, -0.45, 0.0], [foot - a - k, 0.0, 0.0], Order::Xyz));
    }
    // Keep soles, knees and elbows on top of the mat between key poses.
    let mut gap = 0.0f64;
    let mut test = |joint: usize, x: f64, y: f64, z: f64, r: f64| {
        let e = &s[joint];
        gap = gap.min(e[1] * x + e[5] * y + e[9] * z + e[13] - r);
    };
    for j in 0..2 {
        test(FOOT + j, 0.0, -0.109, -0.149, 0.0);
        test(FOOT + j, 0.0, -0.109, 0.243, 0.0);
        test(SHIN + j, 0.0, 0.0, 0.0, 0.186);
        test(FOREARM + j, 0.0, 0.0, 0.0, 0.094);
        test(HAND + j, 0.0, -0.04, 0.0, 0.147);
    }
    test(HEAD, 0.0, 0.217, 0.0, 0.241);
    test(BODY, 0.0, 0.42, 0.0, 0.21);
    if gap < 0.0 {
        for m in &mut s {
            m[13] -= gap;
        }
    }
    s
}

/// Poses both wrestlers. `t` runs the idle sway and `showcase` is the calmer stance before the bell.
pub fn pose_pair(t: f64, action: Option<Action>, showcase: bool) -> [Skeleton; 2] {
    [0, 1].map(|i| build(&choose(t, i, action, showcase), i))
}

/// Tag partners lean on the ropes and wait for their turn.
pub fn pose_partner(t: f64, i: usize, at: [f64; 3]) -> Skeleton {
    let d = if i == 1 { -1.0 } else { 1.0 };
    let hold = P { h: 1.025 + (t * 5.0).sin() * 0.012, tilt: 0.0, lean: 0.0, nod: 0.0, a: [-1.25, -1.44, 0.0, 0.0], b: [-1.25, -1.44, 0.0, 0.0], f: Some([0.0; 4]), r: Some([0.0; 4]), ..D };
    assemble(&hold, i, 1.0, &place(at, [0.0, d * 0.7, 0.0], Order::Xyz))
}
