// Ring Royale: the 1080 x 1920 broadcast picture. Everything a viewer sees is painted here from
// one plain model of the match, so the rules never need to know how anything looks.
use super::arena::{self, Camera, Mood, BACK, CORNER, FRONT, HALF};
use super::canvas::{rgb, rgba, Align, Canvas, Font, Paint, Rgba, Say, Tex, GOLD, INK, LOUD, P2, PLAIN, WHITE};
use super::gpu::{BodyDraw, Scene};
use super::pose::{self, Act, Action};
use super::rules::{Mode, Move, Phase, COLORS, ROSTER};
use crate::rng::Mulberry32;
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

pub const W: f32 = 1080.0;
pub const H: f32 = 1920.0;

/// Where each face sits inside her 768 x 512 portrait.
const FACE: [P2; 16] = [
    [0.565, 0.33], [0.44, 0.33], [0.54, 0.28], [0.52, 0.33], [0.61, 0.34], [0.56, 0.30], [0.58, 0.34], [0.63, 0.37],
    [0.41, 0.32], [0.40, 0.34], [0.455, 0.36], [0.45, 0.34], [0.48, 0.37], [0.55, 0.34], [0.55, 0.35], [0.55, 0.35],
];
const LOOKS_LEFT: [usize; 8] = [1, 2, 8, 9, 10, 11, 12, 13];
/// Portrait files carry a margin for the ink outline.
const ART_W: f32 = 800.0;
const ART_H: f32 = 540.0;
const TINTS: [Rgba; 8] = [rgb(0xff5c8a), rgb(0xff9f1c), rgb(0x2ec4b6), rgb(0x7b61ff), rgb(0x3a86ff), rgb(0xe63fd0), rgb(0x43aa3a), rgb(0xf4511e)];

/// A viewer as shown on stage.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Who {
    pub key: String,
    pub name: String,
    pub photo: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct PinView {
    /// The corner on top.
    pub side: usize,
    pub left: f32,
    pub total: f32,
    pub cheers: u32,
    pub need: u32,
    /// The slam is still playing, so the count has not started.
    pub wait: bool,
}

#[derive(Clone, Debug)]
pub struct Outcome {
    pub key: u64,
    /// No move was called: a draw with no winner.
    pub draw: bool,
    pub side: usize,
    pub name: &'static str,
    pub partner: Option<&'static str>,
    pub title: bool,
    pub mvp: Option<(Who, f32)>,
    pub next: Option<[usize; 2]>,
    pub by_pin: bool,
}

/// Everything the picture shows this frame.
pub struct Model {
    /// Clock of the animation. It stops during freeze frames.
    pub t: f64,
    pub phase: Phase,
    pub mode: Mode,
    pub ids: [usize; 2],
    pub looks: [bool; 2],
    pub bench: Option<[usize; 2]>,
    pub hp: [f32; 2],
    /// A hit is on its way, so the health bars wait for it to land.
    pub hold_hp: bool,
    pub charge: [f32; 2],
    pub guards: [Option<Move>; 2],
    pub stand: [bool; 2],
    pub boost: [u32; 2],
    pub seconds: u32,
    pub overtime: bool,
    pub round: [String; 2],
    pub captain: [Option<(Who, f32)>; 2],
    pub queue: [Vec<(Move, Who)>; 2],
    pub hype: f32,
    pub surge: f32,
    pub pin: Option<PinView>,
    pub picks: [u32; 2],
    pub records: [String; 2],
    pub bell: Option<f32>,
    pub board: Vec<(Who, f32)>,
    pub ticker: Vec<String>,
    pub act: Option<Action>,
    /// The act on screen decides the championship.
    pub title_act: bool,
    pub result: Option<Outcome>,
    pub recent: Option<Move>,
    pub saved: [bool; 2],
}

struct Pop {
    side: usize,
    who: Who,
    note: String,
    big: bool,
    seen: f32,
    age: f32,
    x: f32,
    sway: f32,
}
const POP_LIFE: f32 = 1.62;

pub struct Burst {
    pub label: String,
    /// Corner color. 2 stands for the whole room.
    pub side: usize,
    /// The wrestler it appears above.
    pub at: usize,
    pub sub: String,
    pub huge: bool,
    pub size: f32,
    age: f32,
}
const BURST_LIFE: f32 = 1.15;

impl Burst {
    pub fn new(label: impl Into<String>, side: usize, at: usize, sub: impl Into<String>) -> Self {
        Self { label: label.into(), side, at, sub: sub.into(), huge: false, size: 1.0, age: 0.0 }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Spark(f32),
    Paper(f32),
    Heart(f32),
}

struct Bit {
    at: P2,
    v: P2,
    age: f32,
    life: f32,
    color: Rgba,
    shape: Shape,
}

struct Shout {
    who: Who,
    line: String,
    color: Rgba,
    age: f32,
}

struct CutIn {
    id: usize,
    side: usize,
    label: String,
    by: String,
    age: f32,
}
const CUT_LIFE: f32 = 1.25;

pub struct Picture {
    pops: Vec<Pop>,
    waiting: [Vec<Pop>; 2],
    /// When each viewer last saw their name, so a busy chat takes turns.
    seen: HashMap<String, f32>,
    burst: Option<Burst>,
    bits: Vec<Bit>,
    shouts: Vec<Shout>,
    cut: Option<CutIn>,
    pub shown: [f32; 2],
    lag: [f32; 2],
    bar: [f32; 2],
    hype_bar: f32,
    pick_bar: f32,
    shake: f32,
    shock: f32,
    hit: [f32; 2],
    flash: f32,
    spark: [f32; 2],
    lane: usize,
    clock: f32,
    phase: Option<Phase>,
    phase_at: f32,
    won: Option<(u64, f32)>,
    stars: Vec<[f32; 4]>,
    chests: [P2; 2],
    camera: Camera,
    rng: Mulberry32,
}

fn mix(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}
fn unit(k: f32) -> f32 {
    k.clamp(0.0, 1.0)
}
/// Fast start, soft landing.
fn out(k: f32) -> f32 {
    1.0 - (1.0 - unit(k)).powi(3)
}
fn inn(k: f32) -> f32 {
    unit(k).powi(3)
}
/// Overshoots a little before it settles.
fn spring(k: f32) -> f32 {
    let k = unit(k) - 1.0;
    1.0 + 2.7 * k * k * k + 1.7 * k * k
}
fn fade(c: Rgba, a: f32) -> Rgba {
    [c[0], c[1], c[2], c[3] * a]
}
/// Mirrors a spot for the blue corner.
fn flip(side: usize, x: f32) -> f32 {
    if side == 0 { x } else { W - x }
}
fn mirror<const N: usize>(side: usize, p: [P2; N]) -> [P2; N] {
    p.map(|[x, y]| [flip(side, x), y])
}
fn toward(side: usize) -> Align {
    if side == 0 { Align::Left } else { Align::Right }
}

fn icon(c: &mut Canvas, mv: Move, x: f32, y: f32, size: f32, dim: bool) {
    if mv == Move::Tag {
        return;
    }
    let n = mv as usize;
    let (u, v) = ((n % 4 * 235 + 4) as f32, if n > 3 { 239.0 } else { 4.0 });
    let a = if dim { 0.38 } else { 1.0 };
    c.picture(Tex::Icons, [u / 940.0, v / 470.0, (u + 227.0) / 940.0, (v + 227.0) / 470.0], [x - size / 2.0, y - size / 2.0, size, size], [a, a]);
}

fn crown(c: &mut Canvas, x: f32, y: f32, s: f32) {
    let p = [[-1.0, -0.55], [-0.45, 0.0], [0.0, -0.95], [0.45, 0.0], [1.0, -0.55], [0.68, 0.6], [-0.68, 0.6]];
    c.shape(&p.map(|[a, b]| [x + a * s, y + b * s]), GOLD, INK, s * 0.22);
}

/// Photo in a ring, or the first letter of the name on a color of its own.
fn avatar(c: &mut Canvas, who: &Who, x: f32, y: f32, r: f32, edge: Rgba) {
    if let Some(n) = who.photo {
        c.photo(n, x, y, r);
    } else {
        let hash = who.name.chars().fold(0u32, |h, ch| h.wrapping_mul(31).wrapping_add(ch as u32));
        c.circle(x, y, r, TINTS[(hash % 8) as usize]);
        let letter: String = who.name.chars().find(|ch| ch.is_alphanumeric()).unwrap_or('?').to_uppercase().collect();
        let size = r * 1.15;
        c.say(&letter, x, y + size * 0.405, Say { size, ..PLAIN });
    }
    let ring = c.circle_points(x, y, r);
    c.stroke(&ring, true, r * 0.15, edge);
}

/// Each wrestler always faces the other corner.
fn flipped(id: usize, side: usize) -> bool {
    LOOKS_LEFT.contains(&id) != (side == 1)
}

fn portrait(c: &mut Canvas, id: usize, side: usize, x: f32, y: f32, scale: f32) {
    let (u0, u1) = if flipped(id, side) { (1.0, 0.0) } else { (0.0, 1.0) };
    c.picture(Tex::Portrait(id), [u0, 0.0, u1, 1.0], [x, y, ART_W * scale, ART_H * scale], [1.0, 1.0]);
}

/// Portrait with the face centered on a spot.
fn hero(c: &mut Canvas, id: usize, side: usize, x: f32, y: f32, scale: f32) {
    let [fx, fy] = FACE[id];
    let px = if flipped(id, side) { 1.0 - fx } else { fx };
    portrait(c, id, side, x - (16.0 + px * 768.0) * scale, y - (22.0 + fy * 512.0) * scale, scale);
}

/// Portrait across the whole picture with her top edge at `y`.
fn banner(c: &mut Canvas, id: usize, side: usize, y: f32, scale: f32, drift: f32) {
    portrait(c, id, side, W / 2.0 - ART_W / 2.0 * scale + drift, y - 22.0 * scale, scale);
}

/// Comic speed lines in a corner's colors, aimed at one spot.
fn rays(c: &mut Canvas, [x, y, w, h]: [f32; 4], side: usize, [fx, fy]: P2, spin: f32, strong: bool) {
    c.save();
    c.clip_rect(x, y, w, h);
    let tones = [[rgb(0xff3d5e), rgb(0xd90a34)], [rgb(0x2f9bff), rgb(0x0b46e0)]][side];
    c.rect(x, y, w, h, Paint::Ramp([x, y], [x + w, y + h], &tones));
    let reach = w.hypot(h);
    for i in 0..30usize {
        let a = i as f32 / 30.0 * TAU + spin + (i * 7919 % 13) as f32 * 0.012;
        let half = 0.028 + (i * 31 % 7) as f32 * 0.007;
        let r = reach * (0.17 + (i * 17 % 9) as f32 * 0.028);
        let at = |a: f32, r: f32| [fx + a.cos() * r, fy + a.sin() * r];
        let color = if i % 3 != 0 { fade(INK, if strong { 0.816 } else { 0.44 }) } else { CORNER[side].deep };
        c.fill(&[at(a, r), at(a - half, reach), at(a + half, reach)], color);
    }
    let dots = fade(CORNER[side].deep, 0.4);
    for j in 0..9 {
        let r = 11.0 - j as f32 * 1.25;
        for i in 0..(w / 30.0).ceil() as usize {
            if r > 0.0 {
                c.circle(x + i as f32 * 30.0 + (j % 2) as f32 * 15.0, y + h - j as f32 * 27.0, r, dots);
            }
        }
    }
    c.restore();
}

fn starburst([x, y]: P2, r: f32, n: usize, inner: f32, turn: f32) -> Vec<P2> {
    (0..n * 2)
        .map(|i| {
            let a = turn + i as f32 * PI / n as f32;
            let k = if i % 2 == 1 { inner } else { 1.0 - (i * 37 % 11) as f32 * 0.018 };
            [x + a.cos() * r * k, y + a.sin() * r * k * 0.74]
        })
        .collect()
}

fn capped(c: &mut Canvas, text: &str, size: f32, font: Font, max: f32) -> f32 {
    c.width(text, size, font).min(max)
}

impl Picture {
    pub fn new(seed: u32) -> Self {
        let mut rng = Mulberry32::new(seed);
        let mut r = || rng.next_f64() as f32;
        let stars = (0..64).map(|_| [r(), 0.1 + r() * 0.32, r() * 7.0, 1.0 + r() * 3.0]).collect();
        Self {
            pops: Vec::new(),
            waiting: [Vec::new(), Vec::new()],
            seen: HashMap::new(),
            burst: None,
            bits: Vec::new(),
            shouts: Vec::new(),
            cut: None,
            shown: [100.0; 2],
            lag: [100.0; 2],
            bar: [0.0; 2],
            hype_bar: 0.0,
            pick_bar: 0.5,
            shake: 0.0,
            shock: 0.0,
            hit: [0.0; 2],
            flash: 0.0,
            spark: [0.0; 2],
            lane: 0,
            clock: 0.0,
            phase: None,
            phase_at: 0.0,
            won: None,
            stars,
            chests: [[340.0, 700.0], [740.0, 700.0]],
            camera: Camera::new(),
            rng,
        }
    }

    fn rand(&mut self) -> f32 {
        self.rng.next_f64() as f32
    }

    /// Clears the match effects. Shout-outs stay, since they belong to viewers.
    pub fn reset(&mut self, hp: [f32; 2]) {
        self.pops.clear();
        self.waiting = [Vec::new(), Vec::new()];
        self.burst = None;
        self.cut = None;
        self.bits.clear();
        self.shown = hp;
        self.lag = hp;
        self.bar = [0.0; 2];
        self.hit = [0.0; 2];
        (self.shake, self.shock, self.flash) = (0.0, 0.0, 0.0);
        self.camera.cut();
    }

    /// A viewer's name flies from the corner they back up to their wrestler.
    pub fn pop(&mut self, side: usize, who: Who, note: impl Into<String>, big: bool) {
        let note = note.into();
        let seen = self.seen.get(&who.key).copied().unwrap_or(-99.0);
        let q = &mut self.waiting[side];
        if let Some(old) = q.iter_mut().find(|p| p.who.key == who.key) {
            if big || !old.big {
                old.note = note;
                old.big = big;
            }
            return;
        }
        q.push(Pop { side, who, note, big, seen, age: 0.0, x: 0.0, sway: 0.0 });
        // When chat moves fast, whoever has waited longest to see their name goes first.
        if q.len() > 7 {
            let mut at = 0;
            for (i, p) in q.iter().enumerate() {
                if !p.big && (q[at].big || p.seen > q[at].seen) {
                    at = i;
                }
            }
            q.remove(at);
        }
    }

    pub fn shout(&mut self, who: Who, line: impl Into<String>, color: Rgba) {
        if self.shouts.len() > 4 {
            self.shouts.remove(1);
        }
        self.shouts.push(Shout { who, line: line.into(), color, age: 0.0 });
    }
    pub fn quiet(&self) -> bool {
        self.shouts.is_empty()
    }

    pub fn burst(&mut self, b: Burst) {
        self.burst = Some(b);
    }

    /// A hit connects: shake, sparks and a white flash on whoever took it.
    pub fn impact(&mut self, act: Act, side: usize, damage: i32) {
        let heavy = match act {
            Act::Finisher => 1.0,
            Act::Bodyslam | Act::Reverse => 0.7,
            Act::Dropkick => 0.55,
            _ => 0.32,
        };
        if damage > 0 {
            self.shake = self.shake.max(heavy);
            self.shock = heavy;
            self.hit[1 - side] = 1.0;
            if act == Act::Finisher {
                self.flash = 0.4;
            }
        }
        let n = match act {
            Act::Finisher => 54,
            Act::Block => 14,
            _ => 26,
        };
        let tones = [[rgb(0xff507b), rgb(0xfff2a7), rgb(0xffa226), GOLD], [rgb(0x31b3ff), rgb(0xeeffff), rgb(0x1679ff), GOLD]][side];
        let at = self.chests[1 - side];
        for i in 0..n {
            let (a, v) = (self.rand() * TAU, 180.0 + self.rand() * 720.0);
            let (life, len) = (0.35 + self.rand() * 0.45, 16.0 + self.rand() * 30.0);
            self.bits.push(Bit { at, v: [a.cos() * v, a.sin() * v - 180.0], age: 0.0, life, color: tones[i % 4], shape: Shape::Spark(len) });
        }
    }

    pub fn confetti(&mut self, n: usize) {
        let tones = [GOLD, rgb(0xff436a), rgb(0x56d5ff), WHITE, rgb(0xb06bff)];
        for i in 0..n {
            let at = [self.rand() * W, -30.0 - self.rand() * 300.0];
            let v = [(self.rand() - 0.5) * 160.0, 220.0 + self.rand() * 330.0];
            let turn = self.rand() * 6.0;
            self.bits.push(Bit { at, v, age: 0.0, life: 3.4, color: tones[i % 5], shape: Shape::Paper(turn) });
        }
        self.trim();
    }

    pub fn hearts(&mut self, taps: u32) {
        for _ in 0..(1 + taps / 12).min(4) {
            let at = [60.0 + self.rand() * (W - 120.0), 1200.0];
            let v = [(self.rand() - 0.5) * 60.0, -190.0 - self.rand() * 150.0];
            let color = if self.rand() < 0.5 { rgb(0xff4d8d) } else { rgb(0xff86b3) };
            let size = 13.0 + self.rand() * 13.0;
            self.bits.push(Bit { at, v, age: 0.0, life: 1.1, color, shape: Shape::Heart(size) });
        }
        self.trim();
    }

    fn trim(&mut self) {
        let extra = self.bits.len().saturating_sub(420);
        self.bits.drain(..extra);
    }

    /// Portrait that slams across the screen before a finisher.
    pub fn cut_in(&mut self, id: usize, side: usize, label: &str, by: String) {
        self.cut = Some(CutIn { id, side, label: label.to_uppercase(), by, age: 0.0 });
        for s in &mut self.shouts {
            if s.age > 0.0 {
                s.age = 99.0;
            }
        }
    }

    fn step(&mut self, dt: f32, m: &Model) {
        self.clock += dt;
        if self.phase != Some(m.phase) {
            self.phase = Some(m.phase);
            self.phase_at = self.clock;
        }
        for i in 0..2 {
            if !m.hold_hp {
                self.shown[i] = m.hp[i];
            }
            let gap = self.lag[i] - self.shown[i];
            self.lag[i] = if gap > 0.0 { self.shown[i].max(self.lag[i] - (gap * 2.2).max(9.0) * dt) } else { self.shown[i] };
            self.bar[i] += (m.charge[i] - self.bar[i]) * (1.0 - (-dt / if m.charge[i] < self.bar[i] { 0.05 } else { 0.14 }).exp());
            self.hit[i] = (self.hit[i] - dt / 0.16).max(0.0);
            self.spark[i] = (self.spark[i] - dt * 3.0).max(0.0);
            let space = if m.phase == Phase::Ready { 0.42 } else { 0.52 };
            if self.waiting[i].is_empty() || self.pops.iter().any(|p| p.side == i && p.age < space) {
                continue;
            }
            let q = &self.waiting[i];
            let first = |a: &usize, b: &usize| q[*a].seen.total_cmp(&q[*b].seen);
            let at = q.iter().position(|p| p.big).or_else(|| (0..q.len()).min_by(first)).unwrap_or(0);
            let mut p = self.waiting[i].remove(at);
            self.lane = (self.lane + 1) % 3;
            if self.seen.len() > 1500 {
                let old = self.clock - 60.0;
                self.seen.retain(|_, at| *at > old);
            }
            self.seen.insert(p.who.key.clone(), self.clock);
            p.x = if i == 1 { 1012.0 - self.lane as f32 * 44.0 } else { 68.0 + self.lane as f32 * 44.0 };
            p.sway = self.rand() * 6.0;
            self.pops.push(p);
        }
        self.hype_bar += (m.hype - self.hype_bar) * (1.0 - (-dt / 0.18).exp());
        self.shake = (self.shake - dt * 2.6).max(0.0);
        self.shock = (self.shock - dt * 1.5).max(0.0);
        self.flash = (self.flash - dt * 2.4).max(0.0);
        for p in &mut self.pops {
            p.age += dt;
            if p.age >= POP_LIFE {
                self.spark[p.side] = 1.0;
            }
        }
        self.pops.retain(|p| p.age < POP_LIFE);
        if let Some(b) = &mut self.burst {
            b.age += dt;
        }
        self.burst.take_if(|b| b.age >= BURST_LIFE);
        for b in &mut self.bits {
            b.age += dt;
            b.at = [b.at[0] + b.v[0] * dt, b.at[1] + b.v[1] * dt];
            if let Shape::Spark(_) = b.shape {
                b.v = [b.v[0] * (-dt * 2.0).exp(), b.v[1] + 1500.0 * dt];
            }
        }
        self.bits.retain(|b| b.age < b.life && b.at[1] < H + 40.0);
        if let Some(q) = &mut self.cut {
            q.age += dt;
        }
        self.cut.take_if(|q| q.age >= CUT_LIFE);
        if self.cut.is_none() {
            // A shout-out waits for the end of a pin, unless it is already up.
            let busy = m.pin.is_some();
            if let Some(s) = self.shouts.first_mut().filter(|s| !busy || s.age > 0.0) {
                s.age += dt;
                if s.age > 2.9 {
                    self.shouts.remove(0);
                }
            }
        }
    }

    /// Paints one frame and returns the wrestlers to draw with it.
    pub fn draw(&mut self, c: &mut Canvas, m: &Model, dt: f32) -> Option<Scene> {
        self.step(dt, m);
        let (versus, since) = (m.phase == Phase::Ready, self.clock - self.phase_at);
        c.rect(0.0, 0.0, W, H, rgb(0x090512));
        let mut scene = None;
        if !versus || since < 0.5 {
            c.save();
            let mut shift = [0.0; 2];
            if self.shake > 0.0 {
                let (k, t) = (self.shake * self.shake * 15.0, self.clock);
                shift = [((t * 71.0).sin() + (t * 113.0).sin()) * k, ((t * 83.0).cos() + (t * 131.0).sin()) * k];
                c.translate(shift[0], shift[1]);
            }
            scene = self.world(c, m, dt, shift);
            c.restore();
        }
        if versus {
            self.versus(c, m, since);
        } else {
            self.scoreboard(c, m);
            let pinned = m.pin.as_ref().filter(|p| !p.wait);
            if m.phase != Phase::Result {
                self.goal(c, m);
                self.cards(c, m);
                self.names(c, m);
                self.next_moves(c, m);
            }
            if let Some(p) = pinned {
                self.count(c, p);
            }
            self.hits(c);
            self.special(c);
            if let Some(r) = m.result.as_ref().filter(|_| m.phase == Phase::Result) {
                let posed = m.act.is_some_and(|a| a.act == Act::Win && a.p > 0.42);
                if if r.draw { since > 0.9 } else if r.title { since > 2.9 } else { r.by_pin || posed } {
                    self.winner(c, m, r);
                }
            }
        }
        self.lower(c, m);
        if self.flash > 0.0 {
            c.rect(0.0, 0.0, W, H, rgba(0xfffaeb, self.flash * 0.8));
        }
        scene
    }

    /// The arena, the ring and the wrestlers.
    fn world(&mut self, c: &mut Canvas, m: &Model, dt: f32, shift: P2) -> Option<Scene> {
        let t = self.clock;
        let dark = if m.pin.as_ref().is_some_and(|p| !p.wait) { 0.55 } else if self.cut.is_some() { 0.5 } else { 0.0 };
        // The winner picture covers the ring once it is open.
        let open = m.result.as_ref().is_some_and(|r| self.won.is_some_and(|(key, at)| key == r.key && t - at > 0.8));
        if m.phase == Phase::Result && open {
            self.backdrop(c, m, 0.0);
            return None;
        }
        self.backdrop(c, m, dark);
        let pair = pose::pose_pair(m.t, m.act, m.phase == Phase::Ready);
        self.camera.film(&pair, m.act, m.t, dt as f64);
        let mut skeletons = pair.to_vec();
        if m.bench.is_some() {
            for i in 0..2 {
                let x = if i == 1 { HALF - 0.62 } else { 0.62 - HALF };
                skeletons.push(pose::pose_partner(m.t, i, [x as f64, 0.0, BACK as f64 + 0.42]));
            }
        }
        let mood = Mood { t, charge: m.charge, surge: m.surge > 0.0, shock: self.shock };
        arena::draw(c, &self.camera, m.mode, &skeletons, &mood);
        c.wrestlers_here();
        self.chests = [0, 1].map(|i| self.camera.chest(&pair[i]));
        self.apron(c, m);
        for b in &self.bits {
            c.save();
            c.fade(unit((b.life - b.age) * 3.0));
            c.translate(b.at[0], b.at[1]);
            match b.shape {
                Shape::Heart(r) => c.fill(&heart(r), b.color),
                Shape::Paper(turn) => {
                    c.rotate(turn + b.age * 5.0);
                    c.scale(1.0, (b.age * 7.0 + turn).cos());
                    c.rect(-9.0, -6.0, 18.0, 12.0, b.color);
                }
                Shape::Spark(len) => {
                    c.rotate(b.v[1].atan2(b.v[0]));
                    c.rect(-len / 2.0, -3.5, len, 7.0, b.color);
                }
            }
            c.restore();
        }
        let glow = |i: usize| if m.charge[i] >= 1.0 { 0.6 + 0.4 * (m.t as f32 * 9.0).sin() } else if m.surge > 0.0 { 0.35 } else { 0.0 };
        let bodies = skeletons
            .into_iter()
            .enumerate()
            .map(|(n, joints)| {
                let side = n % 2;
                let partner = n > 1;
                BodyDraw {
                    wrestler: if partner { m.bench.unwrap_or(m.ids)[side] } else { m.ids[side] },
                    side,
                    alternate: !partner && m.looks[side],
                    joints,
                    hit: self.hit[side],
                    glow: glow(side),
                    belt: !partner && m.title_act && m.act.is_some_and(|a| a.act == Act::Win && a.p > 0.54 && a.side == side),
                }
            })
            .collect();
        Some(Scene { view: self.camera.view, proj: self.camera.proj, shake: [shift[0] / (W / 2.0), -shift[1] / (H / 2.0)], bodies })
    }

    fn backdrop(&self, c: &mut Canvas, m: &Model, dark: f32) {
        let (t, hype) = (self.clock, m.surge > 0.0);
        let h = 940.0;
        let w = h * 1914.0 / 822.0;
        c.picture(Tex::Arena, [0.0, 0.0, 1.0, 1.0], [W / 2.0 - w / 2.0 + (t * 0.23).sin() * 26.0, -24.0 + (t * 0.4).sin() * 4.0, w, h], [1.0, 1.0]);
        let shade = [rgba(0x07041a, 0.69), rgba(0x0c0a2a, 0.19), rgba(0x0c0a2a, 0.063), rgba(0x0b0928, 0.533)];
        c.rect(0.0, 0.0, W, H * 0.52, Paint::Ramp([0.0, 0.0], [0.0, H * 0.52], &shade));
        c.set_glow(true);
        for i in 0..5 {
            let n = i as f32;
            let x = 120.0 + n * 210.0;
            let a = (t * if hype { 1.9 } else { 0.55 } + n * 1.7).sin() * 0.34 + (2.0 - n) * 0.07;
            let tone = if hype { 0xffce46 } else { [0xff3c82, 0xff3c82, 0xd2beff, 0x2896ff, 0x2896ff][i] };
            let light = [rgba(tone, if hype { 0.17 } else { 0.1 }), rgba(tone, 0.0)];
            for wide in [0.12, 0.07, 0.03] {
                let at = |a: f32| [x + a.sin() * 980.0, -60.0 + a.cos() * 980.0];
                c.fill(&[[x - 16.0, -60.0], [x + 16.0, -60.0], at(a + wide), at(a - wide)], Paint::Ramp([x, -60.0], [x + a.sin() * 900.0, 900.0], &light));
            }
        }
        c.set_glow(false);
        // Phone flashes in the stands.
        for [x, y, s, v] in &self.stars {
            let k = (if hype { v * 2.6 } else { *v } * t + s).sin().max(0.0).powi(if hype { 18 } else { 46 });
            if k >= 0.2 {
                let white = fade(WHITE, k * 0.9);
                c.rect(W * x - 1.5, H * y - 7.0, 3.0, 14.0, white);
                c.rect(W * x - 7.0, H * y - 1.5, 14.0, 3.0, white);
            }
        }
        if dark > 0.0 {
            c.rect(0.0, 0.0, W, H * 0.55, rgba(0x050212, dark));
        }
    }

    /// The front of the ring, its LED strip and the crowd.
    fn apron(&self, c: &mut Canvas, m: &Model) {
        let t = self.clock;
        let at = |x: f32, y: f32| self.camera.project(x, y, FRONT + 0.3);
        let (a, b, d, e) = (at(-HALF - 0.3, 0.0), at(HALF + 0.3, 0.0), at(HALF + 0.3, -1.05), at(-HALF - 0.3, -1.05));
        let edge = |x: f32| a[1] + (b[1] - a[1]) * ((x - a[0]) / (b[0] - a[0]));
        c.fill(&[[-60.0, edge(-60.0)], [W + 60.0, edge(W + 60.0)], [W + 60.0, H + 40.0], [-60.0, H + 40.0]], rgb(0x07040f));
        c.fill(&[a, b, d, e], Paint::Ramp([0.0, a[1]], [0.0, e[1]], &[rgb(0x2b2560), rgb(0x1a1642), rgb(0x0d0a26), rgb(0x07040f)]));
        c.stroke(&[a, b], false, 4.0, rgb(0x5c55a8));
        let turn = (b[1] - a[1]).atan2(b[0] - a[0]) * 0.45;
        let y = ((a[1] + b[1]) / 2.0).max(1258.0);
        c.save();
        c.translate(W / 2.0, y + 44.0);
        c.rotate(turn);
        let hot = m.surge > 0.0;
        let trim = if hot { GOLD } else { rgb(0x7b6dff) };
        c.rect(-700.0, -32.0, 1400.0, 64.0, rgb(0x05030d));
        c.rect(-700.0, -35.0, 1400.0, 4.0, trim);
        c.rect(-700.0, 31.0, 1400.0, 4.0, trim);
        if !m.ticker.is_empty() {
            const SPAN: f32 = 4.2;
            let k = t % SPAN / SPAN;
            let line = &m.ticker[(t / SPAN) as usize % m.ticker.len()];
            c.fade(unit(k.min(1.0 - k) * 9.0));
            c.say(line, 0.0, 14.0 - (1.0 - unit(k * 9.0)) * 16.0, Say { size: 42.0, fill: if hot { GOLD } else { rgb(0xf3efff) }, max: 980.0, ..PLAIN });
        }
        c.restore();
        self.crowd(c, m);
    }

    fn crowd(&self, c: &mut Canvas, m: &Model) {
        let (t, hot) = (self.clock, m.surge > 0.0);
        let lift = (t * if hot { 7.0 } else { 3.1 }).sin().abs() * if hot { 20.0 } else { 7.0 };
        let sway = (t * 0.3).sin();
        let rows = [([W / 2.0 - 1500.0 + sway * 18.0, H - 404.0 - lift * 0.5, 3000.0, 470.0], 0.75), ([W / 2.0 - 1180.0 - sway * 26.0, H - 330.0 - lift, 2700.0, 423.0], 1.0)];
        for ([x, y, w, h], a) in rows {
            // The front rows of the arena picture, fading in from the top.
            for [k0, k1, a0, a1] in [[0.0, 0.42, 0.0, 0.8], [0.42, 0.6, 0.8, 1.0], [0.6, 1.0, 1.0, 1.0]] {
                let v = |k: f32| (540.0 + 282.0 * k) / 822.0;
                c.picture(Tex::Arena, [0.0, v(k0), 1.0, v(k1)], [x, y + h * k0, w, h * (k1 - k0)], [a0 * a, a1 * a]);
            }
        }
    }

    fn scoreboard(&self, c: &mut Canvas, m: &Model) {
        let t = self.clock;
        c.rect(0.0, 170.0, W, 250.0, Paint::Ramp([0.0, 170.0], [0.0, 420.0], &[rgba(0x060316, 0.0), rgba(0x060316, 0.784), rgba(0x060316, 0.0)]));
        for i in 0..2 {
            let k = &CORNER[i];
            let (id, hp, lag) = (m.ids[i], self.shown[i], self.lag[i]);
            let x = |n: f32| flip(i, n);
            c.save();
            c.translate(self.hit[i] * if i == 0 { -8.0 } else { 8.0 }, 0.0);
            let tile = mirror(i, [[26.0, 214.0], [172.0, 214.0], [150.0, 362.0], [26.0, 362.0]]);
            c.save();
            c.clip(&tile);
            rays(c, [if i == 0 { 26.0 } else { W - 172.0 }, 214.0, 146.0, 148.0], i, [x(98.0), 280.0], 0.0, false);
            hero(c, id, i, x(96.0), 272.0, 0.42);
            if m.stand[i] {
                c.rect(0.0, 200.0, W, 170.0, fade(WHITE, 0.16 + 0.16 * (t * 8.0).sin()));
            }
            c.restore();
            c.stroke(&tile, true, 5.0, k.light);
            c.say(&ROSTER[id].to_uppercase(), x(184.0), 272.0, Say { size: 58.0, max: 292.0, align: toward(i), edge: 0.17, ..LOUD });
            // Health
            let bar = |from: f32, to: f32| mirror(i, [[191.52 + 2.98 * from, 289.0], [191.52 + 2.98 * to, 289.0], [180.0 + 2.98 * to, 325.0], [180.0 + 2.98 * from, 325.0]]);
            c.shape(&mirror(i, [[172.0, 284.0], [492.0, 284.0], [474.0, 330.0], [160.0, 330.0]]), INK, rgb(0), 2.0);
            c.fill(&bar(0.0, 100.0), rgb(0x3a1630));
            if lag > 0.0 {
                c.fill(&bar(0.0, lag), rgb(0xfff3c2));
            }
            if hp > 0.0 {
                let tones = if m.stand[i] && (t * 8.0).sin() > 0.0 { [WHITE, k.light] } else { [k.light, k.main] };
                c.fill(&bar(0.0, hp), Paint::Ramp([0.0, 289.0], [0.0, 325.0], &tones));
            }
            for n in 1..10 {
                c.rect(x(180.0 + 29.8 * n as f32) - 1.5, 289.0, 3.0, 36.0, fade(INK, 0.31));
            }
            let far = toward(1 - i);
            c.say(&format!("{}", hp.max(0.0).round()), x(468.0), 322.0, Say { size: 38.0, align: far, edge: 0.2, ..PLAIN });
            // Finisher bar
            let (full, q) = (m.charge[i] >= 1.0, self.bar[i]);
            c.fill(&mirror(i, [[166.0, 336.0], [470.0, 336.0], [460.0, 362.0], [158.0, 362.0]]), INK);
            if q > 0.001 {
                let shape = mirror(i, [[170.0, 340.0], [170.0 + 294.0 * q, 340.0], [164.0 + 292.0 * q, 358.0], [164.0, 358.0]]);
                let tones = if full && (t * 16.0).sin() > 0.0 { [WHITE, WHITE] } else { [rgb(0xfff08a), rgb(0xffb300)] };
                c.fill(&shape, Paint::Ramp([0.0, 340.0], [0.0, 358.0], &tones));
            }
            if self.spark[i] > 0.0 {
                c.circle(x(166.0 + 292.0 * q), 349.0, 10.0 + 14.0 * self.spark[i], fade(WHITE, self.spark[i]));
            }
            let g = if full { 1.18 + 0.1 * (t * 12.0).sin() } else { 1.0 };
            icon(c, Move::Finisher, x(480.0), 352.0, 58.0 * g, !full && q < 0.05);
            if let Some(g) = m.guards[i] {
                icon(c, g, x(206.0), 392.0, 62.0, false);
            }
            c.restore();
        }
        c.shape(&[[488.0, 206.0], [592.0, 206.0], [584.0, 330.0], [540.0, 346.0], [496.0, 330.0]], rgba(0x0c0820, 0.95), rgb(0x4b4390), 4.0);
        let hot = m.overtime || m.seconds <= 10;
        let clock = if m.overtime { "OT".to_string() } else { format!("{}:{:02}", m.seconds / 60, m.seconds % 60) };
        c.say(&clock, 540.0, 292.0, Say { size: if m.overtime { 70.0 } else { 62.0 }, fill: if hot { rgb(0xff5470) } else { WHITE }, max: 94.0, ..PLAIN });
        c.say(&m.round[0].to_uppercase(), 540.0, 236.0, Say { size: 22.0, fill: GOLD, max: 92.0, ..PLAIN });
        c.say(&m.round[1].to_uppercase(), 540.0, 322.0, Say { size: 20.0, fill: rgb(0xcfc9f2), max: 84.0, ..PLAIN });
    }

    /// The two big signs that tell viewers what to type, and the shared tap meter.
    fn goal(&self, c: &mut Canvas, m: &Model) {
        let t = self.clock;
        if let Some(pin) = m.pin.as_ref().filter(|p| !p.wait) {
            let i = 1 - pin.side;
            let k = &CORNER[i];
            let pulse = 1.0 + 0.025 * (t * 13.0).sin();
            c.save();
            c.translate(540.0, 1108.0);
            c.scale(pulse, pulse);
            c.translate(-540.0, -1108.0);
            c.shape(&Canvas::slant(30.0, 1026.0, 1012.0, 164.0, 8.0), Paint::Ramp([0.0, 1026.0], [0.0, 1190.0], &[k.main, k.deep]), WHITE, 7.0);
            c.restore();
            c.say(&format!("TYPE {} TO SAVE HER", COLORS[i]), 540.0, 1104.0, Say { size: 88.0, max: 930.0, ..LOUD });
            c.fill(&Canvas::slant(90.0, 1124.0, 892.0, 46.0, 8.0), INK);
            let q = unit(pin.cheers as f32 / pin.need.max(1) as f32);
            if q > 0.0 {
                c.fill(&Canvas::slant(94.0, 1128.0, 884.0 * q, 38.0, 7.0), Paint::Ramp([0.0, 1128.0], [0.0, 1166.0], &[rgb(0xfff6b0), rgb(0xffc400)]));
            }
            c.say(&format!("{} OF {}", pin.cheers.min(pin.need), pin.need), 540.0, 1161.0, Say { size: 36.0, edge: 0.22, ..PLAIN });
        } else {
            for i in 0..2 {
                self.sign(c, m, i);
            }
        }
        let y = 1204.0;
        let on = m.surge > 0.0;
        let q = if on { m.surge / 15.0 } else { self.hype_bar / 100.0 };
        c.pill([40.0, y, 1000.0, 50.0], 25.0, rgba(0x07030f, 0.94), Some((if on { GOLD } else { rgb(0x5b4bb0) }, 4.0)));
        if q > 0.02 {
            c.save();
            c.clip(&Canvas::rounded(46.0, y + 6.0, 988.0, 38.0, 19.0));
            let fill = if on {
                Paint::Ramp([0.0, y], [0.0, y + 44.0], &[rgb(0xfff6b0), rgb(0xffb300)])
            } else {
                Paint::Ramp([46.0, 0.0], [1034.0, 0.0], &[rgb(0xff2d78), rgb(0xb14bff), rgb(0x38b6ff)])
            };
            c.rect(46.0, y + 6.0, 988.0 * q.min(1.0), 38.0, fill);
            c.restore();
        }
        let text = if on { format!("HYPE MODE! CHEERS COUNT DOUBLE {}", m.surge.ceil()) } else { "TAP THE SCREEN TO FILL THE HYPE".to_string() };
        c.say(&text, 540.0, y + 38.0, Say { size: 35.0, edge: 0.24, max: 900.0, ink: if on { rgb(0x5a2c00) } else { INK }, ..PLAIN });
    }

    fn sign(&self, c: &mut Canvas, m: &Model, i: usize) {
        let t = self.clock;
        let k = &CORNER[i];
        let x = |n: f32| flip(i, n);
        let hot = m.stand[i] || m.surge > 0.0;
        let bump = self.spark[i] * 5.0;
        let p = mirror(i, [[24.0, 1030.0 - bump], [532.0, 1030.0 - bump], [502.0, 1190.0], [24.0, 1190.0]]);
        c.fill(&p.map(|[a, b]| [a, b + 9.0]), rgb(0x04020c));
        let edge = if hot && (t * 11.0).sin() > 0.0 { WHITE } else { k.light };
        c.shape(&p, Paint::Ramp([0.0, 1030.0], [0.0, 1190.0], &[k.light, k.main, k.main, k.deep]), edge, 6.0);
        c.save();
        c.clip(&p);
        let slide = (t * 150.0) % 900.0 - 200.0;
        c.fill(&[[x(slide), 1020.0], [x(slide + 80.0), 1020.0], [x(slide + 20.0), 1200.0], [x(slide - 60.0), 1200.0]], fade(WHITE, 0.17));
        c.restore();
        // The pick prompt belongs to the countdown before the bell; in the fight the corner
        // banner just names its corner.
        let label = match m.phase {
            Phase::Ready => format!("TYPE {}", COLORS[i]),
            _ => COLORS[i].to_string(),
        };
        c.say(&label, x(268.0), 1120.0, Say { size: 104.0, max: 430.0, edge: 0.13, drop: 5.0, ..LOUD });
        if let Some((who, score)) = &m.captain[i] {
            // The top fan of the corner wears the crown.
            let points = format!("{}", score.floor());
            let (w, pw) = (capped(c, &who.name, 37.0, Font::Bold, 250.0), c.width(&points, 37.0, Font::Bold));
            let total = w + pw + 142.0;
            let left = x(262.0) - total / 2.0;
            c.pill([left - 6.0, 1134.0, total + 12.0, 50.0], 25.0, rgba(0x090414, 0.77), None);
            crown(c, left + 26.0, 1160.0, 17.0);
            avatar(c, who, left + 72.0, 1159.0, 20.0, k.light);
            c.say(&who.name, left + 102.0, 1172.0, Say { size: 37.0, align: Align::Left, max: 250.0, ..PLAIN });
            c.say(&points, left + total - 20.0, 1172.0, Say { size: 37.0, align: Align::Right, fill: GOLD, ..PLAIN });
        } else {
            c.say("EVERY COMMENT IS A CHEER", x(262.0), 1171.0, Say { size: 33.0, edge: 0.18, max: 410.0, ..PLAIN });
        }
        if m.boost[i] > 1 {
            let r = (1.0 + 0.08 * (t * 10.0).sin()) * 0.86;
            c.save();
            c.translate(x(44.0), 1014.0);
            c.scale(r, r);
            c.shape(&starburst([0.0, 0.0], 64.0, 9, 0.72, 0.2), GOLD, INK, 7.0);
            c.say(&format!("x{}", m.boost[i]), 0.0, 17.0, Say { size: 58.0, fill: INK, edge: 0.0, ..LOUD });
            c.restore();
        }
    }

    /// Move cards. During a pin they make room for SAVE.
    fn cards(&self, c: &mut Canvas, m: &Model) {
        if let Some(pin) = &m.pin {
            if m.saved[1 - pin.side] {
                return;
            }
            let edge = if (self.clock * 9.0).sin() > 0.0 { GOLD } else { rgb(0x7a68d8) };
            c.pill([120.0, 1364.0, 840.0, 150.0], 24.0, rgba(0x1a0f3d, 0.96), Some((edge, 6.0)));
            icon(c, Move::Save, 230.0, 1438.0, 138.0, false);
            c.say("TYPE SAVE", 570.0, 1462.0, Say { size: 84.0, max: 560.0, edge: 0.12, ..LOUD });
            return;
        }
        const PAGES: [[Move; 4]; 2] = [[Move::Slap, Move::Dropkick, Move::Bodyslam, Move::Finisher], [Move::Block, Move::Heal, Move::Reverse, Move::Save]];
        let k = self.clock % 7.0;
        c.save();
        c.fade(unit(k.min(7.0 - k) * 5.0));
        for (i, mv) in PAGES[(self.clock / 7.0) as usize % 2].into_iter().enumerate() {
            let (x, top, lit) = (36.0 + i as f32 * 255.0, 1352.0, m.recent == Some(mv));
            let (fill, edge) = if lit { (rgba(0x4a2f9d, 0.96), GOLD) } else { (rgba(0x120c2c, 0.92), rgb(0x5146a0)) };
            c.pill([x, top, 243.0, 190.0], 20.0, fill, Some((edge, 4.0)));
            icon(c, mv, x + 121.0, top + 72.0, 120.0, mv == Move::Heal && m.mode == Mode::Cage);
            c.say(mv.word(), x + 121.0, top + 156.0, Say { size: 45.0, max: 220.0, ..PLAIN });
        }
        c.restore();
    }

    /// Moves that viewers have called and that are waiting for their turn.
    fn next_moves(&self, c: &mut Canvas, m: &Model) {
        for i in 0..2 {
            let Some((mv, who)) = m.queue[i].first() else { continue };
            // Leave the corner of the sign free for the x2 badge.
            let start = if m.boost[i] > 1 { 102.0 } else { 24.0 };
            let x = |n: f32| flip(i, start + n);
            let w = capped(c, &who.name, 30.0, Font::Bold, 230.0);
            let total = w + 88.0;
            c.pill([if i == 0 { start } else { W - start - total }, 962.0, total, 56.0], 28.0, rgba(0x0a0518, 0.88), Some((CORNER[i].light, 3.0)));
            icon(c, *mv, x(32.0), 990.0, 60.0, false);
            c.say(&who.name, x(68.0), 1001.0, Say { size: 30.0, align: toward(i), max: 230.0, ..PLAIN });
            for (n, (mv, _)) in m.queue[i].iter().enumerate().skip(1) {
                let at = x(total + 34.0 + (n - 1) as f32 * 58.0);
                c.pill([at - 24.0, 966.0, 48.0, 48.0], 24.0, rgba(0x0a0518, 0.75), None);
                icon(c, *mv, at, 990.0, 42.0, false);
            }
        }
    }

    fn names(&self, c: &mut Canvas, m: &Model) {
        let versus = m.phase == Phase::Ready;
        for p in &self.pops {
            // Before the bell, names rise on the open side of each portrait, clear of the signs.
            let q = p.age / POP_LIFE;
            let y = if versus { [590.0, 1172.0][p.side] - p.age * 168.0 } else { 986.0 - p.age * 134.0 };
            let s = if p.big { 1.06 } else { 0.92 } * spring(q * 7.0);
            let k = &CORNER[p.side];
            let w = capped(c, &p.who.name, 36.0, Font::Bold, 260.0);
            let note = if p.note.is_empty() { 0.0 } else { c.width(&p.note, 38.0, Font::Attack) + 18.0 };
            let total = w + note + 92.0;
            let half = total * s / 2.0 + 20.0;
            let x = (if versus { W - p.x } else { p.x } + (p.age * 3.0 + p.sway).sin() * 10.0).min(W - half).max(half);
            c.save();
            c.fade((q * 9.0).min((1.0 - q) * 5.0));
            c.translate(x, y);
            c.scale(s, s);
            let (fill, edge) = if p.big { (k.main, (GOLD, 6.0)) } else { (rgba(0x0a0518, 0.9), (k.light, 4.0)) };
            c.pill([-total / 2.0, -32.0, total, 64.0], 32.0, fill, Some(edge));
            avatar(c, &p.who, 34.0 - total / 2.0, 0.0, 26.0, WHITE);
            c.say(&p.who.name, 70.0 - total / 2.0, 13.0, Say { size: 36.0, align: Align::Left, max: 260.0, ..PLAIN });
            c.say(&p.note, total / 2.0 - 16.0, 14.0, Say { size: 38.0, fill: GOLD, align: Align::Right, edge: 0.14, ..LOUD });
            c.restore();
        }
    }

    fn hits(&self, c: &mut Canvas) {
        let Some(b) = &self.burst else { return };
        let k = b.age / BURST_LIFE;
        let at = self.chests[b.at];
        let x = mix(W / 2.0, at[0].clamp(240.0, W - 240.0), if b.huge { 0.2 } else { 0.34 });
        let y = if b.huge { 640.0 } else { (at[1] - 190.0).clamp(556.0, 640.0) };
        let s = if k < 0.14 { mix(1.9, 1.0, out(k / 0.14)) } else { 1.0 + k * 0.05 } * b.size;
        c.save();
        c.fade((1.0 - k) * 4.5);
        c.translate(x, y - k * 34.0);
        c.rotate(-0.09);
        c.scale(s, s);
        let (r, n) = if b.huge { ([400.0, 315.0], [17, 15]) } else { ([250.0, 196.0], [14, 12]) };
        c.shape(&starburst([0.0, -6.0], r[0], n[0], 0.68, 0.13), CORNER[b.side % 2].main, INK, 12.0);
        c.fill(&starburst([0.0, -6.0], r[1], n[1], 0.72, 0.5), rgb(0xfff7d6));
        let (size, max) = if b.huge { (150.0, 740.0) } else { (98.0, 430.0) };
        c.say(&b.label, 0.0, if b.sub.is_empty() { 26.0 } else { 10.0 }, Say { size, max, fill: GOLD, edge: 0.18, drop: 6.0, ..LOUD });
        if !b.sub.is_empty() {
            let (y, size, max) = if b.huge { (84.0, 60.0, 620.0) } else { (64.0, 46.0, 390.0) };
            c.say(&b.sub, 0.0, y, Say { size, max, edge: 0.22, ..LOUD });
        }
        c.restore();
    }

    /// The referee's count.
    fn count(&self, c: &mut Canvas, p: &PinView) {
        let part = p.total / 3.0;
        let gone = p.total - p.left;
        let n = ((gone / part) as u32 + 1).min(3);
        let k = gone % part / part;
        let s = mix(2.1, 1.0, out(k * 4.5));
        c.save();
        c.fade((1.0 - k) * 3.2);
        c.translate(540.0, 585.0);
        c.scale(s, s);
        c.say(&n.to_string(), 0.0, 120.0, Say { size: 400.0, fill: if n == 3 { rgb(0xff4a4a) } else { WHITE }, edge: 0.12, drop: 12.0, ..LOUD });
        c.restore();
    }

    fn special(&self, c: &mut Canvas) {
        let Some(q) = &self.cut else { return };
        let t = q.age;
        let k = &CORNER[q.side];
        let dir = if q.side == 0 { 1.0 } else { -1.0 };
        let (open, shut) = (out(t / 0.16), inn((t - 1.02) / 0.23));
        let h = 470.0 * open * (1.0 - shut);
        if h < 4.0 {
            return;
        }
        c.rect(0.0, 0.0, W, H, rgba(0x060212, 0.62 * open * (1.0 - shut)));
        c.save();
        c.translate(540.0, 690.0);
        c.rotate(-0.1 * dir);
        c.save();
        c.clip_rect(-1700.0, -h / 2.0, 3400.0, h);
        c.rect(-1700.0, -h / 2.0, 3400.0, h, Paint::Ramp([-700.0 * dir, 0.0], [700.0 * dir, 0.0], &[k.main, k.deep]));
        for i in 0..26usize {
            let y = -240.0 + (i * 19 + i * 37 % 11) as f32;
            let speed = 2600.0 + (i * 53 % 9) as f32 * 260.0;
            let len = 260.0 + (i * 71 % 7) as f32 * 90.0;
            let x = ((i * 397) as f32 + t * speed) % 2200.0 - 1100.0;
            let color = if i % 4 != 0 { fade(WHITE, 0.22) } else { fade(INK, 0.53) };
            c.rect(dir * x - if dir < 0.0 { len } else { 0.0 }, y, len, (5 + i % 3 * 3) as f32, color);
        }
        c.save();
        c.rotate(0.1 * dir);
        hero(c, q.id, q.side, mix(-900.0 * dir, -150.0 * dir, out(t / 0.26)) + t * 46.0 * dir, -16.0, 1.42);
        c.restore();
        c.restore();
        c.rect(-1700.0, -h / 2.0 - 9.0, 3400.0, 9.0, WHITE);
        c.rect(-1700.0, h / 2.0, 3400.0, 9.0, WHITE);
        c.restore();
        let s = if t < 0.42 { mix(2.4, 1.0, out((t - 0.2) / 0.18)) } else { 1.0 + (t - 0.42) * 0.05 };
        c.save();
        c.fade(unit((t - 0.2) * 12.0) * (1.0 - shut));
        c.translate(540.0, 905.0);
        c.rotate(-0.1 * dir);
        c.scale(s, s);
        c.say(&q.label, 0.0, 0.0, Say { size: 176.0, max: 980.0, fill: GOLD, edge: 0.15, drop: 10.0, ..LOUD });
        c.say(&q.by, 0.0, 84.0, Say { size: 58.0, max: 860.0, edge: 0.2, ..PLAIN });
        c.restore();
    }

    /// Red on top, blue below, split on a diagonal: the picks before the bell.
    fn versus(&mut self, c: &mut Canvas, m: &Model, t: f32) {
        const MID: f32 = 690.0;
        let [a, b] = m.ids;
        let open = out(t / 0.38);
        let sway = (t * 0.5).sin() * 26.0;
        c.save();
        c.save();
        c.clip(&[[0.0, 0.0], [W, 0.0], [W, MID - 95.0], [0.0, MID + 95.0]]);
        c.translate(-W * (1.0 - open), 0.0);
        rays(c, [0.0, 0.0, W, MID + 100.0], 0, [640.0, 350.0], t * 0.05, true);
        banner(c, a, 0, 48.0, 1.5, sway);
        c.rect(0.0, 0.0, W, 250.0, Paint::Ramp([0.0, 0.0], [0.0, 250.0], &[fade(INK, 0.91), fade(INK, 0.0)]));
        c.restore();
        c.save();
        c.clip(&[[0.0, MID + 95.0], [W, MID - 95.0], [W, H], [0.0, H]]);
        c.translate(W * (1.0 - open), 0.0);
        rays(c, [0.0, MID - 100.0, W, H - MID + 100.0], 1, [440.0, 930.0], -t * 0.05, true);
        banner(c, b, 1, 628.0, 1.5, -sway);
        c.rect(0.0, 1080.0, W, H - 1080.0, Paint::Ramp([0.0, 1080.0], [0.0, 1392.0], &[fade(INK, 0.0), fade(INK, 0.98)]));
        self.crowd(c, m);
        c.restore();
        c.fill(&[[-20.0, MID + 88.0], [W + 20.0, MID - 102.0], [W + 20.0, MID - 84.0], [-20.0, MID + 106.0]], WHITE);
        let n = out((t - 0.25) / 0.3);
        for i in 0..2 {
            let top = i == 0;
            c.save();
            c.fade(n);
            c.translate(if top { -70.0 } else { 70.0 } * (1.0 - n), 0.0);
            let (x, y) = if top { (24.0, 232.0) } else { (572.0, 780.0) };
            c.shape(&Canvas::slant(x, y, 470.0, 104.0, 14.0), CORNER[i].main, WHITE, 6.0);
            c.say(&format!("TYPE {}", COLORS[i]), if top { 262.0 } else { 812.0 }, y + 84.0, Say { size: 92.0, max: 430.0, edge: 0.14, ..LOUD });
            let name = if top { 566.0 } else { 1096.0 };
            c.say(&ROSTER[m.ids[i]].to_uppercase(), flip(i, 40.0), name, Say { size: 112.0, max: 640.0, align: toward(i), drop: 7.0, ..LOUD });
            let tone = if top { rgb(0xffe3e8) } else { rgb(0xdcefff) };
            c.say(&m.records[i], flip(i, 44.0), name + 50.0, Say { size: 42.0, align: toward(i), fill: tone, edge: 0.2, max: 520.0, ..PLAIN });
            c.restore();
        }
        let s = if t < 0.7 { mix(3.0, 1.0, out((t - 0.34) / 0.3)) } else { 1.0 + 0.02 * (t * 5.0).sin() };
        c.save();
        c.fade((t - 0.34) * 8.0);
        c.translate(540.0, MID);
        c.scale(s, s);
        c.rotate(-0.1);
        c.shape(&starburst([0.0, 0.0], 190.0, 15, 0.74, t * 0.12), GOLD, INK, 12.0);
        c.say("VS", 0.0, 48.0, Say { size: 150.0, fill: INK, edge: 0.0, ..LOUD });
        c.restore();
        // Who the chat is picking
        c.fade(n);
        let [p, q] = m.picks;
        let total = p + q;
        self.pick_bar = mix(self.pick_bar, if total > 0 { p as f32 / total as f32 } else { 0.5 }, 0.12);
        let (y, k) = (1196.0, self.pick_bar);
        c.shape(&Canvas::slant(44.0, y, 988.0, 74.0, 10.0), INK, WHITE, 4.0);
        let tones = [0, 1].map(|i| [CORNER[i].light, CORNER[i].main]);
        c.rect(50.0, y + 5.0, 976.0 * k, 64.0, Paint::Ramp([0.0, y], [0.0, y + 70.0], &tones[0]));
        c.rect(50.0 + 976.0 * k, y + 5.0, 976.0 * (1.0 - k), 64.0, Paint::Ramp([0.0, y], [0.0, y + 70.0], &tones[1]));
        if total > 0 {
            for i in 0..2 {
                c.say(&m.picks[i].to_string(), flip(i, 76.0), y + 57.0, Say { size: 56.0, align: toward(i), edge: 0.2, ..PLAIN });
            }
        }
        c.say(if total >= 3 { "PICKS ARE IN" } else { "PICK YOUR FIGHTER" }, 540.0, y + 55.0, Say { size: 50.0, edge: 0.22, ..PLAIN });
        c.say(&format!("{} · {}", m.round[0], m.round[1]).to_uppercase(), 540.0, 1330.0, Say { size: 46.0, fill: GOLD, edge: 0.2, max: 960.0, ..PLAIN });
        let bell = match m.bell {
            Some(s) if s > 0.0 => format!("BELL IN {}", s.ceil()),
            _ => format!("WAITING FOR 3 FANS · {} IN", m.picks[0] + m.picks[1]),
        };
        c.say(&bell, 540.0, 1392.0, Say { size: 54.0, edge: 0.2, ..PLAIN });
        c.restore();
        self.names(c, m);
        self.board(c, m, 1450.0);
    }

    /// The draw card: nobody called a move before the bell.
    fn draw_card(&mut self, c: &mut Canvas, m: &Model, r: &Outcome, q: f32) {
        c.save();
        c.rect(0.0, 340.0, W, H - 340.0, fade(INK, 0.84));
        self.crowd(c, m);
        c.restore();
        let s = mix(2.6, 1.0, out((q - 0.25) / 0.22));
        c.save();
        c.fade((q - 0.25) * 9.0);
        c.translate(540.0, 880.0);
        c.rotate(-0.04);
        c.scale(s, s);
        c.say("DRAW", 0.0, -70.0, Say { size: 176.0, max: 960.0, fill: GOLD, drop: 10.0, ..LOUD });
        c.say("TIME RAN OUT", 0.0, 92.0, Say { size: 78.0, max: 900.0, edge: 0.16, ..LOUD });
        c.restore();
        c.save();
        c.fade((q - 0.7) * 4.0);
        c.say("NO MOVE WAS CALLED", 540.0, 1120.0, Say { size: 56.0, edge: 0.2, max: 960.0, ..PLAIN });
        c.say("TYPE A MOVE TO FIGHT", 540.0, 1200.0, Say { size: 66.0, fill: GOLD, edge: 0.18, max: 960.0, ..PLAIN });
        c.restore();
        if let Some([a, b]) = r.next {
            c.save();
            c.fade((q - 1.3) * 3.0);
            let line = format!("RUN IT BACK: {} VS {}", ROSTER[a], ROSTER[b]).to_uppercase();
            c.say(&line, 540.0, 1300.0, Say { size: 48.0, fill: rgb(0xe9e4ff), edge: 0.2, max: 980.0, ..PLAIN });
            c.restore();
        }
        self.board(c, m, 1380.0);
    }

    fn winner(&mut self, c: &mut Canvas, m: &Model, r: &Outcome) {
        if self.won.map_or(true, |(key, _)| key != r.key) {
            self.won = Some((r.key, self.clock));
        }
        let q = self.clock - self.won.map_or(self.clock, |w| w.1);
        if r.draw {
            self.draw_card(c, m, r, q);
            return;
        }
        let open = 1600.0 * out(q / 0.35);
        c.save();
        c.save();
        c.clip(&[[0.0, 418.0], [W, 360.0], [W, 360.0 + open], [0.0, 418.0 + open]]);
        rays(c, [0.0, 340.0, W, 1040.0], r.side, [540.0, 640.0], q * 0.09, true);
        banner(c, m.ids[r.side], r.side, 404.0, 1.52, (q * 0.6).sin() * 18.0);
        c.rect(0.0, 820.0, W, H - 820.0, Paint::Ramp([0.0, 820.0], [0.0, 1176.0], &[fade(INK, 0.0), fade(INK, 0.98)]));
        self.crowd(c, m);
        c.restore();
        let s = mix(2.6, 1.0, out((q - 0.25) / 0.22));
        c.save();
        c.fade((q - 0.25) * 9.0);
        c.translate(540.0, 970.0);
        c.rotate(-0.05);
        c.scale(s, s);
        let (label, size) = if r.title { ("NEW CHAMPION", 104.0) } else { ("WINNER", 92.0) };
        c.say(label, 0.0, -84.0, Say { size, fill: GOLD, drop: 6.0, max: 900.0, ..LOUD });
        c.say(&r.name.to_uppercase(), 0.0, 44.0, Say { size: 150.0, max: 990.0, edge: 0.15, drop: 9.0, ..LOUD });
        c.restore();
        c.save();
        c.fade((q - 0.7) * 4.0);
        if let Some(p) = r.partner {
            c.say(&format!("WITH {}", p.to_uppercase()), 540.0, 1070.0, Say { size: 52.0, edge: 0.2, max: 900.0, ..PLAIN });
        }
        if let Some((who, score)) = &r.mvp {
            let total = capped(c, &who.name, 62.0, Font::Bold, 470.0) + 400.0;
            let left = 540.0 - total / 2.0;
            c.pill([left, 1104.0, total, 120.0], 60.0, rgba(0x0a0518, 0.93), Some((GOLD, 6.0)));
            avatar(c, who, left + 62.0, 1164.0, 46.0, GOLD);
            c.say("MVP", left + 128.0, 1186.0, Say { size: 70.0, fill: GOLD, align: Align::Left, edge: 0.12, ..LOUD });
            c.say(&who.name, left + 252.0, 1185.0, Say { size: 62.0, align: Align::Left, max: 470.0, ..PLAIN });
            c.say(&format!("{}", score.round()), left + total - 32.0, 1185.0, Say { size: 58.0, align: Align::Right, fill: GOLD, ..PLAIN });
        } else {
            c.say(if r.by_pin { "WINS BY PINFALL" } else { "WINS AT THE BELL" }, 540.0, 1176.0, Say { size: 52.0, edge: 0.2, max: 900.0, ..PLAIN });
        }
        c.restore();
        if let Some([a, b]) = r.next {
            c.save();
            c.fade((q - 1.3) * 3.0);
            let line = format!("NEXT: {} VS {}", ROSTER[a], ROSTER[b]).to_uppercase();
            c.say(&line, 540.0, 1300.0, Say { size: 48.0, fill: rgb(0xe9e4ff), edge: 0.2, max: 980.0, ..PLAIN });
            c.restore();
        }
        c.restore();
        self.board(c, m, 1380.0);
    }

    fn board(&self, c: &mut Canvas, m: &Model, y: f32) {
        if m.board.is_empty() {
            return;
        }
        c.save();
        c.fade(0.96);
        c.say("TOP FANS TONIGHT", 540.0, y + 38.0, Say { size: 44.0, fill: GOLD, edge: 0.2, ..PLAIN });
        for (i, (who, points)) in m.board.iter().take(3).enumerate() {
            let (x, y, s) = ([540.0, 214.0, 866.0][i], y + 128.0, if i == 0 { 1.0 } else { 0.86 });
            c.pill([x - 160.0 * s, y - 62.0 * s, 320.0 * s, 136.0 * s], 24.0, rgba(0x0d0824, 0.91), Some((if i == 0 { GOLD } else { rgb(0x6a5fc0) }, 4.0)));
            avatar(c, who, x - 104.0 * s, y + 6.0, 40.0 * s, if i == 0 { GOLD } else { WHITE });
            c.say(&who.name, x - 50.0 * s, y - 2.0, Say { size: 36.0 * s, align: Align::Left, max: 196.0 * s, ..PLAIN });
            c.say(&format!("{} PTS", points.round()), x - 50.0 * s, y + 44.0 * s, Say { size: 32.0 * s, align: Align::Left, fill: GOLD, ..PLAIN });
        }
        c.restore();
    }

    /// Shout-outs for follows, shares and new captains.
    fn lower(&self, c: &mut Canvas, m: &Model) {
        let Some(s) = self.shouts.first() else { return };
        let ready = m.phase == Phase::Ready;
        if s.age <= 0.0 || self.cut.is_some() || ready && self.clock - self.phase_at < 1.0 {
            return;
        }
        let k = out(s.age / 0.28) * (1.0 - inn((s.age - 2.55) / 0.3));
        let y = match m.phase {
            Phase::Ready => 1482.0,
            Phase::Running => 842.0,
            Phase::Result => 1424.0,
        };
        c.save();
        c.translate(-W * (1.0 - k), 0.0);
        c.shape(&Canvas::slant(40.0, y, 960.0, 112.0, 22.0), rgba(0x0a0518, 0.95), s.color, 6.0);
        avatar(c, &s.who, 122.0, y + 56.0, 42.0, s.color);
        c.say(&s.who.name, 184.0, y + 52.0, Say { size: 52.0, align: Align::Left, max: 780.0, ..PLAIN });
        c.say(&s.line.to_uppercase(), 184.0, y + 98.0, Say { size: 42.0, align: Align::Left, fill: s.color, max: 780.0, ..PLAIN });
        c.restore();
    }
}

fn heart(r: f32) -> Vec<P2> {
    let curves = [
        [[0.0, 0.9], [-1.5, -0.2], [-0.7, -1.15], [0.0, -0.35]],
        [[0.0, -0.35], [0.7, -1.15], [1.5, -0.2], [0.0, 0.9]],
    ];
    let mut p = Vec::with_capacity(20);
    for [a, b, c, d] in curves {
        for i in 0..10 {
            let t = i as f32 / 10.0;
            let u = 1.0 - t;
            p.push([0, 1].map(|k| r * (u * u * u * a[k] + 3.0 * u * u * t * b[k] + 3.0 * u * t * t * c[k] + t * t * t * d[k])));
        }
    }
    p
}
