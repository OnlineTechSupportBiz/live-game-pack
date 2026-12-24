// Ring Royale: a small 2D canvas on top of triangles. It keeps a transform, an opacity and a stack
// of convex clip shapes, and turns everything into one vertex list for the GPU.
// Lettering uses distance fields, so outlined words stay sharp at any size and angle.
use std::collections::HashMap;
use std::f32::consts::TAU;
use ttf_parser::{Face, GlyphId, OutlineBuilder};

pub type P2 = [f32; 2];
/// Red, green, blue and opacity from 0 to 1, in screen (gamma) space.
pub type Rgba = [f32; 4];

pub const fn rgb(hex: u32) -> Rgba {
    [((hex >> 16) & 255) as f32 / 255.0, ((hex >> 8) & 255) as f32 / 255.0, (hex & 255) as f32 / 255.0, 1.0]
}
pub const fn rgba(hex: u32, a: f32) -> Rgba {
    let c = rgb(hex);
    [c[0], c[1], c[2], a]
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vtx {
    pub pos: P2,
    /// Drawing order. The depth test uses it so overlapping pieces of one shape never blend twice.
    pub z: f32,
    /// 0 flat, 1 picture, 2 lettering.
    pub kind: f32,
    pub uv: P2,
    pub color: [u8; 4],
    /// Lettering only: where the edge sits in the distance field, and how many pixels the field spans.
    pub edge: f32,
    pub range: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tex {
    /// Flat shapes and lettering work with whatever picture is bound.
    Any,
    Arena,
    Icons,
    Portrait(usize),
    Photo(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct Batch {
    pub tex: Tex,
    /// Light beams brighten what is behind them.
    pub glow: bool,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Copy)]
struct Mat3 {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
    e: f32,
    f: f32,
}

impl Mat3 {
    const ID: Mat3 = Mat3 { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
    fn at(&self, [x, y]: P2) -> P2 {
        [self.a * x + self.c * y + self.e, self.b * x + self.d * y + self.f]
    }
    fn then(&self, n: Mat3) -> Mat3 {
        Mat3 {
            a: self.a * n.a + self.c * n.b,
            b: self.b * n.a + self.d * n.b,
            c: self.a * n.c + self.c * n.d,
            d: self.b * n.c + self.d * n.d,
            e: self.a * n.e + self.c * n.f + self.e,
            f: self.b * n.e + self.d * n.f + self.f,
        }
    }
    fn scale(&self) -> f32 {
        (self.a * self.d - self.b * self.c).abs().sqrt()
    }
}

#[derive(Clone)]
struct State {
    m: Mat3,
    alpha: f32,
    /// Half planes that everything drawn has to be inside of: nx * x + ny * y >= d.
    clip: Vec<[f32; 3]>,
}

/// Fill for a shape: one color, or colors along a line.
#[derive(Clone, Copy)]
pub enum Paint<'a> {
    Flat(Rgba),
    /// Evenly spaced colors between two points.
    Ramp(P2, P2, &'a [Rgba]),
    /// Colors at chosen places between two points, from 0 to 1.
    Stops(P2, P2, &'a [(f32, Rgba)]),
}

impl From<Rgba> for Paint<'_> {
    fn from(c: Rgba) -> Self {
        Paint::Flat(c)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Font {
    /// Slanted display lettering.
    Attack,
    /// Narrow upright lettering for names and numbers.
    Bold,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Options for one line of lettering. `edge` is the outline width as a share of the size.
#[derive(Clone, Copy)]
pub struct Say {
    pub size: f32,
    pub font: Font,
    pub fill: Rgba,
    pub ink: Rgba,
    pub edge: f32,
    pub drop: f32,
    pub align: Align,
    /// Longest width allowed. Longer lines shrink to fit. Zero means no limit.
    pub max: f32,
}

pub const INK: Rgba = rgb(0x0b0716);
pub const GOLD: Rgba = rgb(0xffd92e);
pub const WHITE: Rgba = rgb(0xffffff);
/// Default lettering: slanted, white, dark outline, centered.
pub const LOUD: Say = Say { size: 60.0, font: Font::Attack, fill: WHITE, ink: INK, edge: 0.16, drop: 0.0, align: Align::Center, max: 0.0 };
/// Default for names and numbers.
pub const PLAIN: Say = Say { font: Font::Bold, edge: 0.0, ..LOUD };

// ---- lettering -----------------------------------------------------------------------------------

const EM: f32 = 80.0;
const SPREAD: f32 = 12.0;
pub const ATLAS: usize = 2048;

#[derive(Clone, Copy)]
struct Glyph {
    /// Corners in ems relative to the pen, y up. Empty glyphs have no box.
    quad: Option<([f32; 4], [f32; 4])>,
}

struct Typeface {
    face: Face<'static>,
    glyphs: HashMap<char, Option<Glyph>>,
    pairs: HashMap<(GlyphId, GlyphId), f32>,
}

/// Every letter used so far, drawn once into a shared picture.
pub struct Lettering {
    faces: [Typeface; 3],
    pub pixels: Vec<u8>,
    pub dirty: bool,
    pen: [usize; 3],
}

#[derive(Default)]
struct Outline {
    lines: Vec<[f32; 4]>,
    start: P2,
    at: P2,
    k: f32,
}

impl Outline {
    fn line(&mut self, to: P2) {
        if to != self.at {
            self.lines.push([self.at[0], self.at[1], to[0], to[1]]);
        }
        self.at = to;
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = [x * self.k, y * self.k];
        self.at = self.start;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.line([x * self.k, y * self.k]);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (p, q, r) = (self.at, [x1 * self.k, y1 * self.k], [x * self.k, y * self.k]);
        for i in 1..=6 {
            let t = i as f32 / 6.0;
            let u = 1.0 - t;
            self.line([0, 1].map(|c| u * u * p[c] + 2.0 * u * t * q[c] + t * t * r[c]));
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (p, q, r, s) = (self.at, [x1 * self.k, y1 * self.k], [x2 * self.k, y2 * self.k], [x * self.k, y * self.k]);
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            self.line([0, 1].map(|c| u * u * u * p[c] + 3.0 * u * u * t * q[c] + 3.0 * u * t * t * r[c] + t * t * t * s[c]));
        }
    }
    fn close(&mut self) {
        self.line(self.start);
    }
}

impl Typeface {
    fn new(data: &'static [u8]) -> Self {
        Self { face: Face::parse(data, 0).expect("bundled font"), glyphs: HashMap::new(), pairs: HashMap::new() }
    }

    /// Kerning between two letters, in ems.
    fn pair(&mut self, a: GlyphId, b: GlyphId) -> f32 {
        if let Some(k) = self.pairs.get(&(a, b)) {
            return *k;
        }
        let k = kerning(&self.face, a, b) as f32 / self.face.units_per_em() as f32;
        self.pairs.insert((a, b), k);
        k
    }
}

fn kerning(face: &Face, a: GlyphId, b: GlyphId) -> i16 {
    use ttf_parser::gpos::{PairAdjustment, PositioningSubtable};
    let Some(gpos) = face.tables().gpos else { return 0 };
    let kern = ttf_parser::Tag::from_bytes(b"kern");
    let mut lookups: Vec<u16> = gpos.features.into_iter().filter(|f| f.tag == kern).flat_map(|f| f.lookup_indices).collect();
    lookups.sort_unstable();
    lookups.dedup();
    for i in lookups {
        let Some(lookup) = gpos.lookups.get(i) else { continue };
        for table in lookup.subtables.into_iter::<PositioningSubtable>() {
            let PositioningSubtable::Pair(pair) = table else { continue };
            let Some(at) = pair.coverage().get(a) else { continue };
            let found = match pair {
                PairAdjustment::Format1 { sets, .. } => sets.get(at).and_then(|s| s.get(b)).map(|(x, _)| x.x_advance),
                PairAdjustment::Format2 { classes, matrix, .. } => {
                    let value = matrix.get((classes.0.get(a), classes.1.get(b))).map(|(x, _)| x.x_advance);
                    value.filter(|v| *v != 0)
                }
            };
            if let Some(v) = found {
                return v;
            }
        }
    }
    0
}

impl Lettering {
    pub fn new() -> Self {
        let mut l = Self {
            faces: [
                Typeface::new(include_bytes!("../../assets/ring/fonts/barlow-condensed-bold-italic.ttf")),
                Typeface::new(include_bytes!("../../assets/ring/fonts/oswald-bold.ttf")),
                // Covers most other scripts viewers use in their names.
                Typeface::new(include_bytes!("../../assets/fonts/dejavu-sans-bold.ttf")),
            ],
            pixels: vec![0; ATLAS * ATLAS],
            dirty: true,
            pen: [0; 3],
        };
        for c in ' '..='~' {
            l.glyph(1, c);
            if !c.is_ascii_lowercase() {
                l.glyph(0, c);
            }
        }
        l.glyph(0, '·');
        l.glyph(1, '·');
        l
    }

    fn glyph(&mut self, face: usize, c: char) -> Option<Glyph> {
        if let Some(g) = self.faces[face].glyphs.get(&c) {
            return *g;
        }
        let made = self.trace(face, c);
        self.faces[face].glyphs.insert(c, made);
        made
    }

    /// Draws one letter as a distance field: 128 on its outline, brighter inside, darker outside.
    fn trace(&mut self, face: usize, c: char) -> Option<Glyph> {
        let f = &self.faces[face].face;
        let id = f.glyph_index(c)?;
        let k = EM / f.units_per_em() as f32;
        let mut o = Outline { k, ..Default::default() };
        let Some(_) = f.outline_glyph(id, &mut o).filter(|_| !o.lines.is_empty()) else { return Some(Glyph { quad: None }) };
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for l in &o.lines {
            x0 = x0.min(l[0].min(l[2]));
            x1 = x1.max(l[0].max(l[2]));
            y0 = y0.min(l[1].min(l[3]));
            y1 = y1.max(l[1].max(l[3]));
        }
        let (x0, y0) = ((x0 - SPREAD).floor() - 1.0, (y0 - SPREAD).floor() - 1.0);
        let (w, h) = (((x1 + SPREAD).ceil() + 1.0 - x0) as usize, ((y1 + SPREAD).ceil() + 1.0 - y0) as usize);
        let [mut px, mut py, mut row] = self.pen;
        if px + w + 2 > ATLAS {
            px = 0;
            py += row + 2;
            row = 0;
        }
        if py + h + 2 > ATLAS {
            // Full: start over. Letters still in use are drawn again as they come up.
            for t in &mut self.faces {
                t.glyphs.clear();
            }
            self.pixels.fill(0);
            (px, py, row) = (0, 0, 0);
        }
        for j in 0..h {
            // Rows run top down in the picture and bottom up in the font.
            let y = y0 + (h - 1 - j) as f32 + 0.5;
            for i in 0..w {
                let x = x0 + i as f32 + 0.5;
                let (mut near, mut winding) = (f32::MAX, 0i32);
                for [ax, ay, bx, by] in &o.lines {
                    let (dx, dy, ex, ey) = (bx - ax, by - ay, x - ax, y - ay);
                    let t = ((ex * dx + ey * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                    let (ux, uy) = (ex - dx * t, ey - dy * t);
                    near = near.min(ux * ux + uy * uy);
                    if (*ay <= y) != (*by <= y) {
                        let left = dx * ey - dy * ex;
                        if *by > *ay && left > 0.0 {
                            winding += 1;
                        } else if *by <= *ay && left < 0.0 {
                            winding -= 1;
                        }
                    }
                }
                let d = near.sqrt() * if winding != 0 { 1.0 } else { -1.0 };
                self.pixels[(py + j) * ATLAS + px + i] = ((0.5 + d / (2.0 * SPREAD)) * 255.0).clamp(0.0, 255.0).round() as u8;
            }
        }
        self.pen = [px + w + 2, py, row.max(h)];
        self.dirty = true;
        let a = ATLAS as f32;
        Some(Glyph {
            quad: Some((
                [x0 / EM, y0 / EM, (x0 + w as f32) / EM, (y0 + h as f32) / EM],
                [px as f32 / a, py as f32 / a, (px + w) as f32 / a, (py + h) as f32 / a],
            )),
        })
    }

    /// Lays out a line: each letter's face and pen position in ems, plus the full width.
    fn layout(&mut self, text: &str, font: Font) -> (Vec<(usize, char, f32)>, f32) {
        let own = if font == Font::Attack { 0 } else { 1 };
        let mut pen = 0.0;
        let mut last: Option<(usize, GlyphId)> = None;
        let mut out = Vec::with_capacity(text.len());
        for c in text.chars() {
            let Some((face, id)) = [own, 2].into_iter().find_map(|i| self.faces[i].face.glyph_index(c).map(|g| (i, g))) else { continue };
            if let Some((f, l)) = last {
                if f == face {
                    pen += self.faces[face].pair(l, id);
                }
            }
            out.push((face, c, pen));
            let f = &self.faces[face].face;
            pen += f.glyph_hor_advance(id).unwrap_or(0) as f32 / f.units_per_em() as f32;
            last = Some((face, id));
        }
        (out, pen)
    }

    /// Drops characters the fonts cannot draw, such as emoji, and scripts that run right to left.
    pub fn drawable(&self, text: &str) -> String {
        let backward = |c: char| matches!(c as u32, 0x0590..=0x08ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff);
        let known = |c: char| [1, 2].iter().any(|i| self.faces[*i].face.glyph_index(c).is_some());
        let kept: String = text.chars().filter(|c| *c == ' ' || !c.is_whitespace() && !c.is_control() && !backward(*c) && known(*c)).collect();
        kept.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

// ---- canvas --------------------------------------------------------------------------------------

/// Depth between one shape and the next. A frame has a few thousand shapes at most.
const Z_STEP: f32 = 1.0 / 65536.0;

#[derive(Clone, Copy)]
struct Corner {
    pos: P2,
    uv: P2,
    color: Rgba,
}

pub struct Canvas {
    pub vertices: Vec<Vtx>,
    pub batches: Vec<Batch>,
    /// Number of batches that go behind the wrestlers.
    pub behind: usize,
    pub letters: Lettering,
    /// Screen pixels per stage unit.
    pub density: f32,
    state: State,
    stack: Vec<State>,
    z: f32,
    glow: bool,
    cut: [Vec<Corner>; 2],
}

impl Canvas {
    pub fn new(letters: Lettering) -> Self {
        Self {
            vertices: Vec::new(),
            batches: Vec::new(),
            behind: 0,
            letters,
            density: 1.0,
            state: State { m: Mat3::ID, alpha: 1.0, clip: Vec::new() },
            stack: Vec::new(),
            z: 0.0,
            glow: false,
            cut: [Vec::with_capacity(48), Vec::with_capacity(48)],
        }
    }

    pub fn begin(&mut self, density: f32) {
        self.vertices.clear();
        self.batches.clear();
        self.stack.clear();
        self.state = State { m: Mat3::ID, alpha: 1.0, clip: Vec::new() };
        self.behind = 0;
        self.density = density;
        self.glow = false;
        self.z = 0.0;
    }

    /// Everything drawn from here on goes in front of the wrestlers.
    pub fn wrestlers_here(&mut self) {
        self.behind = self.batches.len();
        self.z = 0.5;
    }

    pub fn save(&mut self) {
        self.stack.push(self.state.clone());
    }
    pub fn restore(&mut self) {
        if let Some(s) = self.stack.pop() {
            self.state = s;
        }
    }
    pub fn translate(&mut self, x: f32, y: f32) {
        self.state.m = self.state.m.then(Mat3 { e: x, f: y, ..Mat3::ID });
    }
    pub fn rotate(&mut self, a: f32) {
        let (s, c) = a.sin_cos();
        self.state.m = self.state.m.then(Mat3 { a: c, b: s, c: -s, d: c, e: 0.0, f: 0.0 });
    }
    pub fn scale(&mut self, x: f32, y: f32) {
        self.state.m = self.state.m.then(Mat3 { a: x, d: y, ..Mat3::ID });
    }
    pub fn fade(&mut self, alpha: f32) {
        self.state.alpha *= alpha.clamp(0.0, 1.0);
    }
    pub fn set_glow(&mut self, on: bool) {
        self.glow = on;
    }

    /// Limits drawing to a convex shape until the matching `restore`.
    pub fn clip(&mut self, shape: &[P2]) {
        let p: Vec<P2> = shape.iter().map(|q| self.state.m.at(*q)).collect();
        let turn: f32 = (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum();
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let (mut nx, mut ny) = (a[1] - b[1], b[0] - a[0]);
            if turn < 0.0 {
                (nx, ny) = (-nx, -ny);
            }
            let l = nx.hypot(ny);
            if l > 1e-6 {
                self.state.clip.push([nx / l, ny / l, (nx * a[0] + ny * a[1]) / l]);
            }
        }
    }
    pub fn clip_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.clip(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]]);
    }

    fn shape_start(&mut self) {
        self.z += Z_STEP;
    }

    fn emit(&mut self, tri: [Corner; 3], tex: Tex, kind: f32, edge: f32, range: f32) {
        let start = self.vertices.len() as u32;
        let z = self.z;
        let vertex = |c: &Corner| Vtx { pos: c.pos, z, kind, uv: c.uv, color: c.color.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8), edge, range };
        if self.state.clip.is_empty() {
            self.vertices.extend(tri.iter().map(vertex));
        } else {
            let [mut poly, mut kept] = std::mem::take(&mut self.cut);
            poly.clear();
            poly.extend_from_slice(&tri);
            for [nx, ny, d] in &self.state.clip {
                let side = |c: &Corner| nx * c.pos[0] + ny * c.pos[1] - d;
                if poly.iter().all(|c| side(c) >= 0.0) {
                    continue;
                }
                kept.clear();
                for i in 0..poly.len() {
                    let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                    let (sa, sb) = (side(&a), side(&b));
                    if sa >= 0.0 {
                        kept.push(a);
                    }
                    if (sa >= 0.0) != (sb >= 0.0) {
                        let t = sa / (sa - sb);
                        let l = |x: f32, y: f32| x + (y - x) * t;
                        kept.push(Corner {
                            pos: [l(a.pos[0], b.pos[0]), l(a.pos[1], b.pos[1])],
                            uv: [l(a.uv[0], b.uv[0]), l(a.uv[1], b.uv[1])],
                            color: std::array::from_fn(|k| l(a.color[k], b.color[k])),
                        });
                    }
                }
                std::mem::swap(&mut poly, &mut kept);
                if poly.len() < 3 {
                    break;
                }
            }
            for i in 1..poly.len().max(2) - 1 {
                self.vertices.extend([poly[0], poly[i], poly[i + 1]].iter().map(vertex));
            }
            self.cut = [poly, kept];
        }
        let end = self.vertices.len() as u32;
        if start == end {
            return;
        }
        let fresh = self.batches.len() == self.behind;
        if let Some(b) = self.batches.last_mut().filter(|b| !fresh && b.glow == self.glow && (b.tex == tex || b.tex == Tex::Any || tex == Tex::Any)) {
            if b.tex == Tex::Any {
                b.tex = tex;
            }
            b.end = end;
        } else {
            self.batches.push(Batch { tex, glow: self.glow, start, end });
        }
    }

    fn triangle(&mut self, t: [P2; 3], paint: Paint) {
        match paint {
            Paint::Flat(c) => {
                let m = self.state.m;
                let color = [c[0], c[1], c[2], c[3] * self.state.alpha];
                self.emit(t.map(|p| Corner { pos: m.at(p), uv: [0.0; 2], color }), Tex::Any, 0.0, 0.0, 0.0);
            }
            Paint::Ramp(a, b, colors) => {
                let last = (colors.len() - 1).max(1) as f32;
                self.shaded(t, a, b, colors.len(), |i| (i as f32 / last, colors[i]));
            }
            Paint::Stops(a, b, stops) => self.shaded(t, a, b, stops.len(), |i| stops[i]),
        }
    }

    /// A triangle with colors along the line from `a` to `b`, cut at every color stop.
    fn shaded(&mut self, t: [P2; 3], a: P2, b: P2, count: usize, stop: impl Fn(usize) -> (f32, Rgba)) {
        let m = self.state.m;
        let alpha = self.state.alpha;
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).max(1e-9);
        let v = t.map(|p| ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l);
        let (lo, hi) = (v[0].min(v[1]).min(v[2]), v[0].max(v[1]).max(v[2]));
        for cut in 0..=count {
            // The stretch between two stops, or the flat color before the first and after the last.
            let (from, c0) = if cut == 0 { (f32::MIN, stop(0).1) } else { stop(cut - 1) };
            let (to, c1) = if cut == count { (f32::MAX, c0) } else { stop(cut) };
            let c0 = if cut == 0 { c1 } else { c0 };
            if to <= lo && lo < hi || from >= hi && lo < hi || to < lo || from > hi {
                continue;
            }
            let mut poly = [([0.0f32; 2], 0.0f32); 6];
            let mut n = 3;
            for i in 0..3 {
                poly[i] = (t[i], v[i]);
            }
            for (limit, sign) in [(from, 1.0f32), (to, -1.0)] {
                let mut kept = [([0.0f32; 2], 0.0f32); 6];
                let mut k = 0;
                for i in 0..n {
                    let (p, q) = (poly[i], poly[(i + 1) % n]);
                    let (sp, sq) = ((p.1 - limit) * sign, (q.1 - limit) * sign);
                    if sp >= 0.0 {
                        kept[k] = p;
                        k += 1;
                    }
                    if (sp >= 0.0) != (sq >= 0.0) {
                        let f = sp / (sp - sq);
                        kept[k] = ([p.0[0] + (q.0[0] - p.0[0]) * f, p.0[1] + (q.0[1] - p.0[1]) * f], limit);
                        k += 1;
                    }
                }
                (poly, n) = (kept, k);
            }
            let color = |x: f32| {
                let k = if to > from && cut > 0 && cut < count { ((x - from) / (to - from)).clamp(0.0, 1.0) } else { 0.0 };
                let c: Rgba = std::array::from_fn(|i| c0[i] + (c1[i] - c0[i]) * k);
                [c[0], c[1], c[2], c[3] * alpha]
            };
            for i in 1..n.max(2) - 1 {
                let c = [poly[0], poly[i], poly[i + 1]].map(|(p, x)| Corner { pos: m.at(p), uv: [0.0; 2], color: color(x) });
                self.emit(c, Tex::Any, 0.0, 0.0, 0.0);
            }
        }
    }

    pub fn fill<'a>(&mut self, shape: &[P2], paint: impl Into<Paint<'a>>) {
        let paint = paint.into();
        self.shape_start();
        let n = shape.len();
        let mut turn = 0;
        let convex = (0..n).all(|i| {
            let (a, b, c) = (shape[i], shape[(i + 1) % n], shape[(i + 2) % n]);
            let x = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
            let s = if x > 1e-4 { 1 } else if x < -1e-4 { -1 } else { 0 };
            let same = s == 0 || turn == 0 || s == turn;
            if s != 0 {
                turn = s;
            }
            same
        });
        if convex {
            for i in 1..n.max(2) - 1 {
                self.triangle([shape[0], shape[i], shape[i + 1]], paint);
            }
        } else {
            let flat: Vec<f32> = shape.iter().flatten().copied().collect();
            for t in earcutr::earcut(&flat, &[], 2).unwrap_or_default().chunks_exact(3) {
                self.triangle([shape[t[0]], shape[t[1]], shape[t[2]]], paint);
            }
        }
    }

    /// Outline with round corners.
    pub fn stroke(&mut self, line: &[P2], closed: bool, width: f32, color: Rgba) {
        self.shape_start();
        let n = line.len();
        let r = width / 2.0;
        let paint = Paint::Flat(color);
        let mut normals: Vec<P2> = Vec::with_capacity(n);
        for i in 0..if closed { n } else { n - 1 } {
            let (a, b) = (line[i], line[(i + 1) % n]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = dx.hypot(dy);
            if l < 1e-5 {
                normals.push(normals.last().copied().unwrap_or([0.0, 0.0]));
                continue;
            }
            let (nx, ny) = (-dy / l * r, dx / l * r);
            normals.push([nx, ny]);
            let q = [[a[0] + nx, a[1] + ny], [b[0] + nx, b[1] + ny], [b[0] - nx, b[1] - ny], [a[0] - nx, a[1] - ny]];
            self.triangle([q[0], q[1], q[2]], paint);
            self.triangle([q[0], q[2], q[3]], paint);
        }
        // Fill the wedge on the outside of every turn.
        let m = normals.len();
        for i in 0..m {
            if !closed && i == 0 {
                continue;
            }
            let (p, u, v) = (line[i], normals[(i + m - 1) % m], normals[i]);
            let mut turn = (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]);
            if turn.abs() < 1e-3 {
                continue;
            }
            let from = u[1].atan2(u[0]) + if turn > 0.0 { std::f32::consts::PI } else { 0.0 };
            let steps = (turn.abs() / 0.4).ceil().max(1.0);
            turn /= steps;
            let at = |k: f32| [p[0] + r * (from + turn * k).cos(), p[1] + r * (from + turn * k).sin()];
            for k in 0..steps as usize {
                self.triangle([p, at(k as f32), at(k as f32 + 1.0)], paint);
            }
        }
    }

    pub fn shape<'a>(&mut self, points: &[P2], fill: impl Into<Paint<'a>>, edge: Rgba, width: f32) {
        self.fill(points, fill);
        self.stroke(points, true, width, edge);
    }

    pub fn rect<'a>(&mut self, x: f32, y: f32, w: f32, h: f32, paint: impl Into<Paint<'a>>) {
        self.fill(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], paint);
    }

    /// Parallelogram whose top edge is shifted right by `k`.
    pub fn slant(x: f32, y: f32, w: f32, h: f32, k: f32) -> [P2; 4] {
        [[x + k, y], [x + w + k, y], [x + w, y + h], [x, y + h]]
    }

    pub fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Vec<P2> {
        let r = r.min(w / 2.0).min(h / 2.0);
        let mut p = Vec::with_capacity(36);
        for (i, [cx, cy]) in [[x + w - r, y + r], [x + w - r, y + h - r], [x + r, y + h - r], [x + r, y + r]].into_iter().enumerate() {
            for k in 0..=8 {
                let a = (i as f32 - 1.0 + k as f32 / 8.0) * TAU / 4.0;
                p.push([cx + r * a.cos(), cy + r * a.sin()]);
            }
        }
        p
    }

    /// Rounded box with an optional outline.
    pub fn pill<'a>(&mut self, [x, y, w, h]: [f32; 4], r: f32, fill: impl Into<Paint<'a>>, edge: Option<(Rgba, f32)>) {
        let p = Self::rounded(x, y, w, h, r);
        self.fill(&p, fill);
        if let Some((color, width)) = edge {
            self.stroke(&p, true, width, color);
        }
    }

    pub fn circle_points(&self, x: f32, y: f32, r: f32) -> Vec<P2> {
        let n = ((r * self.state.m.scale() * self.density).sqrt() * 4.0).ceil().clamp(8.0, 64.0) as usize;
        (0..n).map(|i| i as f32 / n as f32 * TAU).map(|a| [x + r * a.cos(), y + r * a.sin()]).collect()
    }
    pub fn circle<'a>(&mut self, x: f32, y: f32, r: f32, paint: impl Into<Paint<'a>>) {
        let p = self.circle_points(x, y, r);
        self.fill(&p, paint);
    }

    /// Soft round spot around the origin. Each entry is a radius and the color there.
    pub fn spot(&mut self, rings: &[(f32, Rgba)]) {
        self.shape_start();
        let m = self.state.m;
        let alpha = self.state.alpha;
        const N: usize = 40;
        let at = |(r, c): (f32, Rgba), k: usize| {
            let a = k as f32 / N as f32 * TAU;
            Corner { pos: m.at([r * a.cos(), r * a.sin()]), uv: [0.0; 2], color: [c[0], c[1], c[2], c[3] * alpha] }
        };
        let Some(first) = rings.first() else { return };
        for k in 0..N {
            self.emit([at((0.0, first.1), 0), at(*first, k), at(*first, k + 1)], Tex::Any, 0.0, 0.0, 0.0);
            for w in rings.windows(2) {
                let q = [at(w[0], k), at(w[1], k), at(w[1], k + 1), at(w[0], k + 1)];
                self.emit([q[0], q[1], q[2]], Tex::Any, 0.0, 0.0, 0.0);
                self.emit([q[0], q[2], q[3]], Tex::Any, 0.0, 0.0, 0.0);
            }
        }
    }

    /// Part of a picture (`from`, as 0 to 1 texture corners) stretched over a box.
    /// `alphas` fades it from top to bottom.
    pub fn picture(&mut self, tex: Tex, from: [f32; 4], [x, y, w, h]: [f32; 4], alphas: [f32; 2]) {
        self.shape_start();
        let m = self.state.m;
        let c = |px: f32, py: f32, u: f32, v: f32, a: f32| Corner { pos: m.at([px, py]), uv: [u, v], color: [1.0, 1.0, 1.0, a * self.state.alpha] };
        let q = [
            c(x, y, from[0], from[1], alphas[0]),
            c(x + w, y, from[2], from[1], alphas[0]),
            c(x + w, y + h, from[2], from[3], alphas[1]),
            c(x, y + h, from[0], from[3], alphas[1]),
        ];
        self.emit([q[0], q[1], q[2]], tex, 1.0, 0.0, 0.0);
        self.emit([q[0], q[2], q[3]], tex, 1.0, 0.0, 0.0);
    }

    /// A viewer's photo in a circle.
    pub fn photo(&mut self, n: u32, x: f32, y: f32, r: f32) {
        self.shape_start();
        let m = self.state.m;
        let color = [1.0, 1.0, 1.0, self.state.alpha];
        let ring: Vec<Corner> = self
            .circle_points(x, y, r)
            .into_iter()
            .map(|p| Corner { pos: m.at(p), uv: [(p[0] - x) / r * 0.5 + 0.5, (p[1] - y) / r * 0.5 + 0.5], color })
            .collect();
        for k in 1..ring.len() - 1 {
            self.emit([ring[0], ring[k], ring[k + 1]], Tex::Photo(n), 1.0, 0.0, 0.0);
        }
    }

    pub fn width(&mut self, text: &str, size: f32, font: Font) -> f32 {
        self.letters.layout(text, font).1 * size
    }

    /// Draws one line with its baseline at `y`. Returns the size used after any shrinking.
    pub fn say(&mut self, text: &str, x: f32, y: f32, o: Say) -> f32 {
        let (line, width) = self.letters.layout(text, o.font);
        if line.is_empty() {
            return o.size;
        }
        let size = if o.max > 0.0 && width * o.size > o.max { o.max / width } else { o.size };
        let left = x - width * size * match o.align { Align::Left => 0.0, Align::Center => 0.5, Align::Right => 1.0 };
        let range = 2.0 * SPREAD / EM * size * self.state.m.scale() * self.density;
        let stroke = 0.5 - o.edge / 2.0 * EM / (2.0 * SPREAD);
        if o.edge > 0.0 {
            if o.drop > 0.0 {
                self.run(&line, left, y + o.drop, size, o.ink, stroke, range);
            }
            self.run(&line, left, y, size, o.ink, stroke, range);
        }
        self.run(&line, left, y, size, o.fill, 0.5, range);
        size
    }

    #[allow(clippy::too_many_arguments)]
    fn run(&mut self, line: &[(usize, char, f32)], x: f32, y: f32, size: f32, color: Rgba, edge: f32, range: f32) {
        let m = self.state.m;
        let color = [color[0], color[1], color[2], color[3] * self.state.alpha];
        for (face, c, pen) in line {
            let Some((b, t)) = self.letters.glyph(*face, *c).and_then(|g| g.quad) else { continue };
            // Soft edges of neighboring letters overlap, so each letter counts as its own shape.
            self.shape_start();
            let at = |ex: f32, ey: f32, u: f32, v: f32| Corner { pos: m.at([x + (pen + ex) * size, y - ey * size]), uv: [u, v], color };
            let q = [at(b[0], b[3], t[0], t[1]), at(b[2], b[3], t[2], t[1]), at(b[2], b[1], t[2], t[3]), at(b[0], b[1], t[0], t[3])];
            self.emit([q[0], q[1], q[2]], Tex::Any, 2.0, edge, range);
            self.emit([q[0], q[2], q[3]], Tex::Any, 2.0, edge, range);
        }
    }
}
