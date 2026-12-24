// Ring Royale: arena music, effects and the announcer. The announcer is a recording. Everything
// else is synthesized once at startup, like the pack's other sounds, and mixed by one live desk
// that turns the music up with the fight and ducks it under the voice.
use crate::rng::Mulberry32;
use rodio::mixer::Mixer;
use rodio::{Decoder, Source};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::io::Cursor;
use std::num::NonZero;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

const RATE: usize = 48_000;
const HZ: f32 = RATE as f32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    Bell,
    Cheer,
    Blip,
    Join,
    Coin,
    Crown,
    Shout,
    Cut,
    Count,
    Hype,
    Slap,
    Dropkick,
    Bodyslam,
    Block,
    Heal,
    Reverse,
    Finisher,
    Save,
    Pin,
    Win,
    /// Entrance sting of each wrestler.
    Intro(usize),
}

impl Cue {
    const EFFECTS: [Cue; 20] = [
        Cue::Bell, Cue::Cheer, Cue::Blip, Cue::Join, Cue::Coin, Cue::Crown, Cue::Shout, Cue::Cut, Cue::Count, Cue::Hype,
        Cue::Slap, Cue::Dropkick, Cue::Bodyslam, Cue::Block, Cue::Heal, Cue::Reverse, Cue::Finisher, Cue::Save, Cue::Pin, Cue::Win,
    ];
}

/// Something the announcer can say. Most lines have a few takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Line {
    Welcome,
    Bell,
    Final,
    Cheer,
    Slap,
    Dropkick,
    Bodyslam,
    Block,
    Reverse,
    Heal,
    Finisher,
    Pin,
    Save,
    Win,
    Champion,
    Name(usize),
}

/// Start and length of every take in the recording, in seconds.
fn takes(line: Line) -> &'static [(f32, f32)] {
    const NAMES: [(f32, f32); 16] = [
        (66.19, 1.49), (67.90, 1.66), (69.78, 1.43), (71.43, 1.57), (73.22, 1.43), (74.87, 1.72), (76.81, 1.48), (78.51, 1.62),
        (80.35, 1.57), (82.14, 1.75), (84.11, 1.62), (85.95, 1.63), (87.80, 1.48), (89.50, 1.78), (91.50, 1.73), (93.45, 1.59),
    ];
    match line {
        Line::Welcome => &[(0.25, 1.94)],
        Line::Bell => &[(2.41, 1.31), (3.94, 1.60), (5.76, 1.59)],
        Line::Final => &[(7.57, 2.39)],
        Line::Cheer => &[(10.18, 1.64), (12.04, 1.70)],
        Line::Slap => &[(13.96, 1.24), (15.42, 1.44), (17.08, 1.32), (18.62, 1.47)],
        Line::Dropkick => &[(20.31, 0.97), (21.50, 1.70), (23.42, 1.51)],
        Line::Bodyslam => &[(25.15, 1.22), (26.59, 1.64), (28.45, 1.77)],
        Line::Block => &[(30.44, 0.68), (31.34, 1.52)],
        Line::Reverse => &[(33.08, 1.47), (34.77, 1.32)],
        Line::Heal => &[(36.31, 1.56), (38.09, 1.59)],
        Line::Finisher => &[(39.90, 1.31), (41.43, 1.42), (43.07, 1.54)],
        Line::Pin => &[(44.83, 1.34), (46.39, 1.53), (48.14, 1.26)],
        Line::Save => &[(49.62, 1.62), (51.46, 1.85), (53.53, 1.65)],
        Line::Win => &[(55.40, 1.53), (57.15, 1.61), (58.98, 1.75)],
        Line::Champion => &[(60.95, 2.33), (63.50, 2.47)],
        Line::Name(i) => std::slice::from_ref(&NAMES[i % 16]),
    }
}

/// How the music and the crowd sit for each part of a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Rest,
    Fight,
    Hot,
    Pin,
    Win,
}

impl Mood {
    /// Drums, bass, bell, lift, danger and crowd.
    fn levels(self) -> [f32; 6] {
        match self {
            Mood::Rest => [0.34, 0.2, 0.7, 0.0, 0.0, 0.55],
            Mood::Fight => [0.95, 0.3, 0.8, 0.0, 0.0, 0.62],
            Mood::Hot => [1.0, 0.32, 0.85, 1.7, 0.0, 0.95],
            Mood::Pin => [0.0, 0.0, 0.0, 0.0, 0.95, 0.8],
            Mood::Win => [0.8, 0.28, 0.9, 1.8, 0.0, 1.1],
        }
    }
}

// ---- synthesis -----------------------------------------------------------------------------------

fn note(n: f32) -> f32 {
    440.0 * 2f32.powf((n - 69.0) / 12.0)
}

#[derive(Clone, Copy, PartialEq)]
enum Wave {
    Sine,
    Triangle,
    Square,
    Saw,
}

impl Wave {
    /// One sample at `x` cycles. `step` is cycles per sample, used to soften the hard edges.
    fn at(self, x: f32, step: f32) -> f32 {
        // Rounds off a jump so it does not alias.
        let edge = |x: f32| {
            let x = x.rem_euclid(1.0);
            if x < step {
                let k = x / step;
                k + k - k * k - 1.0
            } else if x > 1.0 - step {
                let k = (x - 1.0) / step;
                k * k + k + k + 1.0
            } else {
                0.0
            }
        };
        match self {
            Wave::Sine => (x * TAU).sin(),
            Wave::Triangle => 1.0 - 4.0 * ((x + 0.25).rem_euclid(1.0) - 0.5).abs(),
            Wave::Square => 0.85 * (if x.rem_euclid(1.0) < 0.5 { 1.0 } else { -1.0 } + edge(x) - edge(x + 0.5)),
            Wave::Saw => 0.85 * (2.0 * (x + 0.5).rem_euclid(1.0) - 1.0 - edge(x + 0.5)),
        }
    }
}

#[derive(Clone, Copy)]
enum Pass {
    Low,
    High,
    Band,
}

/// Second-order filter. `q` is a resonance in decibels for low and high pass, and a width for band pass.
#[derive(Clone, Copy, Default)]
struct Filter {
    c: [f32; 5],
    s: [f32; 2],
}

impl Filter {
    fn new(kind: Pass, f: f32, q: f32) -> Self {
        let mut n = Self::default();
        n.tune(kind, f, q);
        n
    }

    fn tune(&mut self, kind: Pass, f: f32, q: f32) {
        let w = TAU * (f / HZ).min(0.499);
        let (sin, cos) = w.sin_cos();
        let alpha = sin / 2.0 / if matches!(kind, Pass::Band) { q } else { 10f32.powf(q / 20.0) };
        let b = match kind {
            Pass::Low => [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0],
            Pass::High => [(1.0 + cos) / 2.0, -1.0 - cos, (1.0 + cos) / 2.0],
            Pass::Band => [alpha, 0.0, -alpha],
        };
        let a = 1.0 + alpha;
        self.c = [b[0] / a, b[1] / a, b[2] / a, -2.0 * cos / a, (1.0 - alpha) / a];
    }

    fn run(&mut self, x: f32) -> f32 {
        let [b0, b1, b2, a1, a2] = self.c;
        let y = b0 * x + self.s[0];
        self.s = [b1 * x - a1 * y + self.s[1], b2 * x - a2 * y];
        y
    }
}

/// Fast rise, then a fade that sounds even to the ear.
fn swell(t: f32, length: f32, level: f32, attack: f32) -> f32 {
    if t < attack {
        1e-4 + (level - 1e-4) * t / attack
    } else if t < length {
        level * (1e-4 / level).powf((t - attack) / (length - attack))
    } else {
        1e-4
    }
}

/// Glides from one pitch to another and stays there.
fn glide(from: f32, to: f32, t: f32, time: f32) -> f32 {
    from * (to / from).powf((t / time).min(1.0))
}

struct Tone {
    f: f32,
    to: f32,
    length: f32,
    level: f32,
    wave: Wave,
    attack: f32,
    /// Share of the length the pitch takes to arrive.
    bend: f32,
}

struct Track {
    out: Vec<f32>,
    noise: Arc<[f32]>,
    rng: Mulberry32,
}

impl Track {
    fn new(noise: Arc<[f32]>, seed: u32) -> Self {
        Self { out: Vec::new(), noise, rng: Mulberry32::new(seed) }
    }

    fn mix(&mut self, at: f32, length: f32, mut voice: impl FnMut(f32) -> f32) {
        let start = (at * HZ).round() as usize;
        let n = (length * HZ) as usize;
        if self.out.len() < start + n {
            self.out.resize(start + n, 0.0);
        }
        for (i, v) in self.out[start..start + n].iter_mut().enumerate() {
            *v += voice(i as f32 / HZ);
        }
    }

    fn play(&mut self, at: f32, o: Tone) {
        let mut x = 0.0f32;
        self.mix(at, o.length + 0.01, |t| {
            let step = glide(o.f, o.to, t, o.length * o.bend) / HZ;
            let v = o.wave.at(x, step) * swell(t, o.length, o.level, o.attack);
            x = (x + step).fract();
            v
        });
    }

    fn tone(&mut self, at: f32, [f, to]: [f32; 2], length: f32, level: f32, wave: Wave, attack: f32) {
        self.play(at, Tone { f, to, length, level, wave, attack, bend: 0.8 });
    }

    /// Filtered noise that sweeps from one pitch to another.
    fn rush(&mut self, at: f32, [f, to]: [f32; 2], length: f32, level: f32, q: f32, attack: f32) {
        let noise = self.noise.clone();
        let from = (self.rng.next_f64() * 0.36 * RATE as f64) as usize;
        let mut filter = Filter::new(Pass::Band, f, q);
        let mut i = 0usize;
        self.mix(at, length + 0.01, |t| {
            if i % 16 == 0 {
                filter.tune(Pass::Band, glide(f, to, t, length), q);
            }
            i += 1;
            filter.run(noise[(from + i) % noise.len()]) * swell(t, length, level, attack)
        });
    }

    fn crowd(&mut self, at: f32, v: f32) {
        self.rush(at, [395.0, 620.0], 1.65, 0.23 * v, 1.3, 0.26);
        self.rush(at + 0.06, [1380.0, 815.0], 1.45, 0.115 * v, 0.7, 0.22);
        self.rush(at + 0.17, [2800.0, 2100.0], 0.96, 0.042 * v, 0.9, 0.24);
        self.tone(at + 0.20, [1160.0, 1350.0], 0.53, 0.014 * v, Wave::Sine, 0.15);
        self.tone(at + 0.29, [1220.0, 1010.0], 0.59, 0.008 * v, Wave::Sine, 0.14);
    }

    fn bell(&mut self, at: f32) {
        // Uneven partials make it ring like a bell and not like a keyboard.
        for (f, d, v) in [(556.0, 1.55, 0.19), (827.0, 1.15, 0.085), (1290.0, 1.44, 0.059), (1888.0, 0.88, 0.055), (2853.0, 0.63, 0.038), (3907.0, 0.37, 0.02)] {
            self.tone(at, [f, f * 0.998], d, v, Wave::Sine, 0.006);
        }
        self.rush(at, [4100.0, 900.0], 0.125, 0.18, 1.65, 0.004);
    }

    fn thud(&mut self, at: f32, v: f32) {
        self.tone(at, [155.0, 39.0], 0.47, 0.50 * v, Wave::Sine, 0.003);
        self.tone(at, [209.0, 64.0], 0.245, 0.17 * v, Wave::Triangle, 0.006);
        self.rush(at, [970.0, 160.0], 0.31, 0.50 * v, 1.0, 0.004);
        self.rush(at, [3400.0, 1100.0], 0.137, 0.19 * v, 1.4, 0.004);
        self.rush(at + 0.03, [216.0, 130.0], 0.58, 0.29 * v, 0.7, 0.004);
    }

    fn chime(&mut self, at: f32, n: f32, v: f32, d: f32) {
        self.tone(at, [note(n); 2], d, v, Wave::Triangle, 0.006);
        self.tone(at + 0.012, [note(n + 12.0); 2], d * 0.85, v * 0.42, Wave::Sine, 0.006);
    }

    fn chimes(&mut self, at: f32, notes: &[i32], gap: f32, v: f32, d: f32) {
        for (j, n) in notes.iter().enumerate() {
            self.chime(at + j as f32 * gap, *n as f32, v, d);
        }
    }

    fn effect(&mut self, cue: Cue) {
        const QUICK: f32 = 0.004;
        match cue {
            Cue::Bell => self.bell(0.0),
            Cue::Cheer => self.crowd(0.0, 0.46),
            Cue::Blip => self.tone(0.0, [880.0, 1320.0], 0.07, 0.045, Wave::Sine, 0.006),
            Cue::Join => {
                self.chime(0.0, 76.0, 0.07, 0.2);
                self.chime(0.06, 83.0, 0.08, 0.25);
            }
            Cue::Coin => {
                self.chime(0.0, 83.0, 0.09, 0.43);
                self.chime(0.075, 88.0, 0.105, 0.43);
            }
            Cue::Crown => self.chimes(0.0, &[72, 76, 79, 84], 0.055, 0.085, 0.36),
            Cue::Shout => {
                self.chimes(0.0, &[67, 71, 74, 79], 0.06, 0.09, 0.5);
                self.crowd(0.05, 0.6);
            }
            Cue::Cut => {
                self.rush(0.0, [300.0, 5200.0], 0.34, 0.34, 0.8, 0.2);
                self.tone(0.16, [70.0, 46.0], 0.6, 0.4, Wave::Saw, 0.01);
                self.rush(0.2, [5200.0, 500.0], 0.4, 0.3, 0.9, QUICK);
            }
            Cue::Count => {
                self.thud(0.0, 0.9);
                self.tone(0.02, [98.0, 49.0], 0.3, 0.3, Wave::Triangle, 0.006);
            }
            Cue::Hype => {
                self.tone(0.0, [110.0, 880.0], 0.9, 0.12, Wave::Saw, 0.5);
                self.rush(0.0, [400.0, 6000.0], 0.95, 0.26, 0.7, 0.7);
                self.thud(0.92, 1.2);
                self.crowd(0.86, 1.3);
            }
            Cue::Slap => {
                self.rush(0.0, [1220.0, 3770.0], 0.135, 0.25, 1.0, 0.05);
                self.rush(0.075, [3250.0, 740.0], 0.146, 0.43, 1.2, QUICK);
                self.tone(0.074, [351.0, 93.0], 0.15, 0.26, Wave::Triangle, 0.006);
            }
            Cue::Dropkick => {
                self.rush(0.0, [580.0, 3650.0], 0.28, 0.29, 0.8, 0.12);
                self.thud(0.21, 0.78);
                self.thud(0.27, 0.53);
                self.crowd(0.26, 0.34);
            }
            Cue::Bodyslam => {
                self.rush(0.0, [470.0, 1350.0], 0.36, 0.21, 1.0, 0.16);
                self.tone(0.09, [242.0, 55.0], 0.36, 0.13, Wave::Triangle, 0.07);
                self.thud(0.39, 1.3);
                self.crowd(0.4, 0.72);
            }
            Cue::Block => {
                self.thud(0.04, 0.5);
                self.rush(0.045, [1660.0, 900.0], 0.12, 0.16, 1.0, QUICK);
                for f in [368.0, 502.0, 811.0] {
                    self.tone(0.04, [f, f * 0.95], 0.26, 0.074, Wave::Sine, 0.006);
                }
            }
            Cue::Heal => {
                self.chimes(0.0, &[60, 67, 72, 76, 79], 0.07, 0.096, 0.56);
                self.rush(0.0, [640.0, 2210.0], 0.83, 0.072, 1.0, 0.26);
            }
            Cue::Reverse => {
                self.rush(0.0, [2470.0, 325.0], 0.21, 0.23, 0.85, 0.066);
                self.rush(0.16, [340.0, 2560.0], 0.29, 0.23, 0.9, 0.1);
                self.thud(0.36, 0.98);
            }
            Cue::Finisher => {
                self.thud(0.0, 1.45);
                self.thud(0.12, 0.8);
                self.rush(0.0, [183.0, 2170.0], 0.5, 0.3, 0.85, 0.05);
                self.crowd(0.1, 1.2);
            }
            Cue::Save => {
                self.thud(0.0, 0.64);
                self.chimes(0.0, &[60, 65, 72, 77], 0.057, 0.10, 0.43);
                self.crowd(0.08, 1.1);
            }
            Cue::Pin => {
                self.thud(0.13, 0.58);
                self.crowd(0.08, 0.52);
            }
            Cue::Win => {
                for k in 0..3 {
                    self.bell(k as f32 * 0.33);
                }
                self.crowd(0.31, 1.22);
                self.chimes(0.95, &[48, 55, 60, 64, 67], 0.098, 0.16, 0.65);
                self.chime(1.44, 72.0, 0.16, 1.25);
            }
            Cue::Intro(i) => self.intro(i),
        }
    }

    /// Short entrance theme: root note, seconds per beat, sound and melody.
    fn intro(&mut self, i: usize) {
        const REST: i32 = 99;
        use Wave::*;
        let (root, beat, wave, melody): (f32, f32, Wave, &[i32]) = match i {
            0 => (42.0, 0.165, Saw, &[0, 0, 7, 0, 10, 7, 3, 0]),
            1 => (55.0, 0.14, Triangle, &[0, 7, 12, 16, 14, 12, 7, 12, 19]),
            2 => (45.0, 0.18, Square, &[0, 3, 0, 6, 7, REST, 3, 0]),
            3 => (50.0, 0.15, Triangle, &[0, 7, 12, 7, 4, 2, 0, 4, 7]),
            4 => (49.0, 0.137, Saw, &[0, 1, 5, 1, 0, 7, 8, 7, 0]),
            5 => (48.0, 0.16, Square, &[0, 0, REST, 12, 10, 7, 3, 5, 0]),
            6 => (57.0, 0.165, Sine, &[0, 7, 14, 12, 9, 7, 12, 19]),
            7 => (53.0, 0.115, Triangle, &[0, 4, 7, 12, 9, 7, 5, 4, 2, 4, 7, 12]),
            8 => (46.0, 0.2, Saw, &[0, 7, 12, 15, REST, 14, 12]),
            9 => (43.0, 0.145, Square, &[0, 3, 5, 7, REST, 10, 12, 10, 7]),
            10 => (41.0, 0.20, Sine, &[12, 10, 7, 3, 6, 1, 0]),
            11 => (47.0, 0.125, Saw, &[0, 0, 3, 0, 5, 5, 7, 7, 10, 12]),
            12 => (52.0, 0.185, Sine, &[0, 3, 7, 11, 12, 8, 7, 0]),
            13 => (44.0, 0.17, Triangle, &[0, 7, 0, 12, 7, 12, 16, 19]),
            14 => (51.0, 0.116, Square, &[0, 5, 7, 12, 10, 12, 14, 17, 19, 12]),
            _ => (54.0, 0.15, Triangle, &[0, 2, 3, 7, 8, 12, 8, 7, 0]),
        };
        let level = if matches!(wave, Square | Saw) { 0.079 } else { 0.18 };
        for (j, n) in melody.iter().enumerate() {
            let (t, tail) = (j as f32 * beat, j + 1 == melody.len());
            if *n != REST {
                let n = root + *n as f32;
                self.tone(t, [note(n + 12.0); 2], if tail { 0.75 } else { beat * 2.1 }, level, wave, 0.006);
                self.tone(t + 0.01, [note(n + 19.0); 2], if tail { 0.66 } else { beat * 1.8 }, 0.052, Sine, 0.006);
            }
            if j % 4 == 0 || tail {
                self.tone(t, [130.0, 42.0], 0.26, 0.32, Sine, 0.006);
                self.tone(t, [note(root - 5.0); 2], 0.37, 0.22, Triangle, 0.006);
            } else if j % 4 == 2 {
                self.rush(t, [1600.0, 680.0], 0.145, 0.155, 0.85, 0.004);
            } else {
                self.rush(t, [6100.0, 3300.0], 0.078, 0.078, 1.0, 0.004);
            }
        }
        self.crowd(0.0, 0.56);
    }
}

/// The music: one 8 bar loop at 138 beats a minute in five layers that stay in step.
const STEP: f32 = 60.0 / 138.0 / 4.0;
const BARS: usize = 8;
const LOOP: usize = (60.0 / 138.0 * 4.0 * BARS as f64 * RATE as f64) as usize;
const ROOTS: [f32; BARS] = [29.0, 29.0, 25.0, 27.0, 29.0, 29.0, 32.0, 27.0];

fn beat_at(bar: usize, step: usize) -> f32 {
    (bar * 16 + step) as f32 * STEP
}

/// Short burst of noise through a fixed filter: drums, hats and shakers.
fn brush(k: &mut Track, at: f32, length: f32, level: f32, kind: Pass, [f, q]: [f32; 2], attack: f32) {
    let noise = k.noise.clone();
    let mut filter = Filter::new(kind, f, q);
    let mut i = (at * 7.3 % 0.8 * HZ) as usize;
    k.mix(at, length + 0.02, |t| {
        i += 1;
        filter.run(noise[i % noise.len()]) * swell(t, length, level, attack)
    });
}

/// Drum hit with a falling pitch.
fn drum(k: &mut Track, at: f32, wave: Wave, [f, to]: [f32; 2], length: f32, level: f32) {
    k.play(at, Tone { f, to, length, level, wave, attack: 0.003, bend: 0.65 });
}

fn drums(k: &mut Track) {
    const SNAP: f32 = 0.003;
    for b in 0..BARS {
        for s in [0, 6, 10, 13].into_iter().take(if b % 4 == 3 { 4 } else { 3 }) {
            drum(k, beat_at(b, s), Wave::Sine, [165.0, 42.0], 0.32, 0.95);
            brush(k, beat_at(b, s), 0.03, 0.35, Pass::Band, [2600.0, 0.8], SNAP);
        }
        for s in [4, 12] {
            brush(k, beat_at(b, s), 0.19, 0.62, Pass::Band, [1750.0, 0.75], SNAP);
            brush(k, beat_at(b, s) + 0.012, 0.12, 0.34, Pass::High, [4200.0, 0.5], SNAP);
            drum(k, beat_at(b, s), Wave::Triangle, [215.0, 130.0], 0.12, 0.3);
        }
        for s in (0..16).step_by(2) {
            brush(k, beat_at(b, s), 0.045, if s % 4 == 2 { 0.2 } else { 0.11 }, Pass::High, [7600.0, 0.7], SNAP);
        }
    }
}

fn bass(k: &mut Track) {
    for (b, root) in ROOTS.iter().enumerate() {
        for (s, steps) in [(0, 5.0), (6, 3.0), (10, 5.0)] {
            let (length, f) = (steps * STEP, note(root + 12.0));
            let (mut x, mut y) = (0.0f32, 0.0f32);
            k.mix(beat_at(b, s), length, |t| {
                let level = if t < 0.006 { 0.8 * t / 0.006 } else { 0.8 * (1.25e-4f32).powf(((t / length - 0.55) / 0.45).max(0.0)) };
                x = (x + glide(f * 1.5, f, t, length * 0.7) / HZ).fract();
                y = (y + f * 2.0 / HZ).fract();
                (Wave::Sine.at(x, 0.0) + Wave::Triangle.at(y, 0.0)) * level
            });
        }
    }
    // Drive the notes into a soft clip, then take the edge off.
    let mut low = Filter::new(Pass::Low, 760.0, 1.0);
    for v in &mut k.out {
        *v = 0.5 * low.run((v.clamp(-1.0, 1.0) * 3.4).tanh());
    }
}

fn bells(k: &mut Track) {
    const RIFF: [&[(usize, f32)]; 4] = [
        &[(0, 0.0), (3, 0.0), (6, 3.0), (8, 0.0), (11, 7.0), (14, 5.0)],
        &[(0, 3.0), (3, 3.0), (6, 5.0), (8, 3.0), (11, 0.0), (14, -2.0)],
        &[(0, 0.0), (3, 0.0), (6, 3.0), (8, 0.0), (11, 8.0), (14, 7.0)],
        &[(0, 5.0), (3, 5.0), (6, 3.0), (8, 2.0), (11, -1.0), (13, 0.0), (14, 2.0)],
    ];
    for b in 0..BARS {
        for (s, n) in RIFF[b % 4] {
            let f = note(77.0 + n);
            let mut band = Filter::new(Pass::Band, f * 1.9, 0.9);
            let (mut x, mut y) = (0.0f32, 0.0f32);
            let (sx, sy) = (f / HZ, f * 1.504 / HZ);
            k.mix(beat_at(b, *s), 0.23, |t| {
                let v = band.run(Wave::Square.at(x, sx) + Wave::Square.at(y, sy)) * swell(t, 0.23, 0.34, 0.002);
                x = (x + sx).fract();
                y = (y + sy).fract();
                v
            });
        }
    }
}

fn lift(k: &mut Track) {
    for (b, root) in ROOTS.iter().enumerate() {
        for s in 0..16 {
            let step = note(root + 36.0 + [0.0, 7.0, 12.0, 15.0, 12.0, 7.0, 12.0, 19.0][s % 8]) / HZ;
            let mut low = Filter::new(Pass::Low, 1500.0 + 900.0 * ((b * 16 + s) as f32 / 20.0).sin(), 1.0);
            let mut x = 0.0f32;
            k.mix(beat_at(b, s), STEP * 1.5, |t| {
                let v = low.run(Wave::Saw.at(x, step)) * swell(t, STEP * 1.5, 0.13, 0.003);
                x = (x + step).fract();
                v
            });
            if s % 2 == 1 {
                brush(k, beat_at(b, s), 0.03, 0.1, Pass::High, [9000.0, 0.7], 0.003);
            }
        }
        for s in [2, 10] {
            brush(k, beat_at(b, s), 0.16, 0.17, Pass::High, [6800.0, 0.6], 0.003);
        }
    }
}

/// Heartbeat and a rising drone for pins.
fn danger(k: &mut Track) {
    for n in 0..BARS * 2 {
        let t = beat_at(0, n * 8);
        drum(k, t, Wave::Sine, [92.0, 40.0], 0.22, 0.9);
        drum(k, t + 0.19, Wave::Sine, [84.0, 38.0], 0.2, 0.6);
    }
    for b in (0..BARS).step_by(2) {
        let length = 32.0 * STEP;
        let steps = [41.0, 42.0, 47.98].map(|n| note(n) / HZ);
        let mut x = [0.0f32; 3];
        let mut low = Filter::new(Pass::Low, 260.0, 1.0);
        let mut i = 0usize;
        k.mix(beat_at(b, 0), length - 0.01, |t| {
            if i % 32 == 0 {
                low.tune(Pass::Low, 260.0 + 1240.0 * (t / length / 0.96).min(1.0), 1.0);
            }
            i += 1;
            let mut v = 0.0;
            for (x, step) in x.iter_mut().zip(steps) {
                v += Wave::Saw.at(*x, step);
                *x = (*x + step).fract();
            }
            let q = t / length;
            low.run(v) * if q < 0.94 { 0.02 + 0.22 * q / 0.94 } else { 0.24 * (1.0 - q) / 0.06 }
        });
        brush(k, beat_at(b, 0), length - 0.02, 0.05, Pass::Band, [900.0, 0.6], length * 0.8);
    }
}

type Clip = Arc<[i16]>;

fn pack(v: &[f32]) -> Clip {
    v.iter().map(|s| (s.clamp(-1.0, 1.0) * 32767.0) as i16).collect()
}

/// Every sound of the game, ready to play.
pub struct Bank {
    cues: HashMap<Cue, Clip>,
    layers: [Clip; 5],
    voice: Clip,
    noise: Arc<[f32]>,
}

impl Bank {
    pub fn render() -> Self {
        let mut r = Mulberry32::new(2026);
        let noise: Arc<[f32]> = (0..RATE * 12 / 5).map(|_| r.next_f64() as f32 * 2.0 - 1.0).collect();
        let cues = Cue::EFFECTS
            .into_iter()
            .chain((0..16).map(Cue::Intro))
            .enumerate()
            .map(|(i, cue)| {
                let mut t = Track::new(noise.clone(), 100 + i as u32);
                t.effect(cue);
                // Leave headroom: the loudest hits pass full scale before they reach the desk.
                for v in &mut t.out {
                    *v *= 0.5;
                }
                (cue, pack(&t.out))
            })
            .collect();
        let layers = [drums, bass, bells, lift, danger].map(|part| {
            let mut t = Track::new(noise.clone(), 1);
            part(&mut t);
            t.out.resize(LOOP, 0.0);
            for v in &mut t.out {
                *v *= 0.5;
            }
            pack(&t.out)
        });
        let voice = Decoder::new(Cursor::new(include_bytes!("../../assets/ring/announcer.mp3").as_slice()))
            .map(|d| {
                let each = d.channels().get() as usize;
                let all: Vec<f32> = d.collect();
                pack(&all.chunks(each).map(|c| c.iter().sum::<f32>() / each as f32).collect::<Vec<_>>())
            })
            .unwrap_or_default();
        Self { cues, layers, voice, noise }
    }
}

// ---- live mix ------------------------------------------------------------------------------------

enum Message {
    On(bool),
    Mood([f32; 6], f32),
    Play(Clip),
    /// Takes to read out: start and length in samples, with a delay from now.
    Speak(Vec<(usize, usize, usize)>),
    Hush,
}

struct Shot {
    clip: Clip,
    at: usize,
}

struct Voice {
    from: usize,
    length: usize,
    wait: usize,
    at: usize,
    level: f32,
    stop: bool,
}

/// Mixes everything for the sound card, a small block at a time.
struct Desk {
    bank: Arc<Bank>,
    inbox: Receiver<Message>,
    out_level: f32,
    music: f32,
    speech: f32,
    on: bool,
    gate: f32,
    at: usize,
    faders: [f32; 6],
    levels: [f32; 6],
    pull: f32,
    murmur: [Filter; 2],
    shots: Vec<Shot>,
    voices: Vec<Voice>,
    duck: f32,
    squash: Compressor,
    block: [f32; 128],
    next: usize,
}

/// How far a fader moves in one sample on its way to a target.
fn ease(seconds: f32) -> f32 {
    1.0 - (-1.0 / (seconds * HZ)).exp()
}

impl Desk {
    fn new(bank: Arc<Bank>, inbox: Receiver<Message>, out_level: f32, music: f32, speech: f32) -> Self {
        Self {
            bank,
            inbox,
            out_level,
            music,
            speech,
            on: false,
            gate: 0.0,
            at: 0,
            faders: [0.0; 6],
            levels: Mood::Rest.levels(),
            pull: ease(0.35),
            murmur: [Filter::new(Pass::Band, 520.0, 0.6), Filter::new(Pass::Low, 1500.0, 1.0)],
            shots: Vec::new(),
            voices: Vec::new(),
            duck: 1.0,
            squash: Compressor::new(),
            block: [0.0; 128],
            next: 128,
        }
    }

    fn read_messages(&mut self) {
        while let Ok(m) = self.inbox.try_recv() {
            match m {
                Message::On(on) => {
                    if on && !self.on {
                        (self.at, self.faders) = (0, [0.0; 6]);
                        self.shots.clear();
                        self.voices.clear();
                    }
                    self.on = on;
                }
                Message::Mood(levels, seconds) => (self.levels, self.pull) = (levels, ease(seconds)),
                Message::Play(clip) => self.shots.push(Shot { clip, at: 0 }),
                Message::Speak(takes) => {
                    let room = self.bank.voice.len();
                    self.voices.extend(takes.into_iter().filter(|(from, length, _)| from + length <= room).map(|(from, length, wait)| Voice { from, length, wait, at: 0, level: 1.0, stop: false }));
                }
                Message::Hush => self.voices.iter_mut().for_each(|v| v.stop = true),
            }
        }
    }

    fn fill(&mut self) {
        self.read_messages();
        self.next = 0;
        self.block.fill(0.0);
        if !self.on && self.gate < 1e-4 {
            self.gate = 0.0;
            return;
        }
        let (open, down, up, stop) = (ease(0.02), ease(0.042), ease(0.13), ease(0.006));
        let target = if self.on { 1.0 } else { 0.0 };
        const SCALE: f32 = 2.0 / 32767.0;
        for i in 0..self.block.len() {
            for (f, l) in self.faders.iter_mut().zip(self.levels) {
                *f += (l - *f) * self.pull;
            }
            let beat = self.at % LOOP;
            let music: f32 = self.bank.layers.iter().zip(self.faders).map(|(l, f)| l[beat] as f32 * f).sum::<f32>() * SCALE;
            let hiss = self.bank.noise[self.at % self.bank.noise.len()];
            let [a, b] = &mut self.murmur;
            let stands = b.run(a.run(hiss)) * (0.15 + 0.05 * (self.at as f32 / HZ * 0.17 * TAU).sin()) * self.faders[5];
            let mut bed = music * self.music * 0.9 + stands;
            for s in &mut self.shots {
                if let Some(v) = s.clip.get(s.at) {
                    bed += *v as f32 * SCALE;
                }
                s.at += 1;
            }
            let mut speech = 0.0;
            for v in &mut self.voices {
                if v.stop {
                    v.level -= v.level * stop;
                }
                if v.wait > 0 {
                    v.wait -= 1;
                } else if v.at < v.length {
                    let edge = (v.at as f32 / 288.0).min((v.length - v.at) as f32 / 864.0).min(1.0);
                    speech += self.bank.voice[v.from + v.at] as f32 / 32767.0 * edge * v.level;
                    v.at += 1;
                }
            }
            let talking = self.voices.iter().any(|v| !v.stop && v.at < v.length);
            self.duck += if talking { (0.52 - self.duck) * down } else { (1.0 - self.duck) * up };
            self.gate += (target - self.gate) * open;
            let mix = self.squash.run((bed * self.duck + speech * self.speech) * 0.64);
            self.block[i] = (mix * self.gate * self.out_level).clamp(-1.0, 1.0);
            self.at += 1;
        }
        self.shots.retain(|s| s.at < s.clip.len());
        self.voices.retain(|v| v.at < v.length && v.level > 1e-3);
    }
}

impl Iterator for Desk {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.next >= self.block.len() {
            self.fill();
        }
        self.next += 1;
        Some(self.block[self.next - 1])
    }
}

impl Source for Desk {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        NonZero::new(1).expect("one channel")
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        NonZero::new(RATE as u32).expect("fixed rate")
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        None
    }
}

fn decibels(x: f32) -> f32 {
    20.0 * x.max(1e-9).log10()
}
fn linear(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Keeps the show at an even level: threshold -18 dB, 12 dB knee, 6 to 1, 6 ms attack and an
/// adaptive release of about 170 ms, plus make-up gain.
struct Compressor {
    knee: f32,
    makeup: f32,
    release: [f32; 5],
    /// Sound waits here for 6 ms so the gain is already down when a hit arrives.
    line: [f32; 288],
    at: usize,
    detector: f32,
    gain: f32,
    worst: f32,
    wanted: f32,
    rate: f32,
}

const THRESHOLD: f32 = -18.0;
const KNEE: f32 = 12.0;
const SLOPE: f32 = 1.0 / 6.0;

impl Compressor {
    fn new() -> Self {
        let knee_end = linear(THRESHOLD + KNEE);
        let slope = |k: f32| {
            let (a, b) = (knee_end, knee_end * 1.001);
            (decibels(Self::bend(b, k)) - decibels(Self::bend(a, k))) / (decibels(b) - decibels(a))
        };
        let (mut low, mut high, mut k) = (0.1f32, 10_000.0f32, 5.0f32);
        for _ in 0..15 {
            if slope(k) < SLOPE {
                high = k;
            } else {
                low = k;
            }
            k = (low * high).sqrt();
        }
        // Release time against depth: a curve through 9, 16, 42 and 98 percent of 170 ms.
        let y = [0.09, 0.16, 0.42, 0.98].map(|z| z * 0.17 * HZ);
        let fit = |c: [f32; 4]| c.iter().zip(y).map(|(c, y)| c * y).sum::<f32>();
        let release = [
            y[0],
            fit([-1.578_832, 2.330_583_7, -0.914_119_4, 0.162_367_75]),
            fit([0.533_414_3, -1.272_736_8, 0.925_885_6, -0.186_563_1]),
            fit([0.087_834_63, -0.169_416_3, 0.085_880_58, -0.004_298_914]),
            fit([-0.042_416_883, 0.111_569_38, -0.097_646_76, 0.028_494_263]),
        ];
        let mut c = Self { knee: k, makeup: 1.0, release, line: [0.0; 288], at: 0, detector: 1.0, gain: 1.0, worst: -1.0, wanted: 1.0, rate: 1.0 };
        c.makeup = (1.0 / c.curve(1.0)).powf(0.6);
        c
    }

    fn bend(x: f32, k: f32) -> f32 {
        let t = linear(THRESHOLD);
        if x < t { x } else { t + (1.0 - (-k * (x - t)).exp()) / k }
    }

    fn curve(&self, x: f32) -> f32 {
        let end = linear(THRESHOLD + KNEE);
        if x < end {
            Self::bend(x, self.knee)
        } else {
            linear(decibels(Self::bend(end, self.knee)) + SLOPE * (decibels(x) - THRESHOLD - KNEE))
        }
    }

    /// Picks the next stretch of gain change from how far off the level is.
    fn plan(&mut self) {
        self.wanted = self.detector.min(1.0).asin() / FRAC_PI_2;
        let gap = decibels(self.gain / self.wanted.max(1e-6));
        if self.wanted > self.gain {
            self.worst = -1.0;
            let x = 0.25 * (gap.clamp(-12.0, 0.0) + 12.0);
            let [a, b, c, d, e] = self.release;
            self.rate = linear(5.0 / (a + x * (b + x * (c + x * (d + x * e)))));
        } else {
            self.worst = self.worst.max(gap);
            self.rate = 1.0 - (0.25 / self.worst.max(0.5)).powf(1.0 / (0.006 * HZ));
        }
    }

    fn run(&mut self, x: f32) -> f32 {
        if self.at % 32 == 0 {
            self.plan();
        }
        let level = x.abs();
        let keep = if level <= 1e-4 { 1.0 } else { self.curve(level) / level };
        let back = linear((-decibels(keep)).max(2.0) / (0.0025 * HZ)) - 1.0;
        self.detector = (self.detector + (keep - self.detector) * if keep > self.detector { back } else { 1.0 }).min(1.0);
        if self.rate < 1.0 {
            self.gain += (self.wanted - self.gain) * self.rate;
        } else {
            self.gain = (self.gain * self.rate).min(1.0);
        }
        let slot = self.at % self.line.len();
        let y = std::mem::replace(&mut self.line[slot], x);
        self.at += 1;
        y * self.makeup * (PI / 2.0 * self.gain).sin()
    }
}

// ---- controls ------------------------------------------------------------------------------------

/// What the show uses to make noise. Without a sound card every call does nothing.
pub struct Sound {
    tx: Option<Sender<Message>>,
    bank: Option<Arc<Bank>>,
    mood: Option<Mood>,
    last: HashMap<Cue, f64>,
    bags: HashMap<Line, (Vec<usize>, Option<usize>)>,
    /// When the announcer finishes, and when he last started.
    talks_until: f64,
    spoke_at: f64,
    rng: Mulberry32,
}

impl Sound {
    pub fn silent() -> Self {
        Self { tx: None, bank: None, mood: None, last: HashMap::new(), bags: HashMap::new(), talks_until: 0.0, spoke_at: -99.0, rng: Mulberry32::new(7) }
    }

    pub fn new(mixer: &Mixer, bank: Bank, volume: f32, music: f32, announcer: f32) -> Self {
        let bank = Arc::new(bank);
        let (tx, rx) = channel();
        mixer.add(Desk::new(bank.clone(), rx, volume, music, announcer));
        Self { tx: Some(tx), bank: Some(bank), ..Self::silent() }
    }

    fn send(&self, m: Message) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(m);
        }
    }

    /// Turns the whole game's sound on or off, for when another game is on screen.
    pub fn switch(&mut self, on: bool) {
        self.mood = None;
        self.talks_until = 0.0;
        self.send(Message::On(on));
    }

    pub fn mood(&mut self, mood: Mood) {
        if self.mood != Some(mood) {
            self.mood = Some(mood);
            self.send(Message::Mood(mood.levels(), if mood == Mood::Pin { 0.05 } else { 0.35 }));
        }
    }

    pub fn play(&mut self, cue: Cue, now: f64) {
        let gap = match cue {
            Cue::Cheer => 0.39,
            Cue::Coin => 0.19,
            Cue::Blip => 0.09,
            _ => 0.075,
        };
        if self.last.get(&cue).is_some_and(|t| now - t < gap) {
            return;
        }
        self.last.insert(cue, now);
        if let Some(clip) = self.bank.as_ref().and_then(|b| b.cues.get(&cue)) {
            self.send(Message::Play(clip.clone()));
        }
    }

    /// Goes through every take of a line before it repeats one.
    fn choose(&mut self, line: Line) -> (f32, f32) {
        let all = takes(line);
        let (bag, last) = self.bags.entry(line).or_default();
        if bag.is_empty() {
            bag.extend(0..all.len());
            for n in (1..bag.len()).rev() {
                bag.swap(n, self.rng.range_usize(n + 1));
            }
            if bag.len() > 1 && bag.last().copied() == *last {
                let end = bag.len() - 1;
                bag.swap(0, end);
            }
        }
        *last = bag.pop();
        all[last.unwrap_or(0)]
    }

    /// Seconds since the announcer last started a line.
    pub fn quiet_for(&self, now: f64) -> f64 {
        now - self.spoke_at
    }

    /// Reads out lines back to back. Only important ones may cut off what is being said.
    pub fn speak(&mut self, lines: &[Line], important: bool, delay: f64, now: f64) {
        if !important && (now - self.spoke_at < 5.1 || now < self.talks_until + 0.1) {
            return;
        }
        self.spoke_at = now;
        // Let an almost finished phrase land instead of cutting off its last word.
        let rest = self.talks_until - now;
        let mut t = now + delay.max(0.04);
        if rest > 0.0 && rest < 0.48 {
            t = t.max(self.talks_until + 0.12);
        } else {
            self.send(Message::Hush);
        }
        let samples = |s: f64| (s.max(0.0) * RATE as f64) as usize;
        let mut read = Vec::with_capacity(lines.len());
        for line in lines {
            let (from, length) = self.choose(*line);
            read.push((samples(from as f64), samples(length as f64), samples(t - now)));
            self.talks_until = t + length as f64;
            t = self.talks_until + 0.2;
        }
        self.send(Message::Speak(read));
    }

    pub fn hush(&mut self) {
        self.talks_until = 0.0;
        self.spoke_at = -99.0;
        self.send(Message::Hush);
    }
}
