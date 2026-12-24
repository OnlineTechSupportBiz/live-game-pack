// Ring Royale: the sixteen wrestlers. Every body is modeled in code at load time, in meters,
// from ellipse sections, tubes and face panels, and split over fifteen joints.
use std::f64::consts::{PI, TAU};

pub const HIPS: usize = 0;
pub const BODY: usize = 1;
pub const HEAD: usize = 2;
pub const ARM: usize = 3;
pub const FOREARM: usize = 5;
pub const HAND: usize = 7;
pub const THIGH: usize = 9;
pub const SHIN: usize = 11;
pub const FOOT: usize = 13;
pub const JOINTS: usize = 15;

type P3 = [f64; 3];

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BodyVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// Linear color.
    pub color: [f32; 3],
    pub joint: u32,
}

pub struct BodyMesh {
    pub vertices: Vec<BodyVertex>,
    pub indices: Vec<u32>,
    /// Indices past this point are the championship belt, which is only worn after a title win.
    pub belt_start: u32,
}

/// Costume colors for one corner. Hair, masks and face paint stay the wrestler's own.
#[derive(Clone, Copy)]
pub struct Kit {
    pub main: u32,
    pub dark: u32,
    pub trim: Option<u32>,
}

/// Red corner, blue corner, and the white alternate gear.
pub fn kit(side: usize, alternate: bool) -> Kit {
    let (main, dark) = [(0xee1a3e, 0x2c0f1d), (0x1a68ff, 0x101d4b)][side];
    if alternate { Kit { main, dark: 0xe9e5f6, trim: Some(0x17132c) } } else { Kit { main, dark, trim: None } }
}

// skin, hair, hair highlight, suit, main, trim, iris
const PALETTE: [[u32; 7]; 16] = [
    [0xd18b65, 0xb50928, 0xff4424, 0x1e1524, 0xe5182c, 0xffcb47, 0x78d09a],
    [0x87452e, 0xc1d8ee, 0xffffff, 0x10245d, 0x1965ff, 0xc2f8ff, 0x47ccff],
    [0xe6ae98, 0x421c77, 0xb064ff, 0x17132c, 0x803dd5, 0xd7f8ff, 0xab70ed],
    [0xd89766, 0xe49335, 0xffe793, 0x451a22, 0xed3328, 0xffd160, 0x59afca],
    [0xf3c1a2, 0x185236, 0x3ce384, 0x08272b, 0x0fbd5c, 0xcff96c, 0x69db48],
    [0x763e2c, 0x211827, 0x61333a, 0x61201e, 0xf31a46, 0xffce25, 0x9e6434],
    [0xe2ac93, 0xecd7b7, 0xfff7e7, 0x172c49, 0x4f9dd7, 0xddfaff, 0x519bd3],
    [0xb66d49, 0x261727, 0x7c2246, 0x3b1127, 0xe51f32, 0xffb42e, 0x6bdb61],
    [0xa45d3c, 0x231934, 0x56346c, 0x112048, 0x009cab, 0xffd44a, 0xbc7d33],
    [0x995337, 0x332129, 0x884845, 0x173440, 0x0ed5bc, 0xfbffdd, 0x7a5128],
    [0xe1a399, 0x1b204c, 0x505ad6, 0x15122a, 0x373be3, 0xc4e8ff, 0x48d17a],
    [0xe59f79, 0xec2680, 0xff90d0, 0x1d142c, 0xe72582, 0x72ffea, 0x3cb4e6],
    [0xbc7352, 0x027f8b, 0x24ffed, 0x111634, 0x2346dc, 0xd3faff, 0xb0e85c],
    [0xbc7c59, 0xedcb77, 0xfff4c7, 0x122b50, 0x1941d5, 0xf3ffff, 0x6dcfcb],
    [0x66331f, 0x61251d, 0xfb691e, 0x2a1521, 0xfa4a12, 0xffe15c, 0xac692e],
    [0xe2a177, 0x14182a, 0x5f5689, 0x34112d, 0xc50925, 0xffc839, 0x6c4931],
];

/// Face outline: height, half width, half depth, depth offset.
const FACE: [[f64; 4]; 11] = [
    [0.009, 0.033, 0.046, 0.061], [0.036, 0.075, 0.085, 0.047], [0.079, 0.12, 0.129, 0.023], [0.133, 0.151, 0.157, 0.012],
    [0.195, 0.176, 0.180, 0.003], [0.251, 0.181, 0.186, -0.001], [0.314, 0.183, 0.188, -0.006], [0.374, 0.174, 0.174, -0.008],
    [0.425, 0.145, 0.141, -0.009], [0.468, 0.097, 0.093, -0.012], [0.487, 0.012, 0.012, -0.012],
];

fn to_linear(c: f64) -> f64 {
    if c < 0.04045 { c * 0.0773993808 } else { (c * 0.9478672986 + 0.0521327014).powf(2.4) }
}

fn to_srgb(c: f64) -> f64 {
    if c < 0.0031308 { c * 12.92 } else { 1.055 * c.powf(0.41666) - 0.055 }
}

pub fn linear(hex: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| to_linear(((hex >> s) & 255) as f64 / 255.0) as f32)
}

/// The same color, brighter or darker.
fn tint(hex: u32, k: f64) -> u32 {
    [16, 8, 0].iter().fold(0, |out, s| {
        let v = to_srgb(to_linear(((hex >> s) & 255) as f64 / 255.0) * k);
        out | (((v * 255.0).clamp(0.0, 255.0).round() as u32) << s)
    })
}

fn add3(a: P3, b: P3, k: f64) -> P3 {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(a: P3) -> P3 {
    let l = dot(a, a).sqrt();
    if l > 0.0 { a.map(|v| v / l) } else { a }
}

/// Smooth centripetal curve through a list of points.
struct Curve<'a>(&'a [P3]);

impl Curve<'_> {
    fn at(&self, t: f64) -> P3 {
        let pts = self.0;
        let last = pts.len() - 1;
        let p = last as f64 * t;
        let mut i = p.floor() as usize;
        let mut w = p - p.floor();
        if i >= last {
            i = last - 1;
            w = 1.0;
        }
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p0 = if i > 0 { pts[i - 1] } else { add3(add3(pts[0], pts[1], -1.0), pts[0], 1.0) };
        let p3 = if i + 2 <= last { pts[i + 2] } else { add3(add3(pts[last], pts[last - 1], -1.0), pts[last], 1.0) };
        let gap = |a: P3, b: P3| {
            let d = add3(a, b, -1.0);
            dot(d, d).powf(0.25)
        };
        let (mut d0, mut d1, mut d2) = (gap(p0, p1), gap(p1, p2), gap(p2, p3));
        if d1 < 1e-4 {
            d1 = 1.0;
        }
        if d0 < 1e-4 {
            d0 = d1;
        }
        if d2 < 1e-4 {
            d2 = d1;
        }
        [0, 1, 2].map(|k| {
            let (x0, x1, x2, x3) = (p0[k], p1[k], p2[k], p3[k]);
            let t1 = ((x1 - x0) / d0 - (x2 - x0) / (d0 + d1) + (x2 - x1) / d1) * d1;
            let t2 = ((x2 - x1) / d1 - (x3 - x1) / (d1 + d2) + (x3 - x2) / d2) * d1;
            let c2 = -3.0 * x1 + 3.0 * x2 - 2.0 * t1 - t2;
            let c3 = 2.0 * x1 - 2.0 * x2 + t1 + t2;
            x1 + t1 * w + c2 * w * w + c3 * w * w * w
        })
    }

    fn tangent(&self, t: f64) -> P3 {
        unit(add3(self.at((t + 0.0001).min(1.0)), self.at((t - 0.0001).max(0.0)), -1.0))
    }
}

#[derive(Default)]
struct Bin {
    p: Vec<P3>,
    c: Vec<[f32; 3]>,
    f: Vec<u32>,
}

/// Radius along a tube: one value, or a list spread evenly over its length.
#[derive(Clone, Copy)]
enum Girth<'a> {
    Even(f64),
    Along(&'a [f64]),
}

impl Girth<'_> {
    fn at(self, t: f64) -> f64 {
        match self {
            Girth::Even(r) => r,
            Girth::Along(r) => {
                let i = t * (r.len() - 1) as f64;
                let k = i.floor() as usize;
                let u = i - k as f64;
                r[k] * (1.0 - u) + r.get(k + 1).unwrap_or(&r[k]) * u
            }
        }
    }
}

struct Sculptor {
    bins: Vec<Bin>,
    own: [u32; 7],
    kit: Kit,
}

#[allow(clippy::too_many_arguments)]
impl Sculptor {
    fn add(&mut self, joint: usize, color: u32, points: &[P3], faces: &[u32]) {
        let [.., dark, main, trim, _] = self.own;
        // Costume parts follow the corner. The head keeps the wrestler's own colors.
        let color = if joint == HEAD {
            color
        } else if color == main {
            self.kit.main
        } else if color == dark {
            self.kit.dark
        } else if color == trim {
            self.kit.trim.unwrap_or(color)
        } else {
            color
        };
        let bin = &mut self.bins[joint];
        let start = bin.p.len() as u32;
        bin.p.extend_from_slice(points);
        bin.c.extend(std::iter::repeat_n(linear(color), points.len()));
        bin.f.extend(faces.iter().map(|f| start + f));
    }

    fn lattice(&mut self, joint: usize, color: u32, n: usize, rows: usize, at: impl Fn(usize, f64) -> P3) {
        let mut points = Vec::with_capacity(n * rows);
        let mut faces = Vec::with_capacity(n * rows * 6);
        for j in 0..rows {
            for k in 0..n {
                points.push(at(j, k as f64 * TAU / n as f64));
                if j > 0 {
                    let (a, b, n) = (((j - 1) * n + k) as u32, ((j - 1) * n + (k + 1) % n) as u32, n as u32);
                    faces.extend([a, b, a + n, b, b + n, a + n]);
                }
            }
        }
        self.add(joint, color, &points, &faces);
    }

    /// Stacked ellipses. Each row is height, half width, half depth, depth offset and side offset.
    fn shell(&mut self, joint: usize, color: u32, rows: &[&[f64]], n: usize) {
        self.lattice(joint, color, n, rows.len(), |j, a| {
            let r = rows[j];
            let (y, w) = (r[0], r[1]);
            let get = |i: usize, other: f64| r.get(i).copied().unwrap_or(other);
            [get(4, 0.0) + w * a.sin(), y, get(3, 0.0) + get(2, w) * a.cos()]
        });
    }

    fn ball(&mut self, joint: usize, color: u32, at: P3, size: P3, rot: f64, n: usize) {
        let m = ((n as f64 * 0.67).floor() as usize).max(6);
        let (co, si) = (rot.cos(), rot.sin());
        self.lattice(joint, color, n, m + 1, |j, a| {
            let t = (j as f64 / m as f64 - 0.5) * PI;
            let v = t.cos();
            let (x, y) = (size[0] * v * a.sin(), size[1] * t.sin());
            [at[0] + co * x - si * y, at[1] + si * x + co * y, at[2] + size[2] * v * a.cos()]
        });
    }

    fn tube(&mut self, joint: usize, color: u32, points: &[P3], girth: Girth, n: usize, steps: usize) {
        let curve = Curve(points);
        let len = if steps > 0 { steps } else { (2 * points.len() - 2).max(2) };
        let mut axis = [0.0, 0.0, 1.0];
        let mut path = Vec::with_capacity(len + 1);
        for j in 0..=len {
            let t = j as f64 / len as f64;
            let v = curve.tangent(t);
            if dot(axis, v).abs() > 0.98 {
                axis = [1.0, 0.0, 0.0];
            }
            let b = unit(cross(v, axis));
            axis = unit(cross(b, v));
            path.push((curve.at(t), b, axis, girth.at(t)));
        }
        self.lattice(joint, color, n, len + 1, |j, a| {
            let (o, b, ax, r) = path[j];
            add3(add3(o, b, r * a.sin()), ax, r * a.cos())
        });
    }

    fn band(&mut self, joint: usize, color: u32, y0: f64, y1: f64, w: f64, d: f64, z: f64) {
        let rows: [&[f64]; 4] = [
            &[y0, w * 0.97, d * 0.97, z],
            &[y0 + 0.005, w, d, z],
            &[y1 - 0.005, w, d, z],
            &[y1, w * 0.98, d * 0.98, z],
        ];
        self.shell(joint, color, &rows, 14);
    }

    fn stud(&mut self, joint: usize, color: u32, at: P3, w: f64) {
        self.ball(joint, color, at, [w, w, w * 0.76], 0.0, 7);
    }

    fn gem(&mut self, joint: usize, color: u32, [x, y, z]: P3, w: f64, h: f64) {
        let p = [[x, y, z + w * 0.49], [x, y + h, z], [x - w, y, z], [x, y - h, z], [x + w, y, z]];
        self.add(joint, color, &p, &[0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 1]);
    }

    /// A flat shape laid onto the curved face.
    fn panel(&mut self, color: u32, outline: &[[f64; 2]], lift: f64, s: f64) {
        let n = outline.len();
        let (mut mx, mut my) = (0.0, 0.0);
        for [x, y] in outline {
            mx += x * s / n as f64;
            my += y / n as f64;
        }
        let mut p = vec![surface(mx, my, lift + 0.001)];
        for k in 0..n {
            let ([x, y], [u, v]) = (outline[k], outline[(k + 1) % n]);
            let steps = 1 + ((u - x).hypot(v - y) / 0.018).floor() as usize;
            for j in 0..steps {
                let t = j as f64 / steps as f64;
                p.push(surface(s * (x + (u - x) * t), y + (v - y) * t, lift));
            }
        }
        let count = p.len();
        let mut faces = Vec::with_capacity(count * 3);
        for i in 1..count {
            let (mut b, mut d) = (i, if i + 1 < count { i + 1 } else { 1 });
            // Face outward on both halves of the face.
            if (p[b][0] - p[0][0]) * (p[d][1] - p[0][1]) < (p[b][1] - p[0][1]) * (p[d][0] - p[0][0]) {
                std::mem::swap(&mut b, &mut d);
            }
            faces.extend([0, b as u32, d as u32]);
        }
        self.add(HEAD, color, &p, &faces);
    }

    fn spot(&mut self, color: u32, x: f64, y: f64, rx: f64, ry: f64, lift: f64) {
        let ring: Vec<[f64; 2]> = (0..12).map(|i| TAU * i as f64 / 12.0).map(|a| [x + rx * a.cos(), y + ry * a.sin()]).collect();
        self.panel(color, &ring, lift, 1.0);
    }

    fn lock(&mut self, points: &[P3], radii: &[f64], color: u32, accent: Option<u32>) {
        self.tube(HEAD, color, points, Girth::Along(radii), 9, 0);
        if let Some(accent) = accent {
            let sign = |x: f64| if x == 0.0 { 0.0 } else { x.signum() };
            let path: Vec<P3> = points.iter().zip(radii).map(|([x, y, z], r)| [x + sign(*x) * r * 0.36, y + r * 0.46, z + r * 0.79]).collect();
            let thin: Vec<f64> = radii.iter().enumerate().map(|(k, r)| r * if k > 0 { 0.13 } else { 0.06 }).collect();
            self.tube(HEAD, accent, &path, Girth::Along(&thin), 5, 0);
        }
    }

    fn braid(&mut self, path: &[P3], color: u32, r: f64) {
        let curve = Curve(path);
        for k in 0..11 {
            let p = curve.at(k as f64 / 10.0);
            let w = r * (1.0 - 0.035 * k as f64);
            let shade = if k % 3 == 0 { tint(color, 0.74) } else { color };
            self.ball(HEAD, shade, [p[0] + (k as f64 * PI).cos() * 0.009, p[1], p[2]], [w, w * 1.21, w], 0.0, 8);
        }
    }
}

/// Point on the front of the face at a given spot.
fn surface(x: f64, y: f64, lift: f64) -> P3 {
    let k = FACE.iter().position(|a| a[0] >= y).unwrap_or(1).max(1);
    let (a, b) = (FACE[k - 1], FACE[k]);
    let v = ((y - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0);
    let mix = |i: usize| a[i] * (1.0 - v) + b[i] * v;
    [x, y, mix(3) + mix(2) * (1.0 - (x / mix(1)).powi(2)).max(0.006).sqrt() + lift]
}

pub fn sculpt(id: usize, kit: Kit) -> BodyMesh {
    let own = PALETTE[id];
    let [skin, hair, _, dark, main, trim, iris] = own;
    let ink = 0x130f21;
    let white = 0xfff9ef;
    let lips = if id == 10 { 0x46173c } else { 0xaa2645 };
    let is = |list: &[usize]| list.contains(&id);
    let mut s = Sculptor { bins: (0..JOINTS).map(|_| Bin::default()).collect(), own, kit };

    let bare = is(&[0, 1, 3, 4, 5, 6, 7, 8, 9, 11, 13, 14, 15]);
    let hw = 0.265 * if is(&[1, 5, 6, 9, 13, 14]) { 1.06 } else { 1.0 };
    s.shell(HIPS, dark, &[&[-0.146, 0.095, 0.07], &[-0.115, 0.22, 0.16], &[-0.047, hw, 0.18, -0.018], &[0.032, 0.248, 0.17, -0.011], &[0.119, 0.192, 0.14], &[0.126, 0.04, 0.04]], 14);
    s.shell(BODY, dark, &[
        &[-0.048, 0.185, 0.129], &[0.044, 0.191, 0.127], &[0.13, 0.174, 0.122], &[0.235, 0.188, 0.133], &[0.332, 0.226, 0.164, 0.002], &[0.423, 0.261, 0.19, 0.014],
        &[0.492, 0.267, 0.170, 0.005], &[0.556, 0.276, 0.139], &[0.579, 0.242, 0.124], &[0.627, 0.108, 0.09], &[0.64, 0.07, 0.068],
    ], 20);
    s.shell(BODY, skin, &[&[0.581, 0.108, 0.088], &[0.67, 0.086, 0.085], &[0.735, 0.095, 0.089], &[0.785, 0.119, 0.095]], 16);
    s.band(BODY, trim, 0.58, 0.618, 0.118, 0.103, 0.0);
    s.band(BODY, main, 0.588, 0.605, 0.121, 0.107, 0.0);
    s.band(HIPS, main, 0.036, 0.107, 0.251, 0.179, 0.0);
    s.band(HIPS, trim, 0.042, 0.058, 0.254, 0.185, 0.0);
    s.band(HIPS, trim, 0.098, 0.112, 0.241, 0.179, 0.0);
    s.ball(HIPS, trim, [0.0, 0.075, 0.175], [0.081, 0.055, 0.021], 0.0, 12);
    s.gem(HIPS, dark, [0.0, 0.076, 0.194], 0.051, 0.044);
    s.gem(HIPS, main, [0.0, 0.077, 0.214], 0.028, 0.026);

    for i in 0..2 {
        let d = if i == 0 { -1.0 } else { 1.0 };
        let (up, lo, fist, leg, shin, foot) = (ARM + i, FOREARM + i, HAND + i, THIGH + i, SHIN + i, FOOT + i);
        let side = |pts: &[P3]| -> Vec<P3> { pts.iter().map(|[x, y, z]| [x * d, *y, *z]).collect() };
        // Shoulder yoke, contrast chevrons and side piping.
        s.tube(BODY, main, &side(&[[0.068, 0.598, 0.069], [0.166, 0.554, 0.124], [0.247, 0.497, 0.068], [0.26, 0.52, -0.062], [0.126, 0.581, -0.088]]), Girth::Along(&[0.031, 0.05, 0.044, 0.048, 0.033]), 10, 0);
        s.tube(BODY, main, &side(&[[0.245, 0.505, 0.068], [0.203, 0.421, 0.140], [0.156, 0.305, 0.119], [0.125, 0.207, 0.096], [0.16, 0.064, 0.063], [0.184, 0.009, 0.046]]), Girth::Along(&[0.042, 0.036, 0.03, 0.028, 0.027, 0.028]), 7, 0);
        s.tube(BODY, trim, &side(&[[0.223, 0.54, 0.1], [0.187, 0.487, 0.15], [0.119, 0.419, 0.191], [0.006, 0.351, 0.188]]), Girth::Along(&[0.01, 0.014, 0.014, 0.011]), 7, 0);
        s.tube(BODY, main, &side(&[[0.166, 0.415, 0.161], [0.122, 0.379, 0.164], [0.008, 0.31, 0.158]]), Girth::Along(&[0.013, 0.019, 0.021]), 7, 0);
        s.tube(BODY, trim, &side(&[[0.142, 0.272, 0.102], [0.089, 0.191, 0.114], [0.026, 0.147, 0.129]]), Girth::Along(&[0.011, 0.009, 0.004]), 7, 0);
        s.tube(BODY, main, &side(&[[0.135, 0.213, 0.098], [0.083, 0.136, 0.114], [0.014, 0.098, 0.129]]), Girth::Along(&[0.016, 0.011, 0.004]), 7, 0);
        s.tube(BODY, main, &side(&[[0.104, 0.586, -0.089], [0.18, 0.47, -0.138], [0.12, 0.31, -0.123], [0.015, 0.215, -0.137]]), Girth::Along(&[0.015, 0.025, 0.031, 0.02]), 7, 0);
        // Upper arm.
        s.shell(up, if bare { skin } else { dark }, &[
            &[-0.414, 0.021, 0.028], &[-0.376, 0.071, 0.073], &[-0.302, 0.077, 0.083], &[-0.208, 0.095, 0.108, 0.008], &[-0.132, 0.096, 0.098],
            &[-0.07, 0.1, 0.103], &[0.01, 0.11, 0.11], &[0.07, 0.079, 0.085], &[0.099, 0.008, 0.008],
        ], 14);
        s.ball(up, dark, [0.0; 3], [0.122, 0.115, 0.13], 0.0, 12);
        s.band(up, main, -0.083, -0.049, 0.113, 0.127, 0.0);
        s.band(up, trim, -0.055, -0.039, 0.119, 0.13, 0.0);
        if is(&[0, 1, 6, 10, 12, 13]) {
            s.ball(up, main, [0.0, 0.035, 0.0], [0.14, 0.098, 0.145], 0.0, 12);
            s.ball(up, trim, [d * 0.016, 0.06, 0.0], [0.129, 0.079, 0.148], 0.0, 12);
            s.ball(up, dark, [d * 0.025, 0.083, 0.0], [0.12, 0.063, 0.135], 0.0, 12);
            if is(&[0, 10, 12]) {
                for (x, z) in [(0.018, 0.069), (0.076, 0.0), (0.02, -0.067)] {
                    s.tube(up, trim, &side(&[[x, 0.111, z], [x + 0.033, 0.156, z * 1.17], [x + 0.085, 0.211, z * 1.35]]), Girth::Along(&[0.039, 0.026, 0.001]), 7, 0);
                }
            } else {
                for z in [-0.062, 0.0, 0.062] {
                    s.stud(up, trim, [d * 0.114, 0.102, z], 0.019);
                }
            }
        }
        s.band(up, main, -0.246, -0.204, 0.099, 0.114, 0.005);
        s.band(up, trim, -0.237, -0.228, 0.103, 0.117, 0.005);
        // Forearm and glove.
        s.ball(lo, dark, [0.0, 0.003, 0.0], [0.092, 0.093, 0.099], 0.0, 12);
        s.shell(lo, dark, &[&[-0.362, 0.052, 0.05], &[-0.279, 0.063, 0.067], &[-0.151, 0.082, 0.09], &[-0.074, 0.096, 0.098], &[0.018, 0.078, 0.079]], 14);
        s.band(lo, main, -0.275, -0.2, 0.078, 0.086, 0.0);
        s.band(lo, trim, -0.271, -0.252, 0.081, 0.091, 0.0);
        s.band(lo, trim, -0.224, -0.207, 0.081, 0.09, 0.0);
        s.ball(lo, main, [d * 0.059, -0.123, 0.018], [0.047, 0.125, 0.085], d * -0.08, 12);
        s.gem(lo, trim, [0.0, -0.128, 0.097], 0.032, 0.047);
        s.ball(fist, dark, [0.0, -0.068, 0.008], [0.086, 0.105, 0.092], 0.0, 12);
        s.ball(fist, main, [d * 0.032, -0.075, 0.003], [0.072, 0.089, 0.094], 0.0, 12);
        for j in 0..4 {
            s.ball(fist, main, [d * 0.006, -0.128, 0.057 - j as f64 * 0.037], [0.071, 0.045, 0.03], 0.0, 8);
        }
        s.ball(fist, dark, [-d * 0.059, -0.061, 0.069], [0.044, 0.077, 0.044], -d * 0.5, 10);
        s.band(fist, trim, -0.025, 0.012, 0.083, 0.086, 0.0);
        // Thigh.
        s.shell(leg, if is(&[5, 8, 11]) { main } else { dark }, &[
            &[-0.509, 0.065, 0.067], &[-0.446, 0.094, 0.096], &[-0.345, 0.105, 0.12], &[-0.259, 0.125, 0.144], &[-0.16, 0.14, 0.157],
            &[-0.041, 0.144, 0.16, -0.01], &[0.044, 0.119, 0.139, -0.014], &[0.081, 0.044, 0.055],
        ], 14);
        s.tube(leg, main, &side(&[[0.122, 0.0, 0.036], [0.134, -0.134, 0.035], [0.11, -0.249, 0.061], [0.083, -0.37, 0.039]]), Girth::Along(&[0.035, 0.036, 0.025, 0.018]), 7, 0);
        s.tube(leg, trim, &side(&[[0.101, -0.043, 0.102], [0.104, -0.148, 0.108], [0.075, -0.237, 0.115], [0.024, -0.34, 0.123]]), Girth::Along(&[0.01, 0.012, 0.012, 0.006]), 7, 0);
        s.band(leg, main, -0.214, -0.161, 0.146, 0.161, -0.003);
        s.band(leg, trim, -0.19, -0.177, 0.15, 0.165, -0.003);
        // Boot.
        s.shell(shin, main, &[
            &[-0.484, 0.07, 0.071], &[-0.409, 0.079, 0.097], &[-0.28, 0.082, 0.094, -0.008], &[-0.171, 0.105, 0.125, -0.012],
            &[-0.096, 0.101, 0.108, -0.009], &[0.028, 0.091, 0.092], &[0.057, 0.046, 0.048],
        ], 14);
        s.band(shin, dark, -0.102, -0.032, 0.11, 0.116, 0.0);
        s.ball(shin, dark, [0.0, 0.005, 0.073], [0.119, 0.124, 0.075], 0.0, 12);
        s.ball(shin, main, [0.0, 0.014, 0.11], [0.101, 0.097, 0.052], 0.0, 12);
        s.gem(shin, trim, [0.0, 0.022, 0.16], 0.043, 0.062);
        s.band(shin, trim, -0.126, -0.102, 0.106, 0.125, -0.004);
        s.tube(shin, dark, &[[0.0, -0.118, 0.105], [0.0, -0.247, 0.087], [0.0, -0.398, 0.08]], Girth::Along(&[0.051, 0.04, 0.036]), 9, 0);
        for j in 0..5 {
            let (y, z) = (-0.156 - j as f64 * 0.045, 0.132 - j as f64 * 0.005);
            s.tube(shin, trim, &[[-0.037, y, z - 0.024], [0.0, y - 0.013, z + 0.004], [0.037, y, z - 0.024]], Girth::Even(0.007), 5, 0);
        }
        s.ball(foot, dark, [0.0, -0.048, 0.044], [0.101, 0.06, 0.188], 0.0, 12);
        s.ball(foot, main, [0.0, -0.018, 0.065], [0.096, 0.075, 0.164], 0.0, 12);
        s.ball(foot, dark, [0.0, -0.005, 0.0], [0.095, 0.102, 0.1], 0.0, 12);
        s.ball(foot, trim, [0.0, -0.035, 0.166], [0.084, 0.05, 0.067], 0.0, 12);
        s.band(foot, dark, -0.105, -0.077, 0.101, 0.183, 0.055);
        s.band(foot, trim, -0.086, -0.071, 0.103, 0.181, 0.055);
    }
    s.gem(BODY, trim, [0.0, 0.452, 0.206], 0.067, 0.089);
    s.gem(BODY, main, [0.0, 0.454, 0.236], 0.031, 0.05);
    face(&mut s, id, ink, white, lips, iris);
    hairstyle(&mut s, id);
    if id == 3 {
        s.ball(HEAD, main, [0.0, 0.408, 0.0], [0.368, 0.033, 0.316], 0.105, 22);
        s.shell(HEAD, main, &[&[0.399, 0.227, 0.22], &[0.539, 0.196, 0.187], &[0.584, 0.148, 0.148], &[0.588, 0.001, 0.001]], 18);
        s.band(HEAD, dark, 0.428, 0.475, 0.224, 0.219, 0.0);
        s.gem(HEAD, trim, [0.0, 0.458, 0.22], 0.046, 0.044);
    }
    if id == 6 {
        for d in [-1.0, 1.0] {
            s.braid(&[[d * 0.062, 0.447, 0.102], [d * 0.165, 0.328, 0.129], [d * 0.193, 0.135, 0.082], [d * 0.183, 0.012, 0.163], [d * 0.186, -0.144, 0.2]], hair, 0.052);
            for j in 0..6 {
                let f = j as f64;
                let fur = if j % 2 == 1 { 0xa78b70 } else { 0xd0b897 };
                s.tube(BODY, fur, &[[d * 0.179, 0.549, -0.089 + f * 0.038], [d * 0.299, 0.644, -0.093 + f * 0.04], [d * 0.422, 0.578, -0.1 + f * 0.047], [d * 0.498, 0.47 + f * 0.018, -0.117 + f * 0.046]], Girth::Along(&[0.049, 0.061, 0.057, 0.002]), 7, 0);
            }
        }
    }
    if id == 9 {
        for j in 0..6 {
            let a = j as f64 * PI / 3.0;
            s.ball(HEAD, white, [0.187 + a.sin() * 0.047, 0.336 + a.cos() * 0.047, 0.087], [0.038, 0.045, 0.037], 0.0, 12);
        }
        s.stud(HEAD, trim, [0.19, 0.336, 0.122], 0.034);
    }
    if is(&[8, 10]) {
        s.band(HEAD, trim, 0.352, 0.38, 0.183, 0.192, 0.0);
        for j in -2..=2 {
            let a = j as f64 * 0.43;
            s.gem(HEAD, trim, [0.183 * a.sin(), 0.389, 0.192 * a.cos()], 0.049, 0.114 - (j as f64).abs() * 0.025);
        }
        s.gem(HEAD, main, [0.0, 0.391, 0.216], 0.028, 0.056);
    }
    if is(&[0, 4, 8, 10]) {
        for d in [-1.0, 1.0] {
            s.tube(BODY, main, &[[d * 0.107, 0.584, -0.097], [d * 0.181, 0.668, -0.137], [d * 0.221, 0.742, -0.147]], Girth::Along(&[0.088, 0.064, 0.003]), 7, 0);
            s.tube(BODY, trim, &[[d * 0.137, 0.602, -0.021], [d * 0.192, 0.676, -0.075], [d * 0.221, 0.742, -0.147]], Girth::Along(&[0.009, 0.009, 0.003]), 7, 0);
        }
    }
    assemble(s.bins)
}

fn face(s: &mut Sculptor, id: usize, ink: u32, white: u32, lips: u32, iris: u32) {
    let [skin, _, _, dark, main, trim, _] = s.own;
    let is = |list: &[usize]| list.contains(&id);
    let masked = is(&[7, 13]);
    let rows: Vec<&[f64]> = FACE.iter().map(|r| r.as_slice()).collect();
    s.shell(HEAD, if masked { dark } else { skin }, &rows, 34);
    if masked {
        s.panel(skin, &[[0.0, 0.016], [-0.081, 0.05], [-0.088, 0.108], [0.0, 0.143], [0.088, 0.108], [0.081, 0.05]], 0.012, 1.0);
        s.panel(trim, &[[0.0, 0.445], [-0.026, 0.39], [-0.017, 0.264], [0.0, 0.141], [0.017, 0.264], [0.026, 0.39]], 0.012, 1.0);
        s.gem(HEAD, trim, [0.0, 0.357, 0.182], 0.038, 0.056);
        s.gem(HEAD, main, [0.0, 0.36, 0.2], 0.02, 0.028);
    }
    for d in [-1.0, 1.0] {
        if !masked {
            s.ball(HEAD, skin, [d * 0.171, 0.193, -0.015], [0.038, 0.063, 0.041], d * -0.24, 12);
            s.stud(HEAD, trim, [d * 0.186, 0.165, 0.014], 0.016);
            if is(&[0, 2, 5, 8, 14]) {
                let hoop: Vec<P3> = (0..=14).map(|j| TAU * j as f64 / 14.0).map(|a| [d * (0.193 + 0.027 * a.sin()), 0.109 + 0.052 * a.cos(), 0.038 + 0.022 * a.sin()]).collect();
                s.tube(HEAD, trim, &hoop, Girth::Even(0.0065), 5, 16);
            }
        } else {
            s.panel(main, &[[0.005, 0.31], [0.134, 0.387], [0.172, 0.316], [0.159, 0.163], [0.096, 0.073], [0.017, 0.148]], 0.011, d);
            s.panel(trim, &[[0.01, 0.275], [0.145, 0.35], [0.163, 0.285], [0.115, 0.215], [0.027, 0.182]], 0.015, d);
            s.panel(dark, &[[0.016, 0.252], [0.142, 0.31], [0.14, 0.227], [0.093, 0.194], [0.028, 0.195]], 0.018, d);
            s.panel(trim, &[[0.047, 0.176], [0.157, 0.22], [0.147, 0.166], [0.081, 0.119], [0.128, 0.173]], 0.019, d);
            for j in 0..3 {
                let f = j as f64;
                s.tube(HEAD, if id == 13 { white } else { trim }, &[[d * 0.134, 0.216 + f * 0.039, 0.115], [d * 0.195, 0.235 + f * 0.047, 0.069], [d * (0.212 + f * 0.013), 0.28 + f * 0.052, 0.018]], Girth::Along(&[0.009, 0.028, 0.001]), 8, 0);
            }
        }
        let q = if masked { 0.021 } else { 0.003 };
        s.panel(ink, &[[0.02, 0.228], [0.05, 0.249], [0.095, 0.268], [0.125, 0.265], [0.154, 0.286], [0.128, 0.244], [0.099, 0.208], [0.057, 0.205]], q + 0.003, d);
        s.panel(white, &[[0.029, 0.226], [0.059, 0.239], [0.11, 0.248], [0.126, 0.245], [0.098, 0.215], [0.055, 0.211]], q + 0.006, d);
        s.spot(iris, d * 0.077, 0.229, 0.021, 0.018, q + 0.009);
        s.spot(ink, d * 0.077, 0.23, 0.014, 0.016, q + 0.012);
        s.spot(white, d * 0.07, 0.236, 0.005, 0.005, q + 0.015);
        s.panel(ink, &[[0.014, 0.265], [0.095, 0.308], [0.127, 0.304], [0.153, 0.278], [0.114, 0.286], [0.036, 0.251]], q + 0.008, d);
        if id == 0 {
            s.panel(main, &[[0.068, 0.136], [0.111, 0.192], [0.136, 0.199], [0.085, 0.145]], 0.006, d);
            s.panel(main, &[[0.089, 0.127], [0.143, 0.188], [0.149, 0.167]], 0.007, d);
        }
        if is(&[1, 6, 11]) && d > 0.0 {
            s.panel(if id == 6 { ink } else { 0x1371ff }, &[[0.144, 0.199], [0.087, 0.17], [0.106, 0.159], [0.058, 0.081], [0.133, 0.159], [0.112, 0.165], [0.15, 0.182]], 0.008, d);
        }
        if id == 5 {
            let star: Vec<[f64; 2]> = (0..10).map(|j| (if j % 2 == 1 { 0.04 } else { 0.079 }, j as f64 * PI / 5.0)).map(|(w, a)| [0.082 + w * a.sin(), 0.229 + w * a.cos()]).collect();
            s.panel(trim, &star, 0.027, d);
            let inner: Vec<[f64; 2]> = star.iter().map(|[x, y]| [0.082 + (x - 0.082) * 0.78, 0.229 + (y - 0.229) * 0.78]).collect();
            s.panel(0xba1230, &inner, 0.034, d);
        }
    }
    if !masked {
        let nose = tint(skin, 0.84);
        s.add(HEAD, nose, &[[-0.029, 0.155, 0.173], [0.0, 0.27, 0.187], [0.0, 0.153, 0.219], [0.029, 0.155, 0.173], [0.0, 0.138, 0.176]], &[0, 2, 1, 1, 2, 3, 0, 4, 2, 2, 4, 3]);
        s.ball(HEAD, skin, [0.0, 0.158, 0.196], [0.021, 0.017, 0.023], 0.0, 12);
    }
    let mouth = if masked { 0.016 } else { 0.006 };
    let grin = is(&[0, 2, 3, 9, 11, 14]);
    s.panel(lips, &[[-0.065, 0.111], [-0.017, 0.114], [0.0, 0.108], [0.02, 0.115], [0.068, if grin { 0.13 } else { 0.108 }], [0.019, 0.076], [-0.019, 0.076]], mouth, 1.0);
    s.panel(ink, &[[-0.059, 0.106], [0.0, 0.104], [0.062, if grin { 0.122 } else { 0.103 }], [0.018, 0.092], [-0.028, 0.092]], mouth + 0.003, 1.0);
    if grin {
        s.panel(white, &[[-0.049, 0.103], [0.004, 0.101], [0.052, 0.117], [0.017, 0.099], [0.0, 0.096]], mouth + 0.006, 1.0);
    } else {
        s.panel(0xe96173, &[[-0.024, 0.086], [0.02, 0.089], [0.014, 0.081], [-0.01, 0.079]], mouth + 0.004, 1.0);
    }
}

fn hairstyle(s: &mut Sculptor, id: usize) {
    let [_, hair, glint, dark, main, trim, _] = s.own;
    let is = |list: &[usize]| list.contains(&id);
    let masked = is(&[7, 13]);
    s.lattice(HEAD, if masked { dark } else { hair }, 26, 9, |j, a| {
        let h = ((a.cos() + 1.0) * 0.5).min(1.0);
        let begin = -0.94 + 1.57 * h.powf(2.8);
        let v = begin + (PI / 2.0 - begin) * j as f64 / 8.0;
        let w = v.cos();
        [0.205 * a.sin() * w, 0.252 + 0.259 * v.sin(), -0.023 + 0.215 * a.cos() * w]
    });
    match id {
        // Cropped spikes.
        11 => {
            for k in 0..10 {
                let a = k as f64 * 2.4;
                let (x, z) = (0.14 * a.cos(), 0.105 * a.sin());
                s.tube(HEAD, if k % 2 == 1 { hair } else { glint }, &[[x * 0.8, 0.413, z], [x, 0.496 - 0.022 * (x * 7.0).abs(), z + 0.024], [x - 0.048, 0.512, z + 0.053]], Girth::Along(&[0.04, 0.032, 0.001]), 7, 0);
            }
        }
        // Big curls.
        5 => {
            s.ball(HEAD, hair, [0.0, 0.321, -0.22], [0.377, 0.342, 0.29], 0.0, 12);
            for j in 0..23 {
                let a = TAU * j as f64 / 23.0;
                s.ball(HEAD, if j % 4 == 0 { tint(hair, 1.6) } else { hair }, [0.317 * a.cos(), 0.319 + 0.276 * a.sin(), -0.14 + (a * 4.0).sin() * 0.045], [0.094, 0.106, 0.114], 0.0, 9);
            }
        }
        // Mohawk swept to one side.
        12 => {
            for j in 0..8 {
                let f = j as f64;
                let z = -0.203 + f * 0.053;
                s.lock(&[[0.0, 0.36, z], [0.014, 0.5, z], [-0.071, 0.564, z + 0.049], [-0.204, 0.55 - f * 0.011, z + 0.093], [-0.289, 0.463 - f * 0.015, z + 0.093]], &[0.053, 0.071, 0.06, 0.041, 0.001], hair, (j % 2 == 1).then_some(glint));
            }
        }
        // Buns with ribbons.
        15 => {
            for d in [-1.0, 1.0] {
                s.ball(HEAD, hair, [d * 0.182, 0.432, -0.099], [0.129, 0.128, 0.125], 0.0, 12);
                s.ball(HEAD, main, [d * 0.18, 0.432, -0.002], [0.072, 0.077, 0.045], 0.0, 12);
                s.stud(HEAD, trim, [d * 0.18, 0.432, 0.037], 0.033);
                for k in 0..2 {
                    let f = k as f64;
                    s.tube(HEAD, main, &[[d * 0.201, 0.428, -0.078], [d * 0.24, 0.262, -0.15], [d * (0.3 + f * 0.06), 0.072, -0.202], [d * (0.33 + f * 0.08), -0.12, -0.36]], Girth::Along(&[0.02, 0.021, 0.017, 0.003]), 7, 0);
                }
            }
        }
        // Long braids tied high.
        1 | 14 => {
            for j in -4i32..=4 {
                let x = j as f64 * 0.041;
                let a = (j as f64).abs() / 4.0;
                s.tube(HEAD, if j % 2 != 0 { hair } else { glint }, &[[x, 0.375 - a * 0.116, 0.158 - a * 0.108], [x, 0.473 - a * 0.089, 0.072], [x * 0.69, 0.495 - a * 0.039, -0.072], [x * 0.45, 0.426, -0.176]], Girth::Along(&[0.012, 0.027, 0.029, 0.016]), 7, 0);
            }
            s.ball(HEAD, trim, [0.0, 0.446, -0.169], [0.126, 0.105, 0.091], 0.0, 12);
            for j in -4i32..=4 {
                let k = j as f64 * 0.052;
                let trail = [[0.0, 0.472, -0.193], [k * 0.7, 0.57 - k.abs() * 0.46, -0.326], [k, 0.372, -0.433 + j as f64 * 0.009], [k * 1.18, 0.08, -0.458], [k * 1.26, -0.12 + (k * 0.45).abs(), -0.523]];
                let light = if id == 1 { j % 3 == 0 } else { j % 2 == 0 };
                let c = if light { glint } else { hair };
                if j % 2 == 0 {
                    s.braid(&trail, c, 0.044);
                } else {
                    s.lock(&trail, &[0.039, 0.049, 0.044, 0.034, 0.003], c, None);
                }
            }
        }
        // Loose hair, short to long.
        _ => {
            let short = id == 2;
            let long = is(&[0, 7, 9, 10, 13]);
            for k in -4i32..=4 {
                let f = k as f64;
                let (x, u) = (f * 0.058, f.abs() / 4.0);
                let y = if short { 0.081 } else if long { -0.26 } else { -0.17 };
                s.lock(&[
                    [x * 0.28, 0.44, -0.07], [x * 0.85, 0.408, -0.167 + u * 0.11], [x, 0.216, -0.2 + u * 0.16], [x * 1.28, 0.035 + u * 0.078, -0.26 + u * 0.18],
                    [x * 1.34 + 0.042 * f.sin(), y + 0.087, -0.36 + u * 0.14], [x * 1.53, y + 0.037 * (f * 2.0).sin(), -0.402 + u * 0.21],
                ], &[0.068, 0.09, 0.074, 0.085, 0.042, 0.002], if k % 3 != 0 { tint(hair, 0.88) } else { hair }, (k % 2 != 0).then_some(glint));
            }
            if !masked {
                for d in [-1.0, 1.0] {
                    s.lock(&[[0.024 * d, 0.446, 0.055], [d * 0.12, 0.414, 0.137], [d * 0.178, 0.323, 0.116], [d * 0.184, 0.21, 0.064], [d * 0.206, 0.093, 0.082]], &[0.055, 0.061, 0.042, 0.026, 0.001], hair, Some(glint));
                }
                if is(&[0, 2, 4, 10]) {
                    s.lock(&[[0.117, 0.402, 0.104], [0.054, 0.46, 0.151], [-0.064, 0.422, 0.192], [-0.175, if short { 0.286 } else { 0.352 }, 0.162], [-0.237, if short { 0.135 } else { 0.273 }, 0.15]], &[0.059, 0.082, 0.071, 0.05, 0.002], hair, Some(glint));
                    s.lock(&[[0.087, 0.434, 0.055], [-0.064, 0.505, 0.072], [-0.219, 0.453, 0.104], [-0.291, 0.361, 0.113]], &[0.044, 0.071, 0.052, 0.001], hair, Some(glint));
                }
            }
        }
    }
}

/// Smooth normals per joint, then one vertex list with the belt at the end.
fn assemble(bins: Vec<Bin>) -> BodyMesh {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for (joint, b) in bins.into_iter().enumerate() {
        let mut normals = vec![[0.0; 3]; b.p.len()];
        for t in b.f.chunks_exact(3) {
            let [i, j, k] = [t[0] as usize, t[1] as usize, t[2] as usize];
            let n = cross(add3(b.p[k], b.p[j], -1.0), add3(b.p[i], b.p[j], -1.0));
            for v in [i, j, k] {
                normals[v] = add3(normals[v], n, 1.0);
            }
        }
        let start = vertices.len() as u32;
        for ((p, n), color) in b.p.iter().zip(normals).zip(b.c) {
            vertices.push(BodyVertex { pos: p.map(|v| v as f32), normal: unit(n).map(|v| v as f32), color, joint: joint as u32 });
        }
        indices.extend(b.f.iter().map(|f| start + f));
    }
    let belt_start = indices.len() as u32;
    let mut part = |color: u32, at: [f64; 3], size: [f64; 3]| {
        const RINGS: usize = 12;
        const AROUND: usize = 22;
        let start = vertices.len() as u32;
        for j in 0..=RINGS {
            let v = PI * j as f64 / RINGS as f64;
            for k in 0..=AROUND {
                let u = TAU * k as f64 / AROUND as f64;
                let n = [-u.cos() * v.sin(), v.cos(), u.sin() * v.sin()];
                let pos = [0, 1, 2].map(|i| (at[i] + n[i] * size[i]) as f32);
                let normal = unit([0, 1, 2].map(|i| n[i] / size[i])).map(|x| x as f32);
                vertices.push(BodyVertex { pos, normal, color: linear(color), joint: HIPS as u32 });
            }
        }
        for j in 0..RINGS as u32 {
            for k in 0..AROUND as u32 {
                let w = AROUND as u32 + 1;
                let (a, b, c, d) = (start + j * w + k + 1, start + j * w + k, start + (j + 1) * w + k, start + (j + 1) * w + k + 1);
                indices.extend([a, b, d, b, c, d]);
            }
        }
    };
    part(0x161126, [0.0, 0.10, 0.0], [0.291, 0.138, 0.204]);
    part(0xffbd0e, [0.0, 0.11, 0.196], [0.155, 0.151, 0.053]);
    part(0x642e08, [0.0, 0.11, 0.236], [0.115, 0.111, 0.021]);
    part(0xffe46a, [0.0, 0.11, 0.256], [0.101, 0.099, 0.021]);
    part(0xe31025, [0.0, 0.11, 0.277], [0.038, 0.055, 0.014]);
    for d in [-1.0, 1.0] {
        part(0xffdc4b, [0.186 * d, 0.096, 0.14], [0.062, 0.082, 0.03]);
    }
    BodyMesh { vertices, indices, belt_start }
}
