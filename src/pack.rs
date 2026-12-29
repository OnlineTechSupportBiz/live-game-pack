// Copyright 2026 Online Tech Support LLC
// Live Game Pack: four stream games (A Crossword, B Word Finder, C Territory Wars, D Ring Royale)
// in one app, with a chat vote interstitial after every 2 rounds.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontFamily, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2,
    ViewportCommand,
};
use serde_json::{json, Value};

use crate::api::{ApiShared, Inbound};
use crate::audio::{Audio, Sound};
use crate::config::RingCfg;
use crate::cw;
use crate::ring;
use crate::ui::TerritoryWarsApp;
use crate::xs;

pub const ROUNDS_PER_GAME: u32 = 2;
const VOTE_MS: i64 = 20_000;

/// How long the vote box stays up. Defaults to 20 seconds; PACK_VOTE_SECONDS overrides it.
fn vote_ms() -> i64 {
    std::env::var("PACK_VOTE_SECONDS").ok().and_then(|v| v.parse::<i64>().ok()).filter(|s| *s >= 3).map(|s| s * 1000).unwrap_or(VOTE_MS)
}

/// Rounds before the vote. Defaults to 2; PACK_ROUNDS overrides it for quick testing.
fn rounds_per_game() -> u32 {
    std::env::var("PACK_ROUNDS").ok().and_then(|v| v.parse().ok()).filter(|n| *n >= 1).unwrap_or(ROUNDS_PER_GAME)
}

/// Number of games to vote for.
pub const GAMES: usize = 4;
pub const OPTION_NAMES: [&str; GAMES] = ["CROSSWORD", "WORD FINDER", "TERRITORY WARS", "RING ROYALE"];
pub const OPTION_KEYS: [&str; GAMES] = ["A", "B", "C", "D"];
/// Position of Ring Royale in the vote.
const RING: usize = 3;
/// Position of Territory Wars in the vote; also the default opening game.
const TERRITORY: usize = 2;

/// Maps a config `startGame` value (territory-wars, ring-royale, crossword, word-finder)
/// to its mode index. Accepts spacing/case variants and the single letters A-D.
pub fn parse_start_game(s: &str) -> Option<usize> {
    let k: String = s.trim().to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    match k.as_str() {
        "crossword" | "a" | "0" => Some(0),
        "wordfinder" | "finder" | "b" | "1" => Some(1),
        "territorywars" | "territory" | "c" | "2" => Some(2),
        "ringroyale" | "ring" | "d" | "3" => Some(3),
        _ => None,
    }
}

const STAGE_W: f32 = 1080.0;
const STAGE_H: f32 = 1920.0;

// Palette shared with the other games.
const INK: Color32 = Color32::from_rgb(232, 238, 252);
const MUTED: Color32 = Color32::from_rgb(131, 149, 184);
const GOLD: Color32 = Color32::from_rgb(255, 201, 77);
const PANEL: Color32 = Color32::from_rgb(21, 29, 51);
const LINE: Color32 = Color32::from_rgb(42, 58, 92);
const CYAN: Color32 = Color32::from_rgb(79, 227, 255);
const DIM: Color32 = Color32::from_rgb(86, 102, 138);

const F_B8: &str = "b8";
const F_T7: &str = "t7";
const F_S8: &str = "s8";
const F_M7: &str = "m7";
const F_DM: &str = "dm";

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}
fn a(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
    )
}

fn font(name: &'static str, px: f32) -> FontId {
    FontId::new(px.max(1.0), FontFamily::Name(name.into()))
}

#[derive(Clone, Copy)]
struct Geo {
    ox: f32,
    oy: f32,
    s: f32,
}

impl Geo {
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(self.ox + x * self.s, self.oy + y * self.s)
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.pt(x, y), Vec2::new(w * self.s, h * self.s))
    }
    fn cr(&self, radius: f32) -> CornerRadius {
        CornerRadius::same((radius * self.s).round().clamp(0.0, 255.0) as u8)
    }
}

fn txt(p: &Painter, g: Geo, x: f32, y: f32, align: Align2, text: &str, family: &'static str, size: f32, color: Color32) -> Rect {
    p.text(g.pt(x, y), align, text, font(family, size * g.s), color)
}

fn measure(p: &Painter, text: &str, family: &'static str, size: f32, g: Geo) -> f32 {
    p.layout_no_wrap(text.to_string(), font(family, size * g.s), Color32::WHITE).size().x / g.s
}

fn fit_text(p: &Painter, text: &str, family: &'static str, size: f32, g: Geo, max_w: f32) -> String {
    if measure(p, text, family, size, g) <= max_w {
        return text.to_string();
    }
    let mut s: Vec<char> = text.chars().collect();
    while !s.is_empty() {
        s.pop();
        let cand: String = s.iter().collect::<String>() + "…";
        if measure(p, &cand, family, size, g) <= max_w {
            return cand;
        }
    }
    "…".to_string()
}

fn panel(p: &Painter, g: Geo, r: Rect, fill: Color32, radius: f32, border: Color32) {
    p.rect_filled(r, g.cr(radius), fill);
    p.rect_stroke(r, g.cr(radius), Stroke::new((1.0 * g.s).max(1.0), border), StrokeKind::Inside);
}

fn unix_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn fmt_clock(ms: i64) -> String {
    let total = ((ms.max(0) as f64) / 1000.0).ceil() as i64;
    format!("{}:{:02}", total / 60, total % 60)
}

/// One chat vote. Votes are keyed by user id so each viewer counts once (a later vote replaces the earlier one).
#[derive(Default)]
pub struct VoteState {
    pub active: bool,
    pub ends_at: i64,
    pub votes: HashMap<String, usize>,
    pub names: HashMap<String, String>,
    pub ballots: Vec<(String, String)>,
}

impl VoteState {
    pub fn tally(&self) -> [u32; GAMES] {
        let mut t = [0u32; GAMES];
        for &i in self.votes.values() {
            if i < GAMES {
                t[i] += 1;
            }
        }
        t
    }

    pub fn total(&self) -> u32 {
        self.votes.len() as u32
    }

    fn start(&mut self, now: i64) {
        self.active = true;
        self.ends_at = now + vote_ms();
        self.votes.clear();
        self.names.clear();
        self.ballots.clear();
    }
}

pub struct LivePackApp {
    pub tw: TerritoryWarsApp,
    tx_tw: Sender<Inbound>,
    rx: Receiver<Inbound>,
    shared: Arc<ApiShared>,
    /// Territory Wars' own state slot (its raw snapshot; refreshed about every 125ms).
    tw_state: Arc<std::sync::Mutex<String>>,
    pub mode: usize,
    cw: cw::Game,
    xs: xs::Game,
    ring: ring::Show,
    last_frame: Instant,
    rounds_in_mode: u32,
    last_cw_board: u32,
    last_xs_board: u32,
    last_tw_round: u32,
    /// Latest raw Territory Wars snapshot (the TwX app refreshes it every ~125ms).
    tw_snap: Value,
    vote: VoteState,
    audio: Audio,
    demo: bool,
    last_demo: i64,
    last_vote_demo: i64,
    last_tick_sec: i64,
    last_countdown_sec: i64,
    last_phase: String,
    solved_at: i64,
    started: Instant,
    aspect_fixes: u32,
    last_aspect_fix: Instant,
}

impl LivePackApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        tw: TerritoryWarsApp,
        tx_tw: Sender<Inbound>,
        rx: Receiver<Inbound>,
        shared: Arc<ApiShared>,
        tw_state: Arc<std::sync::Mutex<String>>,
        demo: bool,
        audio_enabled: bool,
        audio_volume: f32,
        mut ring_cfg: RingCfg,
        start_game: &str,
    ) -> Self {
        let now = unix_ms();
        // PACK_START_MODE still wins so demo scripts and tests can override the config file.
        let cfg_mode = parse_start_game(start_game).unwrap_or_else(|| {
            if start_game.trim().is_empty() { TERRITORY } else {
                eprintln!("Live Game Pack: unknown startGame \"{start_game}\"; using territory-wars");
                TERRITORY
            }
        });
        let start_mode = std::env::var("PACK_START_MODE").ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|m| *m < GAMES).unwrap_or(cfg_mode);
        let mut cw_game = cw::Game::new();
        let mut xs_game = xs::Game::new();
        if let Ok(v) = std::env::var("PACK_ROUND_SECONDS") {
            if let Ok(secs) = v.parse::<u64>() {
                cw_game.set_round_time(secs);
                xs_game.set_round_time(secs);
                ring_cfg.match_seconds = secs as f64;
            }
        }
        let audio = Audio::new(audio_enabled, audio_volume);
        let mut ring = ring::Show::new(ring_cfg, audio.mixer(), demo, now as u32);
        if start_mode == RING {
            ring.enter();
        }
        Self {
            tw,
            tx_tw,
            rx,
            shared,
            tw_state,
            mode: start_mode,
            cw: cw_game,
            xs: xs_game,
            ring,
            last_frame: Instant::now(),
            rounds_in_mode: 0,
            last_cw_board: 0,
            last_xs_board: 0,
            last_tw_round: 0,
            tw_snap: Value::Null,
            vote: VoteState::default(),
            audio,
            demo,
            last_demo: now,
            last_vote_demo: now,
            last_tick_sec: -1,
            last_countdown_sec: -1,
            last_phase: String::new(),
            solved_at: 0,
            started: Instant::now(),
            aspect_fixes: 0,
            last_aspect_fix: Instant::now() - std::time::Duration::from_secs(1),
        }
    }

    pub fn mode_name(&self) -> &'static str {
        match self.mode {
            0 => "crossword",
            1 => "finder",
            RING => "ring",
            _ => "territory",
        }
    }

    /// Handles one inbound chat action from the local API. Returns the parsed user and text.
    fn handle_action(&mut self, evt: Value, now: i64) {
        let user = evt.get("user").unwrap_or(&Value::Null);
        let uid = user
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| user.get("name").and_then(Value::as_str).map(|n| format!("name:{n}")))
            .unwrap_or_default();
        let uname = user.get("name").and_then(Value::as_str).unwrap_or("").to_string();
        let text = evt
            .get("text")
            .or_else(|| evt.get("comment"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        if self.vote.active {
            if let Some(opt) = parse_vote(&text).filter(|o| *o < self.games()) {
                if !uid.is_empty() {
                    self.vote.votes.insert(uid.clone(), opt);
                    self.vote.names.insert(uid, if uname.is_empty() { "viewer".to_string() } else { uname.clone() });
                    if self.vote.ballots.len() >= 12 {
                        self.vote.ballots.remove(0);
                    }
                    self.vote.ballots.push((if uname.is_empty() { "viewer".to_string() } else { uname }, OPTION_KEYS[opt].to_string()));
                }
            }
            return;
        }

        match self.mode {
            0 => {
                let u = cw::User { id: uid, name: uname, avatar: None };
                if let Some((word, _clue)) = self.cw.chat(u, &text) {
                    let _ = word;
                    self.audio.play_capture(now, 0.55);
                }
            }
            1 => {
                let u = xs::User { id: uid, name: uname, avatar: None };
                if self.xs.chat(u, &text).is_some() {
                    self.audio.play_capture(now, 0.55);
                }
            }
            RING => self.ring.action(&evt),
            _ => {
                let _ = self.tx_tw.send(Inbound::Action(evt));
            }
        }
    }

    /// How many games chat can vote for. Ring Royale drops out on a graphics card that refuses it.
    fn games(&self) -> usize {
        if self.ring.refused() { RING } else { GAMES }
    }

    fn start_vote(&mut self, now: i64) {
        self.vote.start(now);
        self.last_vote_demo = now;
        // Get Ring Royale's art and sound ready while chat votes.
        self.ring.prepare();
        println!(
            "round {} of {} complete: voting for the next game ({}) for {}s",
            rounds_per_game(),
            self.mode_name(),
            OPTION_KEYS.iter().zip(OPTION_NAMES).take(self.games()).map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", "),
            vote_ms() / 1000
        );
    }

    fn finish_vote(&mut self, now: i64) {
        let t = self.vote.tally();
        let t = &t[..self.games()];
        let total: u32 = t.iter().sum();
        let winner = if total == 0 {
            // Nobody voted: keep the game we are on.
            self.mode
        } else {
            let max = t.iter().copied().max().unwrap_or(0);
            let ties: Vec<usize> = (0..t.len()).filter(|i| t[*i] == max).collect();
            if ties.len() == 1 {
                ties[0]
            } else {
                // A tie goes to the option furthest ahead of the game playing now, so a tie never
                // leaves the screen as it is.
                ties.into_iter()
                    .max_by_key(|i| ((*i + GAMES - self.mode) % GAMES, std::cmp::Reverse(*i)))
                    .unwrap_or(self.mode)
            }
        };
        println!(
            "vote closed: {} -> {} wins",
            OPTION_KEYS.iter().zip(t).map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(" | "),
            OPTION_NAMES[winner]
        );
        self.vote.active = false;
        if winner == RING && self.mode == RING {
            self.ring.reopen();
        }
        self.switch_mode(winner, now);
        self.ring.expect_late_votes();
    }

    pub fn switch_mode(&mut self, mode: usize, now: i64) {
        if mode != self.mode {
            if self.mode == RING {
                self.ring.leave();
            }
            self.mode = mode;
            self.rounds_in_mode = 0;
            self.last_phase.clear();
            match mode {
                0 => {
                    self.cw.force_next_board();
                    self.last_cw_board = 0;
                }
                1 => {
                    self.xs.force_next_board();
                    self.last_xs_board = 0;
                }
                RING => self.ring.enter(),
                _ => {
                    self.last_tw_round = 0;
                    self.tw_snap = Value::Null;
                }
            }
            println!("now playing: {}", OPTION_NAMES[mode]);
        }
        self.last_tick_sec = -1;
        self.last_countdown_sec = -1;
        let _ = now;
    }

    /// Counts a finished round and opens the vote after every ROUNDS_PER_GAME rounds.
    fn count_round(&mut self, now: i64) {
        self.rounds_in_mode += 1;
        if self.rounds_in_mode >= rounds_per_game() && !self.vote.active {
            self.rounds_in_mode = 0;
            self.start_vote(now);
        }
    }

    fn demo_tick(&mut self, now: i64) {
        if !self.demo {
            return;
        }
        if self.vote.active {
            // Fake crowd voting so the interstitial can be watched without TikTok. It stands back
            // as soon as a real viewer votes, so a typed pick can win.
            let real_vote = self.vote.votes.keys().any(|k| !k.starts_with("demo-"));
            if !real_vote && now - self.last_vote_demo > 650 {
                self.last_vote_demo = now;
                const DEMO_NAMES: &[&str] = &["Maya R.", "Big Tex", "Ana", "Luis", "Kim", "Sam", "Dee"];
                let name = DEMO_NAMES[(now as usize / 650 + self.vote.votes.len()) % DEMO_NAMES.len()];
                let pick = (now as usize / 650 * 7 + self.vote.votes.len() * 3) % self.games();
                let uid = format!("demo-{}", name.replace(' ', "-").to_lowercase());
                self.vote.votes.insert(uid.clone(), pick);
                self.vote.names.insert(uid, name.to_string());
                if self.vote.ballots.len() >= 12 {
                    self.vote.ballots.remove(0);
                }
                self.vote.ballots.push((name.to_string(), OPTION_KEYS[pick].to_string()));
            }
            return;
        }
        if now - self.last_demo < 1500 {
            return;
        }
        self.last_demo = now;
        match self.mode {
            0 => {
                if let Some((_, _)) = self.cw.demo_step() {
                    self.audio.play_capture(now, 0.45);
                }
            }
            1 => {
                if self.xs.demo_step().is_some() {
                    self.audio.play_capture(now, 0.45);
                }
            }
            _ => {}
        }
    }
}


/// 576x1024 CSS space of the live pages mapped onto the stage.
fn css_geo(g: Geo) -> Geo {
    Geo { ox: g.ox, oy: g.oy, s: g.s * (1080.0 / 576.0) }
}

/// Stage background: CSS radial-gradient(circle at 50% 0%, #1a2542 0%, #0d1220 60%).
fn draw_stage_bg(p: &Painter, c: Geo) {
    let center = c.pt(576.0 * 0.5, 0.0);
    let r_max = 0.6 * (288.0_f32 * 288.0 + 1024.0 * 1024.0).sqrt();
    let inner = rgb(26, 37, 66);
    let outer = rgb(13, 18, 32);
    let steps = 40;
    for i in (0..steps).rev() {
        let t = i as f32 / (steps - 1) as f32;
        let r = r_max * t;
        p.circle_filled(center, r * c.s, mix(inner, outer, t));
    }
}

fn fmt_clock_secs(secs: u64) -> String {
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

/// Greedy wrap of clue text to `max_w` at font size `fs`, matching CSS word wrapping.
fn wrap_css(p: &Painter, text: &str, fs: f32, max_w: f32, c: Geo) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if measure(p, &cand, F_S8, fs, c) <= max_w || cur.is_empty() {
            cur = cand;
        } else {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// The shared 11x11 board: `#151d33` frame with 1px `#2a3a5c` border, 4px padding and 2px gaps.
/// Open cells are `#1d2947` with a `#34466f` border; solved cells flip to the accent yellow.
fn draw_grid(
    p: &Painter,
    c: Geo,
    grid: &[Value],
    gx: f32,
    gy: f32,
    size: f32,
    cell_fs: f32,
    numbered: bool,
    _clue_fs: Option<f32>,
    now: i64,
) {
    let n = grid.len().max(1);
    let frame = c.rect(gx, gy, size, size);
    p.rect_filled(frame, c.cr(8.0), rgb(21, 29, 51));
    p.rect_stroke(frame, c.cr(8.0), Stroke::new((1.0 * c.s).max(1.0), rgb(42, 58, 92)), StrokeKind::Inside);
    let pad = 1.0 + 4.0; // border + padding
    let inner = size - 2.0 * pad;
    let pitch = (inner - 2.0 * (n as f32 - 1.0)) / n as f32;
    let cell = pitch.max(1.0);
    let pulse = 0.5 + 0.5 * (((now as f32 / 1000.0) / 3.4 * std::f32::consts::TAU).sin());
    let filled_fill = mix(GOLD, Color32::WHITE, 0.14 * pulse);
    for (r, row) in grid.iter().enumerate() {
        let cells = row.as_array().cloned().unwrap_or_default();
        for (co, cellv) in cells.iter().enumerate() {
            if cellv.is_null() {
                continue;
            }
            let x = gx + pad + co as f32 * (cell + 2.0);
            let y = gy + pad + r as f32 * (cell + 2.0);
            let cr = c.rect(x, y, cell, cell);
            let shown = cellv["s"].as_bool().unwrap_or(false);
            // Answers lit up when the clock runs out, before the leaders card.
            let reveal = cellv["r"].as_bool().unwrap_or(false);
            let lit = shown || reveal;
            let fill = if shown { filled_fill } else { rgb(125, 211, 252) };
            if lit {
                p.rect_filled(cr, c.cr(3.0), fill);
                p.rect_stroke(cr, c.cr(3.0), Stroke::new((1.0 * c.s).max(1.0), fill), StrokeKind::Inside);
            } else {
                p.rect_filled(cr, c.cr(3.0), rgb(29, 41, 71));
                p.rect_stroke(cr, c.cr(3.0), Stroke::new((1.0 * c.s).max(1.0), rgb(52, 70, 111)), StrokeKind::Inside);
            }
            let num = if numbered { cellv["n"].as_u64() } else { None };
            if let Some(nv) = num {
                let ncol = if lit { rgb(107, 84, 16) } else { rgb(205, 218, 243) };
                txt(p, c, x + 2.0, y, Align2::LEFT_TOP, &nv.to_string(), F_S8, cell_fs * 0.82, ncol);
            }
            if lit {
                let ch = cellv["ch"].as_str().unwrap_or("");
                if !ch.is_empty() {
                    let mut dx = 0.0;
                    let mut dy = 0.0;
                    if num.is_some() {
                        // .cell.has-num { padding-top: 0.34em; padding-left: 0.16em; }
                        dx = 0.08 * cell_fs;
                        dy = 0.17 * cell_fs;
                    }
                    txt(p, c, x + cell * 0.5 + dx, y + cell * 0.5 + dy, Align2::CENTER_CENTER, ch, F_S8, cell_fs, rgb(26, 20, 8));
                }
            } else if !numbered {
                let ch = cellv["ch"].as_str().unwrap_or("");
                if !ch.is_empty() {
                    txt(p, c, x + cell * 0.5, y + cell * 0.5, Align2::CENTER_CENTER, ch, F_S8, cell_fs, rgb(232, 240, 255));
                }
            }
        }
    }
}

/// Reads a vote from chat: "A"/"B"/"C"/"D" (or 1/2/3/4, or the game name).
pub fn parse_vote(text: &str) -> Option<usize> {
    let t = text.trim().trim_matches(|c: char| !c.is_alphanumeric());
    if t.is_empty() {
        return None;
    }
    let up = t.to_uppercase();
    match up.as_str() {
        "A" | "1" => return Some(0),
        "B" | "2" => return Some(1),
        "C" | "3" => return Some(2),
        "D" | "4" => return Some(RING),
        _ => {}
    }
    let lower = t.to_lowercase();
    if lower == "crossword" || lower == "a crossword" {
        Some(0)
    } else if lower == "word finder" || lower == "wordfinder" || lower == "word search" || lower == "b word finder" {
        Some(1)
    } else if lower == "territory" || lower == "territory wars" || lower == "c territory wars" {
        Some(2)
    } else if matches!(lower.as_str(), "ring" | "royale" | "ring royale" | "ringroyale" | "wrestling" | "d ring royale") {
        Some(RING)
    } else {
        None
    }
}

impl eframe::App for LivePackApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.039, 0.055, 0.125, 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        let now = unix_ms();
        ctx.request_repaint();
        let dt = self.last_frame.elapsed().as_secs_f64();
        self.last_frame = Instant::now();

        if self.mode == RING && self.ring.refused() {
            self.switch_mode(2, now);
        }

        // 1. Drain chat actions from the local API.
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Inbound::Action(v) => self.handle_action(v, now),
                Inbound::Skip => {
                    if self.vote.active {
                        self.finish_vote(now);
                    } else if self.mode == RING {
                        self.ring.skip();
                    } else {
                        let _ = self.tx_tw.send(Inbound::Skip);
                    }
                }
            }
        }

        // 2. Tick the vote clock.
        if self.vote.active && now >= self.vote.ends_at {
            self.finish_vote(now);
        }

        // 3. Tick the active game and render it. The vote box pauses every game clock.
        if self.vote.active {
            self.cw.pause();
            self.xs.pause();
        }
        if self.mode == 2 {
            self.tw.set_paused(self.vote.active);
            self.tw.frame(ctx, frame);
            // TxW refreshes its own state slot about every 125ms with the raw snapshot; keep the latest.
            if let Ok(slot) = self.tw_state.lock() {
                if let Ok(v) = serde_json::from_str::<Value>(&slot) {
                    if v.get("roundNo").is_some() {
                        self.tw_snap = v;
                    }
                }
            }
            let round = self.tw_snap.get("roundNo").and_then(Value::as_u64).unwrap_or(0) as u32;
            if round > 0 {
                if self.last_tw_round == 0 {
                    self.last_tw_round = round;
                } else if round > self.last_tw_round {
                    self.last_tw_round = round;
                    if !self.vote.active {
                        self.count_round(now);
                    }
                }
            }
        } else if self.mode == RING {
            self.demo_tick(now);
            let next_match = self.ring.advance(dt, self.vote.active);
            self.draw_ring(ctx, frame, dt);
            if next_match {
                self.count_round(now);
            }
        } else {
            self.demo_tick(now);
            let snap: Value;
            if self.mode == 0 {
                if !self.vote.active {
                    self.cw.tick();
                }
                snap = self.cw.snapshot();
                let board = snap["board"]["number"].as_u64().unwrap_or(0) as u32;
                if self.last_cw_board == 0 {
                    self.last_cw_board = board;
                } else if board > self.last_cw_board {
                    self.last_cw_board = board;
                    if !self.vote.active {
                        self.count_round(now);
                    }
                }
            } else {
                if !self.vote.active {
                    self.xs.tick();
                }
                snap = self.xs.snapshot();
                let board = snap["board"]["number"].as_u64().unwrap_or(0) as u32;
                if self.last_xs_board == 0 {
                    self.last_xs_board = board;
                } else if board > self.last_xs_board {
                    self.last_xs_board = board;
                    if !self.vote.active {
                        self.count_round(now);
                    }
                }
            }
            self.play_phase_sounds(&snap, now);
            self.draw_game(ctx, &snap, now);
        }

        // 4. Vote interstitial over whatever game is on screen.
        if self.vote.active {
            self.draw_vote(ctx, now);
            if let Some(rs) = frame.wgpu_render_state() {
                self.ring.warm_up(rs);
            }
        }

        // 5. Publish combined state for the API / bridge.
        self.publish_state(now);
    }
}

impl LivePackApp {
    fn play_phase_sounds(&mut self, snap: &Value, now: i64) {
        let phase = snap["phase"].as_str().unwrap_or("").to_string();
        if phase == "solved" && self.last_phase != "solved" {
            self.audio.play(Sound::RoundEnd, 0.9);
            self.solved_at = now;
        }
        if phase == "reveal" && self.last_phase == "play" {
            // Time ran out: the answers light up before the leaders card.
            self.audio.play(Sound::RoundEnd, 0.9);
        }
        if phase != "play" && phase != "reveal" {
            let sec = snap["countdown"].as_u64().unwrap_or(0) as i64;
            if sec != self.last_countdown_sec {
                self.last_countdown_sec = sec;
                if sec > 0 && sec <= 3 {
                    self.audio.play(Sound::Tick, 0.6);
                }
            }
        }
        self.last_phase = phase;
        let _ = now;
    }

    fn draw_game(&mut self, ctx: &egui::Context, snap: &Value, now: i64) {
        // Draw in CSS pixels of the 576x1024 live page (the page's own coordinate system) so every
        // size, gap and colour matches the crossword and word finder web pages exactly.
        let screen = ctx.screen_rect();
        self.keep_aspect(ctx, screen);
        let s = (screen.width() / STAGE_W).min(screen.height() / STAGE_H).max(0.05);
        let size = Vec2::new(STAGE_W * s, STAGE_H * s);
        let origin = screen.center() - size * 0.5;
        let stage = Rect::from_min_size(origin, size);
        let g = Geo { ox: origin.x, oy: origin.y, s };
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("pack-stage")));
        let p = p.with_clip_rect(stage.intersect(screen));

        let c = css_geo(g);
        // body background, then the stage radial gradient (circle at 50% 0%, #1a2542 -> #0d1220 at 60%).
        p.rect_filled(stage, CornerRadius::ZERO, rgb(10, 15, 26));
        draw_stage_bg(&p, c);

        let phase = snap["phase"].as_str().unwrap_or("play");
        let heading = if self.mode == 0 { "CROSSWORD" } else { "WORD FINDER" };
        let sub = if self.mode == 0 { "Type your answer to score points" } else { "Find the words to score points" };

        // Header: h1 30px gold + sub 19px muted, top left (padding 16px top, 14px sides, 2px extra on header).
        let h1_h = 33.0;
        let sub_h = 26.0;
        txt(&p, c, 14.0 + 2.0, 16.0, Align2::LEFT_TOP, heading, F_S8, 30.0, GOLD);
        txt(&p, c, 14.0 + 2.0, 16.0 + h1_h + 3.0, Align2::LEFT_TOP, sub, F_S8, 19.0, MUTED);

        if self.mode == 0 {
            self.draw_crossword(&p, c, snap, 16.0 + h1_h + 3.0 + sub_h, now);
        } else {
            self.draw_finder(&p, c, snap, 16.0 + h1_h + 3.0 + sub_h, now);
        }
        self.draw_end_overlay(&p, c, snap, phase, now);
    }

    /// Ring Royale draws its own picture, which only needs to be placed on the stage.
    fn draw_ring(&mut self, ctx: &egui::Context, frame: &eframe::Frame, dt: f64) {
        let screen = ctx.screen_rect();
        self.keep_aspect(ctx, screen);
        let s = (screen.width() / STAGE_W).min(screen.height() / STAGE_H).max(0.05);
        let size = Vec2::new(STAGE_W * s, STAGE_H * s);
        let stage = Rect::from_min_size(screen.center() - size * 0.5, size);
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("pack-stage")));
        let p = p.with_clip_rect(stage.intersect(screen));
        let w = (size.x * ctx.pixels_per_point()).round().clamp(180.0, 1440.0);
        let picture = frame.wgpu_render_state().and_then(|rs| self.ring.draw(rs, [w as u32, (w * STAGE_H / STAGE_W).round() as u32], dt));
        match picture {
            Some(id) => {
                p.image(id, stage, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None => ring::Show::draw_loading(&p, stage),
        }
    }

    fn keep_aspect(&mut self, ctx: &egui::Context, screen: Rect) {
        let aspect = screen.width() / screen.height().max(1.0);
        if (aspect - STAGE_W / STAGE_H).abs() > 0.01 && self.aspect_fixes < 4 && self.last_aspect_fix.elapsed().as_millis() > 300 {
            self.aspect_fixes += 1;
            self.last_aspect_fix = Instant::now();
            let monitor = ctx.input(|i| i.viewport().monitor_size);
            let (w, h) = match monitor {
                Some(m) if self.aspect_fixes == 1 => {
                    let h = (m.y - 48.0).max(300.0);
                    let w = h * STAGE_W / STAGE_H;
                    if w <= m.x { (w, h) } else { (m.x, m.x * STAGE_H / STAGE_W) }
                }
                _ => (screen.height() * STAGE_W / STAGE_H, screen.height()),
            };
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(w, h)));
        }
    }

    /// Word Finder page: header, "N WORDS LEFT", big grid, clock under the puzzle.
    fn draw_finder(&self, p: &Painter, c: Geo, snap: &Value, header_h: f32, now: i64) {
        const PAD_T: f32 = 16.0;
        const PAD_B: f32 = 18.0;
        const PAD_X: f32 = 14.0;
        const GAP: f32 = 8.0;
        let inner_w = 576.0 - 2.0 * PAD_X;
        let inner_h = 1024.0 - PAD_T - PAD_B;

        // .clues is a two-column grid, so .remaining (26px, weight 800, .08em, #dbe6fb) sits in the
        // left column (268px wide) and is centred inside it, 40px tall (line box 36 + 4px padding).
        let y = PAD_T + header_h + GAP;
        let rem_h = 40.0;
        let left = snap["remaining"].as_u64().unwrap_or(0);
        let label = if left == 1 { "1 WORD LEFT".to_string() } else { format!("{left} WORDS LEFT") };
        txt(p, c, PAD_X + 268.0 * 0.5, y + rem_h * 0.5, Align2::CENTER_CENTER, &label, F_S8, 26.0, rgb(219, 230, 251));

        // Board wrap: flex-start, grid centred; sizeCells => min(availW, availH) with a 150px floor.
        let timer_h = 40.0;
        let fixed = header_h + timer_h + GAP * 3.0;
        let avail_h = (inner_h - fixed - rem_h).max(150.0);
        let grid_size = (inner_w.min(avail_h)).max(150.0);
        let grid = snap["grid"].as_array().cloned().unwrap_or_default();
        let n = grid.len().max(1);
        let grid_y = y + rem_h + GAP;
        let grid_x = PAD_X + (inner_w - grid_size) * 0.5;
        let cell_fs = ((grid_size / n as f32) * 0.5).max(7.0);
        draw_grid(p, c, &grid, grid_x, grid_y, grid_size, cell_fs, self.mode == 0, None, now);

        // Timer under the puzzle: 40px mono clock + 14px uppercase label, baseline aligned, centred.
        let phase = snap["phase"].as_str().unwrap_or("play");
        let playing = phase == "play";
        let clock_text = fmt_clock_secs(if playing { snap["time_left"].as_u64().unwrap_or(0) } else { snap["countdown"].as_u64().unwrap_or(0) });
        let clock_col = if playing && snap["time_left"].as_u64().unwrap_or(99) <= 30 { rgb(255, 93, 93) } else { GOLD };
        let label_text = if playing { "time left" } else if phase == "reveal" { "time's up" } else { "next board" };
        let cw = measure(p, &clock_text, F_DM, 40.0, c);
        let lw = measure(p, label_text, F_S8, 14.0, c) + 14.0 * 0.12 * label_text.len() as f32;
        let total = cw + 10.0 + lw;
        let tx = 576.0 * 0.5 - total * 0.5;
        let ty = grid_y + grid_size + GAP;
        // Both sit on the same baseline: the 40px clock box is 690..730, the 14px label 709..728.
        txt(p, c, tx, ty + 20.0, Align2::LEFT_CENTER, &clock_text, F_DM, 40.0, clock_col);
        txt(p, c, tx + cw + 10.0, ty + 38.0, Align2::LEFT_BOTTOM, &label_text.to_uppercase(), F_S8, 14.0, MUTED);
    }

    /// Crossword page after the layout pass: header, clue columns (Across / Down), the board filling
    /// the full width, and the clock under the puzzle (same arrangement as Word Finder).
    fn draw_crossword(&self, p: &Painter, c: Geo, snap: &Value, header_h: f32, now: i64) {
        const PAD_T: f32 = 16.0;
        const PAD_B: f32 = 18.0;
        const PAD_X: f32 = 14.0;
        const GAP: f32 = 8.0;
        let inner_w = 576.0 - 2.0 * PAD_X;
        let inner_h = 1024.0 - PAD_T - PAD_B;
        let col_w = (inner_w - 12.0) * 0.5;
        let clue_text_w = col_w - 26.0 - 6.0;

        let entries = snap["entries"].as_array().cloned().unwrap_or_default();
        let sorted = {
            let mut e = entries.clone();
            e.sort_by(|a, b| {
                let na = a["n"].as_u64().unwrap_or(99);
                let nb = b["n"].as_u64().unwrap_or(99);
                na.cmp(&nb).then_with(|| {
                    let aa = if a["across"].as_bool().unwrap_or(false) { 0 } else { 1 };
                    let bb = if b["across"].as_bool().unwrap_or(false) { 0 } else { 1 };
                    aa.cmp(&bb)
                })
            });
            e
        };

        let clues_h = |fs: f32| -> f32 {
            let h3_h = 19.0 + 5.0;
            let mut best = 0.0_f32;
            for across in [true, false] {
                let mut h = h3_h;
                for e in sorted.iter().filter(|e| e["across"].as_bool().unwrap_or(false) == across) {
                    let s = format!("{} ({})", e["clue"].as_str().unwrap_or(""), e["len"].as_u64().unwrap_or(0));
                    let lines = wrap_css(p, &s, fs, clue_text_w, c);
                    h += lines.len() as f32 * fs * 1.25 + 4.0;
                }
                if h > best {
                    best = h;
                }
            }
            best
        };

        // The board fills the full width (576 - 2*14 = 548), the clock row sits under it, and the clues
        // take whatever height is left, shrinking their font until they fit.
        let timer_h = 40.0;
        let grid_size = inner_w;
        let fixed = header_h + timer_h + GAP * 3.0 + grid_size;
        let room_for_clues = (inner_h - fixed).max(60.0);
        let mut fs = 21.0_f32;
        while fs > 11.0 && clues_h(fs) > room_for_clues {
            fs -= 1.0;
        }
        let clues_height = clues_h(fs);

        let clues_y = PAD_T + header_h + GAP;
        let grid_y = clues_y + clues_height + GAP;
        let grid_x = PAD_X;

        // Clue columns: two equal columns 12px apart, h3 14px gold, 26px right-aligned number gutter.
        for (ci, across) in [(0usize, true), (1usize, false)] {
            let x = PAD_X + ci as f32 * (col_w + 12.0);
            let mut y = clues_y;
            txt(p, c, x, y, Align2::LEFT_TOP, if across { "ACROSS" } else { "DOWN" }, F_S8, 14.0, GOLD);
            y += 19.0 + 5.0;
            for e in sorted.iter().filter(|e| e["across"].as_bool().unwrap_or(false) == across) {
                let num = e["n"].as_u64();
                let solved = e["solved"].as_bool().unwrap_or(false);
                let clue = e["clue"].as_str().unwrap_or("");
                let len = e["len"].as_u64().unwrap_or(0);
                let line_h = fs * 1.25;
                let num_str = num.map(|v| v.to_string()).unwrap_or_default();
                let num_col = if solved { rgb(86, 102, 138) } else { MUTED };
                txt(p, c, x + 26.0, y + 2.0, Align2::RIGHT_TOP, &num_str, F_S8, fs, num_col);
                let text = format!("{clue} ({len})");
                let lines = wrap_css(p, &text, fs, clue_text_w, c);
                let col = if solved { rgb(86, 102, 138) } else { INK };
                for (li, line) in lines.iter().enumerate() {
                    let ly = y + 2.0 + li as f32 * line_h;
                    txt(p, c, x + 32.0, ly, Align2::LEFT_TOP, line, F_S8, fs, col);
                    if solved {
                        let lw = measure(p, line, F_S8, fs, c);
                        let mid = ly + fs * 0.62;
                        p.line_segment([c.pt(x + 32.0, mid), c.pt(x + 32.0 + lw, mid)], Stroke::new((1.0 * c.s).max(1.0), col));
                    }
                }
                y += lines.len() as f32 * line_h + 4.0;
            }
        }

        // Board: full width, numbers in the top-left of starting cells.
        let grid = snap["grid"].as_array().cloned().unwrap_or_default();
        let n = grid.len().max(1);
        let cell_fs = ((grid_size / n as f32) * 0.5).max(7.0);
        draw_grid(p, c, &grid, grid_x, grid_y, grid_size, cell_fs, true, Some(fs), now);

        // Clock under the puzzle: 40px mono clock + 14px uppercase label, baseline aligned, centred.
        let phase = snap["phase"].as_str().unwrap_or("play");
        let playing = phase == "play";
        let clock_text = fmt_clock_secs(if playing { snap["time_left"].as_u64().unwrap_or(0) } else { snap["countdown"].as_u64().unwrap_or(0) });
        let clock_col = if playing && snap["time_left"].as_u64().unwrap_or(99) <= 30 { rgb(255, 93, 93) } else { GOLD };
        let label_text = if playing { "TIME LEFT" } else if phase == "reveal" { "TIME'S UP" } else { "NEXT BOARD" };
        let cw = measure(p, &clock_text, F_DM, 40.0, c);
        let lw = measure(p, label_text, F_S8, 14.0, c) + 14.0 * 0.12 * label_text.len() as f32;
        let total = cw + 10.0 + lw;
        let tx = 576.0 * 0.5 - total * 0.5;
        let ty = grid_y + grid_size + GAP;
        txt(p, c, tx, ty + 20.0, Align2::LEFT_CENTER, &clock_text, F_DM, 40.0, clock_col);
        txt(p, c, tx + cw + 10.0, ty + 38.0, Align2::LEFT_BOTTOM, label_text, F_S8, 14.0, MUTED);
    }

    /// Overlay card (same for both pages): dim the stage, confetti on solved, centred card with
    /// eyebrow, h2, leader rows and the "Next board in" pill.
    fn draw_end_overlay(&self, p: &Painter, c: Geo, snap: &Value, phase: &str, now: i64) {
        if phase != "solved" && phase != "timeup" {
            return;
        }
        p.rect_filled(c.rect(0.0, 0.0, 576.0, 1024.0), CornerRadius::ZERO, a(rgb(6, 10, 20), 0.72));

        // Confetti behind the card when the board is solved.
        if phase == "solved" {
            const PALETTE: [Color32; 7] = [
                Color32::from_rgb(255, 201, 77),
                Color32::from_rgb(74, 222, 128),
                Color32::from_rgb(125, 211, 252),
                Color32::from_rgb(244, 114, 182),
                Color32::from_rgb(167, 139, 250),
                Color32::from_rgb(249, 115, 22),
                Color32::from_rgb(232, 238, 252),
            ];
            let t = (now - self.solved_at).max(0) as f32 / 1000.0;
            let hash01 = |n: f32| -> f32 {
                let x = (n * 12.9898).sin() * 43758.5453;
                x - x.floor()
            };
            for i in 0..70 {
                let h1 = hash01(i as f32 * 7.0 + 1.0);
                let h2 = hash01(i as f32 * 13.0 + 5.0);
                let h3 = hash01(i as f32 * 29.0 + 11.0);
                let speed = 0.085 + h2 * 0.09;
                let life = (t * speed + h1) % 1.0;
                let sway = (t * 1.7 + h3 * 6.28).sin() * (14.0 + h2 * 18.0);
                let x = 18.0 + h2 * (576.0 - 36.0) + sway;
                let y = 10.0 + life * (1024.0 - 20.0);
                let ang = t * (1.4 + h3 * 2.2) + h1 * 6.28;
                let half = 5.0 + h3 * 4.0;
                let dx = ang.cos() * half;
                let dy = ang.sin() * half;
                let col = PALETTE[(h1 * 7.0) as usize % 7];
                let alpha = 0.92 * (1.0 - life * life * life);
                p.line_segment([c.pt(x - dx, y - dy), c.pt(x + dx, y + dy)], Stroke::new((3.2 * c.s).max(1.0), a(col, alpha)));
            }
        }

        let card_w: f32 = 470.0_f32.min(576.0 * 0.92);
        let card_x = (576.0 - card_w) * 0.5;
        let inner_w = card_w - 26.0 * 2.0;
        // Word Finder always uses the same PUZZLE COMPLETE / Leaders card, timed out or solved,
        // so its card matches the crossword's puzzle-complete box word for word and line for line.
        let (eyebrow, title) = if phase == "solved" || self.mode == 1 {
            ("PUZZLE COMPLETE", "Leaders")
        } else {
            ("TIME'S UP", "Next board")
        };
        // Both the puzzle-complete and time's-up cards carry the leader rows, so they look the same.
        let arr = snap["scores"].as_array().cloned().unwrap_or_default();
        let scores: Vec<(String, u64)> = arr
            .iter()
            .take(5)
            .map(|s| (s["name"].as_str().unwrap_or("").to_string(), s["points"].as_u64().unwrap_or(0)))
            .collect();
        let rows: Vec<(String, u64)> = if scores.is_empty() {
            vec![("No scores".to_string(), u64::MAX)]
        } else {
            scores
        };
        let row_h = 22.0 * 1.2 + 16.0 + 2.0; // padding 8px top/bottom + 1px borders
        let row_gap = 6.0;
        let eyebrow_h = 15.0 * 1.2;
        let title_h = 34.0 * 1.2;
        let pill_h = 38.0;
        let card_h = 20.0
            + eyebrow_h
            + 6.0
            + title_h
            + 12.0
            + rows.len() as f32 * (row_h + row_gap)
            + 14.0
            + pill_h
            + 16.0;
        let card_y = ((1024.0 - card_h) * 0.5).max(0.0);
        // Card: #0f172a, 16px radius, 2px accent border, soft shadow.
        for k in 0..6 {
            let grow = 6.0 + k as f32 * 5.0;
            p.rect_filled(
                c.rect(card_x - grow * 0.3, card_y + 18.0 - grow * 0.2, card_w + grow * 0.6, card_h + grow * 0.4),
                c.cr(16.0 + grow * 0.5),
                a(Color32::BLACK, 0.06),
            );
        }
        p.rect_filled(c.rect(card_x, card_y, card_w, card_h), c.cr(16.0), rgb(15, 23, 42));
        p.rect_stroke(c.rect(card_x, card_y, card_w, card_h), c.cr(16.0), Stroke::new((2.0 * c.s).max(1.0), GOLD), StrokeKind::Inside);

        let cx = 576.0 * 0.5;
        let mut y = card_y + 20.0;
        txt(p, c, cx, y, Align2::CENTER_TOP, eyebrow, F_S8, 15.0, GOLD);
        y += eyebrow_h + 6.0;
        txt(p, c, cx, y, Align2::CENTER_TOP, title, F_S8, 34.0, INK);
        y += title_h + 12.0;

        for (i, (name, pts)) in rows.iter().enumerate() {
            let item_x = card_x + 26.0;
            let item = c.rect(item_x, y, inner_w, row_h);
            p.rect_filled(item, c.cr(9.0), a(Color32::WHITE, 0.045));
            p.rect_stroke(item, c.cr(9.0), Stroke::new((1.0 * c.s).max(1.0), rgb(36, 50, 79)), StrokeKind::Inside);
            let mid = y + row_h * 0.5;
            let rank_col = if i == 0 { GOLD } else { MUTED };
            txt(p, c, item_x + 10.0, mid, Align2::LEFT_CENTER, &format!("{}", i + 1), F_S8, 22.0, rank_col);
            txt(
                p,
                c,
                item_x + 10.0 + 30.0 + 10.0,
                mid,
                Align2::LEFT_CENTER,
                &fit_text(p, name, F_S8, 22.0, c, inner_w - 20.0 - 30.0 - 10.0 - 60.0),
                F_S8,
                22.0,
                INK,
            );
            if *pts != u64::MAX {
                txt(p, c, item_x + inner_w - 10.0, mid, Align2::RIGHT_CENTER, &pts.to_string(), F_S8, 22.0, rgb(74, 222, 128));
            }
            y += row_h + row_gap;
        }

        // Countdown under the card content: just the label and the mono clock, no box around it.
        let count = fmt_clock_secs(snap["countdown"].as_u64().unwrap_or(0));
        let pl_text = "NEXT BOARD IN";
        let pl_w = measure(p, pl_text, F_S8, 14.0, c) + 14.0 * 0.14 * pl_text.len() as f32;
        let cnt_w = measure(p, &count, F_DM, 38.0, c);
        let total_w = pl_w + 14.0 + cnt_w;
        let pill_x = cx - total_w * 0.5;
        let mid_y = y + 14.0 + 19.0;
        txt(p, c, pill_x, mid_y, Align2::LEFT_CENTER, pl_text, F_S8, 14.0, MUTED);
        txt(p, c, pill_x + pl_w + 14.0, mid_y, Align2::LEFT_CENTER, &count, F_DM, 38.0, GOLD);
    }

    fn draw_vote(&self, ctx: &egui::Context, now: i64) {
        let screen = ctx.screen_rect();
        let s = (screen.width() / STAGE_W).min(screen.height() / STAGE_H).max(0.05);
        let size = Vec2::new(STAGE_W * s, STAGE_H * s);
        let origin = screen.center() - size * 0.5;
        let stage = Rect::from_min_size(origin, size);
        let g = Geo { ox: origin.x, oy: origin.y, s };
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("pack-vote")));
        let p = p.with_clip_rect(stage.intersect(screen));
        p.rect_filled(stage, CornerRadius::ZERO, a(rgb(6, 10, 20), 0.86));

        // The card grows by one row for each game.
        let games = self.games();
        let top = 405.0 + (GAMES - games) as f32 * 75.0;
        let card = g.rect(70.0, top, 940.0, 490.0 + games as f32 * 150.0);
        panel(&p, g, card, rgb(21, 29, 51), 30.0, a(GOLD, 0.65));
        txt(&p, g, 540.0, top + 80.0, Align2::CENTER_CENTER, "VOTE FOR THE NEXT GAME", F_B8, 58.0, GOLD);
        let keys = format!("TYPE {} OR {} IN CHAT", OPTION_KEYS[..games - 1].join(", "), OPTION_KEYS[games - 1]);
        txt(&p, g, 540.0, top + 144.0, Align2::CENTER_CENTER, &keys, F_B8, 30.0, MUTED);

        let t = self.vote.tally();
        let max = t.iter().copied().max().unwrap_or(0);
        for i in 0..games {
            let y = top + 210.0 + i as f32 * 150.0;
            let row = g.rect(110.0, y, 860.0, 130.0);
            let leading = t[i] == max && max > 0;
            let fill = if leading { mix(PANEL, GOLD, 0.16) } else { mix(PANEL, INK, 0.05) };
            panel(&p, g, row, fill, 22.0, a(if leading { GOLD } else { LINE }, if leading { 0.85 } else { 0.9 }));
            let badge = g.rect(130.0, y + 22.0, 86.0, 86.0);
            p.rect_filled(badge, g.cr(18.0), if leading { GOLD } else { rgb(42, 58, 92) });
            txt(&p, g, 130.0 + 43.0, y + 64.0, Align2::CENTER_CENTER, OPTION_KEYS[i], F_S8, 46.0, if leading { rgb(26, 20, 8) } else { INK });
            txt(&p, g, 244.0, y + 64.0, Align2::LEFT_CENTER, OPTION_NAMES[i], F_B8, 46.0, INK);
            let votes = format!("{} VOTE{}", t[i], if t[i] == 1 { "" } else { "S" });
            txt(&p, g, 944.0, y + 64.0, Align2::RIGHT_CENTER, &votes, F_B8, 40.0, if leading { GOLD } else { MUTED });
        }

        let left = ((self.vote.ends_at - now).max(0) as f64 / 1000.0).ceil() as i64;
        let foot = top + 250.0 + games as f32 * 150.0;
        txt(&p, g, 540.0, foot, Align2::CENTER_CENTER, "VOTING CLOSES IN", F_B8, 30.0, MUTED);
        txt(&p, g, 540.0, foot + 70.0, Align2::CENTER_CENTER, &format!("0:{:02}", left.max(0)), F_T7, 96.0, INK);
        txt(&p, g, 540.0, foot + 150.0, Align2::CENTER_CENTER, &format!("{} VOTES SO FAR", self.vote.total()), F_B8, 26.0, MUTED);
    }

    fn publish_state(&mut self, now: i64) {
        let game = if self.mode == 2 {
            self.tw_snap.clone()
        } else if self.mode == RING {
            self.ring.snapshot()
        } else if self.mode == 0 {
            self.cw.snapshot()
        } else {
            self.xs.snapshot()
        };
        let t = self.vote.tally();
        let options: Vec<Value> = (0..self.games())
            .map(|i| json!({ "key": OPTION_KEYS[i], "name": OPTION_NAMES[i], "votes": t[i] }))
            .collect();
        let state = json!({
            "pack": "live_game_pack",
            "mode": self.mode_name(),
            "mode_index": self.mode,
            "rounds_in_mode": self.rounds_in_mode,
            "rounds_per_game": rounds_per_game(),
            "vote": {
                "active": self.vote.active,
                "ends_in": if self.vote.active { ((self.vote.ends_at - now).max(0) as f64 / 1000.0).ceil() as i64 } else { 0 },
                "options": options,
            },
            "game": game,
        });
        if let Ok(mut slot) = self.shared.state_json.lock() {
            if let Ok(s) = serde_json::to_string(&state) {
                *slot = s;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_can_vote_for_all_four_games() {
        for (text, game) in [
            ("A", 0), ("b!", 1), (" c ", 2), ("D", 3), ("d", 3), ("4", 3), ("Ring Royale", 3), ("wrestling", 3), ("territory wars", 2), ("CROSSWORD", 0),
        ] {
            assert_eq!(parse_vote(text), Some(game), "{text}");
        }
        for text in ["", "E", "5", "red", "I vote", "ding"] {
            assert_eq!(parse_vote(text), None, "{text}");
        }
        let mut v = VoteState::default();
        for (id, game) in [("ana", 3), ("ben", 3), ("kim", 0), ("kim", 1)] {
            v.votes.insert(id.into(), game);
        }
        assert_eq!((v.tally(), v.total()), ([0, 1, 0, 2], 3), "a new vote replaces the old one");
    }
}
