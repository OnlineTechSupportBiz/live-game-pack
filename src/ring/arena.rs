// Ring Royale: the ring and the camera. The mat, ropes, posts and cage are flat shapes placed with
// the same camera that films the wrestlers, so both always line up.
use super::body::{BODY, FOOT, HAND, HEAD, HIPS};
use super::canvas::{rgb, rgba, Canvas, Paint, Rgba, P2};
use super::pose::{Act, Action, Mat, Skeleton};
use super::rules::Mode;
use super::stage::{H, W};
use std::f32::consts::TAU;

/// Ring size in meters: half its width, and where the front and back ropes are.
pub const HALF: f32 = 2.75;
pub const FRONT: f32 = 2.05;
pub const BACK: f32 = -1.9;
/// The part of the picture the wrestlers may fill, and where the mat sits in it.
const VIEW_W: f32 = 1040.0;
const VIEW_H: f32 = 650.0;
const FLOOR: f64 = 0.525;
const EYE: f64 = 2.35;
const AIM: f64 = 1.1;
const DISTANCE: f64 = 7.6;

/// Colors of one corner, from the main tone to the light and deep ones.
pub struct Corner {
    pub main: Rgba,
    pub light: Rgba,
    pub deep: Rgba,
}
pub const CORNER: [Corner; 2] = [
    Corner { main: rgb(0xff2458), light: rgb(0xff9db0), deep: rgb(0x8d0a2b) },
    Corner { main: rgb(0x1487ff), light: rgb(0x8fe3ff), deep: rgb(0x0a2f9c) },
];

/// What the ring should feel like right now.
pub struct Mood {
    pub t: f32,
    pub charge: [f32; 2],
    pub surge: bool,
    pub shock: f32,
}

/// Follows both wrestlers: opens up fast for big moves and settles slowly.
pub struct Camera {
    x: f64,
    wide: f64,
    tall: f64,
    turn: f64,
    lift: f64,
    fresh: bool,
    pub view: Mat,
    pub proj: Mat,
}

impl Camera {
    pub fn new() -> Self {
        Self { x: 0.0, wide: 3.4, tall: 1.9, turn: 0.0, lift: 0.0, fresh: true, view: [0.0; 16], proj: [0.0; 16] }
    }

    /// Cuts straight to the next pair instead of gliding there.
    pub fn cut(&mut self) {
        self.fresh = true;
    }

    pub fn film(&mut self, pair: &[Skeleton; 2], act: Option<Action>, t: f64, dt: f64) {
        self.follow(pair, act, dt);
        self.shoot(t);
    }

    fn follow(&mut self, pair: &[Skeleton; 2], act: Option<Action>, dt: f64) {
        let (mut x0, mut x1, mut y1) = (9.0f64, -9.0f64, 0.0f64);
        for s in pair {
            for (joint, r, up) in [(HEAD, 0.24, 0.44), (HIPS, 0.22, 0.0), (FOOT, 0.13, 0.0), (FOOT + 1, 0.13, 0.0), (HAND, 0.1, 0.0), (HAND + 1, 0.1, 0.0)] {
                let e = &s[joint];
                let (px, py) = (e[12] + e[4] * up * 0.5, e[13] + e[5].max(0.0) * up);
                x0 = x0.min(px - r);
                x1 = x1.max(px + r);
                y1 = y1.max(py + r * 0.5);
            }
        }
        let wide = (x1 - x0 + 0.35).clamp(3.3, 5.2);
        let tall = (y1 + 0.12).clamp(1.85, 2.8);
        let x = ((x0 + x1) / 2.0).clamp(-1.1, 1.1) * 0.85;
        let turn = act.map_or(0.0, |a| {
            let away = if a.side == 1 { -1.0 } else { 1.0 };
            away * match a.act {
                Act::Finisher => 0.26,
                Act::Pin => 0.2,
                Act::Win => 0.16,
                _ => 0.0,
            }
        });
        let lift = match act.map(|a| a.act) {
            Some(Act::Pin) => -0.5,
            Some(Act::Finisher) => -0.55,
            _ => 0.0,
        };
        if self.fresh {
            (self.x, self.wide, self.tall, self.turn, self.lift, self.fresh) = (x, wide, tall, 0.0, 0.0, false);
        }
        let glide = |from: f64, to: f64, time: f64| from + (to - from) * (1.0 - (-dt / time).exp());
        self.wide = glide(self.wide, wide, if wide > self.wide { 0.13 } else { 0.55 });
        self.tall = glide(self.tall, tall, if tall > self.tall { 0.12 } else { 0.5 });
        self.x = glide(self.x, x, 0.28);
        self.turn = glide(self.turn, turn, if turn != 0.0 { 0.38 } else { 0.7 });
        self.lift = glide(self.lift, lift, 0.5);
    }

    fn shoot(&mut self, t: f64) {
        let turn = self.turn + (t * 0.31).sin() * 0.035;
        let eye = [self.x + turn.sin() * DISTANCE, EYE + self.lift, turn.cos() * DISTANCE];
        let target = [self.x, AIM, 0.0];
        let unit = |v: [f64; 3]| {
            let l = v.iter().map(|c| c * c).sum::<f64>().sqrt();
            v.map(|c| c / l)
        };
        let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let z = unit([eye[0] - target[0], eye[1] - target[1], eye[2] - target[2]]);
        let x = unit(cross([0.0, 1.0, 0.0], z));
        let y = cross(z, x);
        self.view = [x[0], y[0], z[0], 0.0, x[1], y[1], z[1], 0.0, x[2], y[2], z[2], 0.0, -dot(x, eye), -dot(y, eye), -dot(z, eye), 1.0];
        // Pixels per meter at the wrestlers, limited by the width and by the clear height above the mat.
        let k = (VIEW_W as f64 / self.wide).min(VIEW_H as f64 / self.tall);
        let half = H as f64 / k / 2.0 / DISTANCE.hypot(EYE + self.lift - AIM);
        let (near, far) = (0.1, 60.0);
        let mut p = [0.0; 16];
        p[5] = 1.0 / half;
        p[0] = p[5] * H as f64 / W as f64;
        p[10] = -(far + near) / (far - near);
        p[11] = -1.0;
        p[14] = -2.0 * far * near / (far - near);
        self.proj = p;
        // Keep the mat line steady on screen while the zoom changes.
        let at = self.ndc([self.x, 0.0, 0.0]);
        self.proj[8] += at[0];
        self.proj[9] -= (1.0 - 2.0 * FLOOR) - at[1];
    }

    fn ndc(&self, [x, y, z]: [f64; 3]) -> [f64; 2] {
        let mul = |m: &Mat, v: [f64; 4]| [0, 1, 2, 3].map(|i| m[i] * v[0] + m[4 + i] * v[1] + m[8 + i] * v[2] + m[12 + i] * v[3]);
        let c = mul(&self.proj, mul(&self.view, [x, y, z, 1.0]));
        [c[0] / c[3], c[1] / c[3]]
    }

    /// Where a spot in the arena lands on the stage picture.
    pub fn project(&self, x: f32, y: f32, z: f32) -> P2 {
        let [nx, ny] = self.ndc([x as f64, y as f64, z as f64]);
        [((nx + 1.0) * W as f64 / 2.0) as f32, ((1.0 - ny) * H as f64 / 2.0) as f32]
    }

    /// Chest height of a wrestler on the stage picture, where hits land.
    pub fn chest(&self, s: &Skeleton) -> P2 {
        let e = &s[BODY];
        self.project((e[12] + e[4] * 0.35) as f32, (e[13] + e[5] * 0.35) as f32, e[14] as f32)
    }
}

fn line(c: &mut Canvas, a: P2, b: P2, color: Rgba, width: f32) {
    c.stroke(&[a, b], false, width, color);
}

/// Draws the ring. Returns the size of one meter at the center of the mat.
pub fn draw(c: &mut Canvas, cam: &Camera, mode: Mode, bodies: &[Skeleton], mood: &Mood) {
    c.save();
    let s = cam.project(1.0, 0.0, 0.18)[0] - cam.project(0.0, 0.0, 0.18)[0];
    let sz = s * 0.0072;
    mat(c, cam, s, sz, mood);
    if mode == Mode::Cage {
        cage(c, cam, sz);
    }
    ropes(c, cam, s, sz, mood);
    pools(c, cam, s, bodies, mood);
    c.restore();
}

fn mat(c: &mut Canvas, cam: &Camera, s: f32, sz: f32, mood: &Mood) {
    let square = |x: f32, z: f32, b: f32| [cam.project(-x, 0.0, z), cam.project(x, 0.0, z), cam.project(x, 0.0, b), cam.project(-x, 0.0, b)];
    let (y0, y1) = (cam.project(0.0, 0.0, BACK)[1], cam.project(0.0, 0.0, FRONT)[1]);
    c.shape(&square(HALF + 0.28, BACK - 0.16, FRONT + 0.3), rgb(0x26234f), rgb(0x080920), 5.0 * sz);
    let top = square(HALF + 0.17, BACK - 0.09, FRONT + 0.15);
    let canvas_tone = [(0.0, rgb(0x5d5aa8)), (0.4, rgb(0xb9b7ea)), (0.78, rgb(0x8f8cd0)), (1.0, rgb(0x5a5899))];
    c.shape(&top, Paint::Stops([0.0, y0], [0.0, y1], &canvas_tone), rgb(0xe4e5ff), 2.0 * sz);
    c.save();
    c.clip(&top);
    let sides = [(0.0, rgba(0xff196e, 0.63)), (0.42, rgba(0xff196e, 0.063)), (0.58, rgba(0x00a6ff, 0.063)), (1.0, rgba(0x00a6ff, 0.66))];
    c.rect(0.0, y0 - 9.0, W, y1 - y0 + 40.0, Paint::Stops([0.0, 0.0], [W, 0.0], &sides));
    if mood.surge {
        c.rect(0.0, y0 - 9.0, W, y1 - y0 + 40.0, rgba(0xffd43a, 0.16 + 0.1 * (mood.t * 7.0).sin()));
    }
    c.stroke(&square(HALF - 0.11, BACK + 0.18, FRONT - 0.2), true, 2.0 * sz, rgb(0x4e497d));
    c.stroke(&square(HALF - 0.19, BACK + 0.26, FRONT - 0.28), true, sz, rgb(0xd4d0ff));
    // Crown painted on the canvas, squashed to lie flat.
    let e = cam.project(0.0, 0.0, 0.62);
    let flat = (cam.project(0.0, 0.0, 1.12)[1] - cam.project(0.0, 0.0, 0.12)[1]).abs() / s;
    c.translate(e[0], e[1]);
    c.scale(s, s * flat);
    for r in [1.04, 0.96] {
        let ring: Vec<P2> = (0..72).map(|i| i as f32 / 72.0 * TAU).map(|a| [r * a.cos(), r * a.sin()]).collect();
        c.stroke(&ring, true, 0.035, rgba(0x5a548f, 0.78));
    }
    c.fill(&[[-0.68, -0.39], [-0.24, -0.14], [0.0, -0.71], [0.24, -0.14], [0.68, -0.39], [0.44, 0.31], [-0.44, 0.31]], rgb(0x534b8d));
    c.fill(&[[-0.44, 0.4], [0.44, 0.4], [0.39, 0.53], [-0.39, 0.53]], rgb(0x534b8d));
    c.fill(&[[0.0, -0.3], [0.1, -0.05], [0.0, 0.13], [-0.1, -0.05]], rgb(0xaaa6db));
    c.restore();
}

fn cage(c: &mut Canvas, cam: &Camera, sz: f32) {
    c.save();
    c.clip(&[cam.project(-HALF, 0.0, BACK), cam.project(HALF, 0.0, BACK), cam.project(HALF, 3.1, BACK), cam.project(-HALF, 3.1, BACK)]);
    for i in 0..98 {
        let n = -HALF - 6.0 + i as f32 * 0.18;
        for d in [-1.0, 1.0] {
            line(c, cam.project(n, 0.0, BACK), cam.project(n + 3.25 * d, 3.25, BACK), rgba(0xc5c9f6, 0.34), 0.9 * sz);
        }
    }
    c.restore();
    for i in 0..5 {
        let n = -HALF + i as f32 * HALF / 2.0;
        line(c, cam.project(n, 0.0, BACK), cam.project(n, 3.1, BACK), rgb(0x51557c), 4.5 * sz);
    }
    line(c, cam.project(-HALF, 3.1, BACK), cam.project(HALF, 3.1, BACK), rgb(0xeeeeff), 4.0 * sz);
}

fn post(c: &mut Canvas, [x, y]: P2, width: f32, height: f32, color: Rgba) {
    let shine = [(0.0, rgb(0x111332)), (0.28, color), (0.55, rgb(0x292141)), (1.0, rgb(0x080817))];
    c.rect(x - width / 2.0, y - height, width, height, Paint::Stops([x - width / 2.0, 0.0], [x + width / 2.0, 0.0], &shine));
}

fn ropes(c: &mut Canvas, cam: &Camera, s: f32, sz: f32, mood: &Mood) {
    // Hard landings ripple through the ropes.
    let sway = |y: f32| if mood.shock > 0.0 { (mood.t * 46.0 + y * 4.0).sin() * 0.045 * mood.shock } else { 0.0 };
    for (corner, sign) in CORNER.iter().zip([-1.0f32, 1.0]) {
        let x = sign * HALF;
        let a = cam.project(x, 0.0, BACK);
        post(c, a, 0.157 * s, a[1] - cam.project(x, 1.75, BACK)[1], corner.light);
        for j in 0..3 {
            let y = 0.52 + j as f32 * 0.47;
            let center = cam.project(0.0, y + sway(j as f32), BACK);
            let (v, end) = (cam.project(x, y, BACK), cam.project(x, y, FRONT));
            let mut rope = |a: P2, b: P2, color: Rgba, shine: Rgba| {
                line(c, a, b, rgb(0x1c1530), 7.0 * sz);
                line(c, a, b, color, 4.7 * sz);
                line(c, [a[0], a[1] - 1.3 * sz], [b[0], b[1] - 1.3 * sz], shine, 1.2 * sz);
            };
            rope(v, center, [rgb(0x565a8c), rgb(0xd5d5ee), corner.main][j], if j == 2 { corner.light } else { rgb(0xffffff) });
            rope(v, end, [corner.main, rgb(0xe0daf2), corner.main][j], corner.light);
            let u = cam.project(sign * (HALF - 0.09), y, BACK + 0.05);
            post(c, [u[0], u[1] + 0.1 * s], 0.35 * s, 0.22 * s, corner.main);
            c.rect(u[0] - 0.175 * s, u[1] - 0.101 * s, 0.35 * s, 0.018 * s, corner.light);
        }
    }
}

/// Colored light and a soft shadow under every wrestler.
fn pools(c: &mut Canvas, cam: &Camera, s: f32, bodies: &[Skeleton], mood: &Mood) {
    for (n, b) in bodies.iter().enumerate() {
        let e = &b[HIPS];
        let q = cam.project(e[12] as f32, 0.0, e[14] as f32);
        c.save();
        c.translate(q[0], q[1]);
        if n < 2 {
            let glow = 0.62 + 0.25 * mood.charge[n] + 0.12 * (mood.t * 5.0 + n as f32).sin();
            let (tone, rim) = ([0xff2458, 0x1487ff][n], [0xffaaba, 0x96e4ff][n]);
            c.save();
            c.scale(s * 1.02, s * 0.27);
            c.spot(&[(0.2, rgba(tone, 0.75 * glow)), (0.696, rgba(tone, 0.42 * glow)), (1.0, rgba(tone, 0.0))]);
            let ring: Vec<P2> = (0..48).map(|i| i as f32 / 48.0 * TAU).map(|a| [0.72 * a.cos(), 0.72 * a.sin()]).collect();
            c.stroke(&ring, true, 0.05, rgba(rim, 0.75 * glow));
            c.restore();
        }
        c.scale(s * 0.8, s * 0.19);
        c.spot(&[(0.03, rgba(0x0b0724, 0.77)), (0.593, rgba(0x0f0a2c, 0.44)), (1.0, rgba(0x0f0a2c, 0.0))]);
        c.restore();
    }
}
