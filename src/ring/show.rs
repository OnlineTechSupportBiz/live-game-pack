// Ring Royale: runs the show. Chat goes into the league, and the league's events come out as
// moves, sounds and names on the stage. Matches follow each other without anybody at the controls.
use super::canvas::{rgb, Canvas, Lettering, Rgba, Tex, GOLD};
use super::gpu::{Art, RingGpu};
use super::pose::{Act, Action};
use super::rules::{By, Event, League, Mode, Move, Phase, Records, Reply, COLORS, ROSTER, SPECIAL};
use super::sound::{Bank, Cue, Line, Mood, Sound};
use super::stage::{self, Burst, Model, Outcome, Picture, PinView, Who};
use super::viewers::Viewers;
use crate::config::{exe_dir, RingCfg};
use crate::rng::Mulberry32;
use eframe::egui::{self, TextureId};
use eframe::egui_wgpu::RenderState;
use rodio::mixer::Mixer;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

const TICKER: [&str; 8] = [
    "PICK A SIDE ONCE. EVERY COMMENT IS A CHEER",
    "FILL THE GOLD BAR FOR A FREE FINISHER",
    "TYPE DROPKICK TO CALL A MOVE",
    "TOP FAN IN EACH CORNER WEARS THE CROWN",
    "MORE FANS IN YOUR CORNER, MORE FINISHERS",
    "SHARE THE LIVE AND BRING BACKUP",
    "TYPE YOUR MOVE",
    "TYPE AN ACTION BELOW TO FIGHT",
];

/// Fans who must pick a corner before the bell can ring.
const FANS_TO_START: u32 = 1;

/// A move on screen. `p` is its clock from 0 to 1 and `hold` keeps it waiting behind a cut-in.
struct Clip {
    act: Act,
    side: usize,
    wrestler: usize,
    p: f64,
    hold: f64,
    fired: bool,
    damage: i32,
    heal: i32,
    by: Option<By>,
    title: bool,
    second: bool,
}

impl Clip {
    fn new(act: Act, side: usize, wrestler: usize) -> Self {
        Self { act, side, wrestler, p: 0.0, hold: 0.0, fired: false, damage: 0, heal: 0, by: None, title: false, second: false }
    }
}

fn length(act: Act) -> f64 {
    match act {
        Act::Slap => 0.8,
        Act::Block => 0.82,
        Act::Dropkick => 1.3,
        Act::Bodyslam => 1.51,
        Act::Reverse | Act::Save => 1.25,
        Act::Finisher => 2.04,
        Act::Pin => 2.5,
        Act::Cheer => 0.75,
        Act::Entrance => 2.56,
        Act::Win => 1.7,
        Act::Heal => 0.9,
    }
}

/// The moment a move connects.
fn impact(act: Act) -> Option<f64> {
    match act {
        Act::Slap => Some(0.43),
        Act::Block => Some(0.44),
        Act::Dropkick => Some(0.47),
        Act::Bodyslam => Some(0.63),
        Act::Reverse | Act::Heal => Some(0.5),
        Act::Finisher => Some(0.65),
        Act::Save => Some(0.34),
        _ => None,
    }
}

/// Art and lettering that take a moment to prepare.
struct Look {
    letters: Lettering,
    pictures: Vec<(Tex, Art)>,
}

fn load_look() -> Look {
    macro_rules! wrestler {
        ($($n:literal)*) => { [$(include_bytes!(concat!("../../assets/ring/wrestlers/", $n, ".webp")).as_slice()),*] };
    }
    let portraits = wrestler!("00" "01" "02" "03" "04" "05" "06" "07" "08" "09" "10" "11" "12" "13" "14" "15");
    let mut files: Vec<(Tex, &[u8])> = vec![
        (Tex::Arena, include_bytes!("../../assets/ring/arena.webp")),
        (Tex::Icons, include_bytes!("../../assets/ring/icons.webp")),
    ];
    files.extend(portraits.into_iter().enumerate().map(|(i, b)| (Tex::Portrait(i), b)));
    let pictures = files.into_iter().filter_map(|(tex, bytes)| Art::decode(bytes).map_err(|e| eprintln!("ring royale art: {e}")).ok().map(|a| (tex, a))).collect();
    Look { letters: Lettering::new(), pictures }
}

fn save_path() -> PathBuf {
    let path = std::env::var("RING_SAVE_FILE").ok().filter(|p| !p.is_empty()).map(PathBuf::from);
    path.unwrap_or_else(|| exe_dir().unwrap_or_else(|| PathBuf::from(".")).join("data").join("ring-royale.json"))
}

/// Where the league lives between shows.
struct Store {
    path: PathBuf,
}

impl Store {
    fn open() -> (Self, Option<Records>) {
        let path = save_path();
        let saved = std::fs::read_to_string(&path).ok().and_then(|text| match serde_json::from_str(&text) {
            Ok(r) => Some(r),
            Err(e) => {
                // Keep the damaged file for a closer look instead of writing over it.
                eprintln!("ring royale save file could not be read ({e}); starting a new league");
                let _ = std::fs::rename(&path, path.with_extension("damaged.json"));
                None
            }
        });
        (Self { path }, saved)
    }

    fn save(&self, rec: &Records) {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // Swap in a finished file, so a crash can never leave half a save.
            let fresh = self.path.with_extension("new");
            std::fs::write(&fresh, serde_json::to_vec(rec)?)?;
            std::fs::rename(&fresh, &self.path)
        };
        if let Err(e) = write() {
            eprintln!("ring royale save failed: {e}");
        }
    }
}

pub struct Show {
    cfg: RingCfg,
    league: League,
    picture: Picture,
    viewers: Viewers,
    sound: Sound,
    mixer: Option<(Mixer, f32)>,
    look: Option<Receiver<Look>>,
    bank: Option<Receiver<Bank>>,
    pictures: Vec<(Tex, Art)>,
    canvas: Option<Canvas>,
    gpu: Option<RingGpu>,
    refused: bool,
    store: Option<Store>,
    crowd: Option<Crowd>,
    /// On screen right now, and prepared at least once.
    on: bool,
    prepared: bool,
    /// Seconds this game has been on screen, and the clock of the wrestlers.
    now: f64,
    sim: f64,
    freeze: f64,
    slow: f64,
    bell: f64,
    force_bell: bool,
    out_seq: u64,
    rest: f64,
    looks: [bool; 2],
    clip: Option<Clip>,
    pin_next: Option<usize>,
    outcome: Option<Outcome>,
    counted: u32,
    recent: Option<(Move, f64)>,
    blip_at: f64,
    crown_at: f64,
    taunt_at: f64,
    invited_at: f64,
    late_votes_until: f64,
    greeted: HashMap<String, f64>,
    board: Vec<(Who, f32)>,
    board_at: f64,
    dirty: bool,
    saved_at: f64,
}

impl Show {
    pub fn new(cfg: RingCfg, mixer: Option<(Mixer, f32)>, demo: bool, seed: u32) -> Self {
        // A demo crowd never touches the real league.
        let (store, saved) = if demo {
            (None, None)
        } else {
            let (store, saved) = Store::open();
            (Some(store), saved)
        };
        let fresh = saved.is_none();
        let mut league = League::new(saved, seed);
        league.match_seconds = cfg.match_seconds.clamp(15.0, 600.0);
        let delay = cfg.stream_delay_seconds.clamp(0.0, 30.0);
        league.pin_seconds = (4.0 + delay * 1.4).round();
        if let Some(mode) = Mode::parse(&cfg.tournament).filter(|m| fresh && *m != league.rec.mode) {
            league.rec.mode = mode;
            league.rec.season -= 1;
            league.restart(mode);
        }
        Self {
            league,
            picture: Picture::new(seed),
            viewers: Viewers::default(),
            sound: Sound::silent(),
            mixer,
            look: None,
            bank: None,
            pictures: Vec::new(),
            canvas: None,
            gpu: None,
            refused: false,
            store,
            crowd: demo.then(|| Crowd::new(seed)),
            on: false,
            prepared: false,
            now: 0.0,
            sim: 0.0,
            freeze: 0.0,
            slow: 0.0,
            bell: 0.0,
            force_bell: false,
            out_seq: 0,
            rest: 0.0,
            looks: [false; 2],
            clip: None,
            pin_next: None,
            outcome: None,
            counted: 0,
            recent: None,
            blip_at: -99.0,
            crown_at: -99.0,
            taunt_at: -99.0,
            invited_at: -99.0,
            late_votes_until: -1.0,
            greeted: HashMap::new(),
            board: Vec::new(),
            board_at: -99.0,
            dirty: false,
            saved_at: 0.0,
            cfg,
        }
    }

    /// Starts loading art and sound in the background. Called when a vote opens, so the game is
    /// ready before it can win.
    pub fn prepare(&mut self) {
        if std::mem::replace(&mut self.prepared, true) {
            return;
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(load_look()));
        self.look = Some(rx);
        if self.mixer.is_some() {
            let (tx, rx) = channel();
            std::thread::spawn(move || tx.send(Bank::render()));
            self.bank = Some(rx);
        }
    }

    /// Ring Royale takes the screen.
    pub fn enter(&mut self) {
        self.prepare();
        self.on = true;
        self.sound.switch(true);
        if self.league.bout.phase != Phase::Ready {
            self.league.next(self.mode_after());
        }
        self.load_match();
        self.sound.speak(&[Line::Welcome], true, 0.5, self.now);
    }

    pub fn leave(&mut self) {
        self.on = false;
        self.sound.switch(false);
        self.save();
    }

    /// Viewers were busy voting for a game, so they get the full time to pick a corner.
    pub fn reopen(&mut self) {
        self.bell = self.pick_time();
    }

    /// For a moment after a vote, a late "B" means the vote and not the blue corner.
    pub fn expect_late_votes(&mut self) {
        self.late_votes_until = self.now + 12.0;
    }

    /// True once the graphics card has turned Ring Royale down. The other games do not need it.
    pub fn refused(&self) -> bool {
        self.refused
    }

    fn quiet_for(&self) -> f64 {
        self.sound.quiet_for(self.now)
    }

    /// The bell countdown before a match: 30 seconds so chat has time to pick a corner.
    fn pick_time(&self) -> f64 {
        30.0
    }

    fn mode_after(&self) -> Mode {
        if self.cfg.rotate_tournaments {
            let at = Mode::ALL.iter().position(|m| *m == self.league.rec.mode).unwrap_or(0);
            Mode::ALL[(at + 1) % 4]
        } else {
            Mode::parse(&self.cfg.tournament).unwrap_or(self.league.rec.mode)
        }
    }

    fn who(&mut self, id: &str) -> Who {
        let name = self.league.fan_name(id);
        self.viewers.who(id, &name)
    }

    /// The round and the match number, for example "Quarterfinal" and "Match 2 / 4".
    fn round(&self) -> [String; 2] {
        let n = self.league.index();
        match self.league.rec.mode {
            Mode::Royale => ["Gauntlet".into(), format!("Bout {} / 15", n + 1)],
            mode => {
                let at = n + if mode == Mode::Tag { 8 } else { 0 };
                let (name, first, of) = if at < 8 {
                    ("Round of 16", 0, 8)
                } else if at < 12 {
                    ("Quarterfinal", 8, 4)
                } else if at < 14 {
                    ("Semifinal", 12, 2)
                } else {
                    return ["Final".into(), "Title bout".into()];
                };
                [name.into(), format!("Match {} / {of}", at - first + 1)]
            }
        }
    }

    fn record(&self, id: usize) -> String {
        let c = &self.league.rec.careers[id];
        if c.wins + c.losses == 0 {
            return "FIRST MATCH".into();
        }
        let count = |n: u32, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let titles = if c.titles > 0 { count(c.titles, "TITLE", "TITLES") + " · " } else { String::new() };
        format!("{titles}{} · {}", count(c.wins, "WIN", "WINS"), count(c.losses, "LOSS", "LOSSES"))
    }

    // ---- matches ----

    fn dress(&mut self) {
        self.looks = self.league.bout.ids().map(|id| self.league.alternate_look(id));
    }

    fn hp(&self) -> [f32; 2] {
        self.league.bout.hp.map(|h| h as f32)
    }

    fn load_match(&mut self) {
        self.sound.hush();
        self.clip = None;
        self.pin_next = None;
        (self.freeze, self.slow, self.counted) = (0.0, 0.0, 0);
        self.outcome = None;
        self.bell = self.pick_time();
        self.force_bell = false;
        self.dress();
        let hp = self.hp();
        self.picture.reset(hp);
    }

    fn ring_bell(&mut self) {
        let last = self.league.is_final();
        self.league.start();
        let hp = self.hp();
        self.picture.reset(hp);
        let id = self.league.bout.ids()[0];
        self.sound.play(Cue::Intro(id), self.now);
        self.clip = Some(Clip::new(Act::Entrance, 0, id));
        if last || self.quiet_for() > 2.1 {
            self.sound.speak(&[if last { Line::Final } else { Line::Bell }], true, 0.14, self.now);
        }
    }

    fn next_match(&mut self) {
        self.league.next(self.mode_after());
        self.load_match();
        self.save();
    }

    fn animate(&mut self, clip: Clip) {
        let mut clip = clip;
        clip.wrestler = self.league.bout.ids()[clip.side];
        if clip.act == Act::Finisher {
            clip.hold = 1.06;
            self.sound.play(Cue::Cut, self.now);
            let by = clip.by.as_ref().map(|b| (if b.crowd { "CHARGED BY " } else { "CALLED BY " }, b.id.clone()));
            let by = by.map(|(how, id)| format!("{how}{}", self.who(&id).name)).unwrap_or_default();
            self.picture.cut_in(clip.wrestler, clip.side, SPECIAL[clip.wrestler], by);
        }
        self.clip = Some(clip);
    }

    /// The move on screen connects.
    fn land(&mut self) {
        let Some(a) = &self.clip else { return };
        let (act, side, wrestler, damage, heal) = (a.act, a.side, a.wrestler, a.damage, a.heal);
        let by = a.by.as_ref().map(|b| b.id.clone());
        let by = by.map(|id| self.who(&id).name);
        let (cue, line, mv, word, size, delay) = match act {
            Act::Slap => (Cue::Slap, Line::Slap, Move::Slap, "SLAP".to_string(), 0.84, 0.08),
            Act::Block => (Cue::Block, Line::Block, Move::Block, "BLOCKED".into(), 0.84, 0.08),
            Act::Dropkick => (Cue::Dropkick, Line::Dropkick, Move::Dropkick, "DROPKICK".into(), 1.0, 0.20),
            Act::Bodyslam => (Cue::Bodyslam, Line::Bodyslam, Move::Bodyslam, "BODY SLAM".into(), 1.06, 0.34),
            Act::Reverse => (Cue::Reverse, Line::Reverse, Move::Reverse, "REVERSED".into(), 1.0, 0.08),
            Act::Finisher => (Cue::Finisher, Line::Finisher, Move::Finisher, SPECIAL[wrestler].to_uppercase(), 1.0, 0.1),
            Act::Heal => (Cue::Heal, Line::Heal, Move::Heal, format!("+{heal} HP"), 0.84, 0.08),
            Act::Save => (Cue::Save, Line::Save, Move::Save, "KICKOUT".into(), 1.0, 0.08),
            _ => return,
        };
        self.sound.play(cue, self.now);
        let mut notes = Vec::new();
        if damage > 0 {
            notes.push(format!("-{damage}"));
        }
        if let Some(name) = &by {
            notes.push(format!("BY {name}"));
            self.recent = Some((mv, self.now + 1.5));
        }
        self.picture.impact(act, side, damage);
        let own = matches!(act, Act::Heal | Act::Save | Act::Block);
        let mut b = Burst::new(word, side, if own { side } else { 1 - side }, notes.join("  "));
        (b.huge, b.size) = (act == Act::Finisher, size);
        self.picture.burst(b);
        self.freeze = match act {
            Act::Finisher => 0.16,
            Act::Bodyslam | Act::Reverse => 0.1,
            _ => 0.06,
        };
        if self.league.bout.pin.is_none() {
            self.sound.speak(&[line], matches!(act, Act::Save | Act::Finisher), delay, self.now);
        } else if damage > 0 {
            self.slow = 0.5;
        }
    }

    /// Runs the move on screen, including freeze frames and slow motion.
    fn step_action(&mut self, dt: f64) {
        let mut dt = dt;
        if self.freeze > 0.0 {
            self.freeze -= dt;
            return;
        }
        if self.slow > 0.0 {
            self.slow -= dt;
            dt *= 0.35;
        }
        self.sim += dt;
        let mut landed = false;
        if let Some(a) = &mut self.clip {
            if a.hold > 0.0 {
                a.hold -= dt;
                a.p = (a.p + dt / length(a.act)).min(0.13);
            } else {
                let pace = if a.act == Act::Finisher && a.p > 0.48 && a.p < 0.70 { 0.65 } else { 1.0 };
                a.p = (a.p + pace * dt / length(a.act)).min(1.0);
            }
            if !a.fired && a.p >= impact(a.act).unwrap_or(0.5) {
                a.fired = true;
                landed = true;
            }
            if a.act == Act::Entrance && a.p > 0.51 && !a.second {
                a.second = true;
                self.sound.play(Cue::Intro(self.league.bout.ids()[1]), self.now);
            }
        }
        if landed {
            self.land();
        }
        if self.clip.as_ref().is_some_and(|a| a.p >= 1.0 && !matches!(a.act, Act::Win | Act::Pin)) {
            self.clip = None;
        }
        if self.pin_next.is_some() && self.clip.as_ref().map_or(true, |a| a.fired) {
            let side = self.pin_next.take().unwrap_or(0);
            self.animate(Clip::new(Act::Pin, side, 0));
            self.sound.play(Cue::Pin, self.now);
            self.sound.speak(&[Line::Pin], true, 0.18, self.now);
        }
    }

    // ---- what the league reports ----

    fn drain_events(&mut self) {
        for e in std::mem::take(&mut self.league.events) {
            self.dirty = true;
            self.on_event(e);
        }
    }

    fn pop(&mut self, side: usize, id: &str, note: impl Into<String>, big: bool) {
        let who = self.who(id);
        self.picture.pop(side, who, note, big);
    }

    fn shout(&mut self, id: &str, line: impl Into<String>, color: Rgba) {
        let who = self.who(id);
        self.picture.shout(who, line, color);
    }

    fn on_event(&mut self, e: Event) {
        let now = self.now;
        match e {
            Event::Return { id, days } => self.shout(&id, format!("DAY {days} IN A ROW"), GOLD),
            Event::Pick { side, id, first } => {
                self.pop(side, &id, if first { "JOINED" } else { "SWITCHED" }, true);
                self.sound.play(Cue::Join, now);
            }
            Event::Switch { side, id } => {
                self.pop(side, &id, "SWITCHED", true);
                self.sound.play(Cue::Join, now);
            }
            Event::Called { .. } => self.sound.play(Cue::Blip, now),
            Event::Charged { .. } => self.sound.play(Cue::Coin, now),
            Event::Captain { side, id, first } => {
                let m = &self.league.bout;
                let earned = m.score.get(&id).copied().unwrap_or(0.0) >= 6.0;
                if !first && earned && m.phase == Phase::Running && m.pin.is_none() && now - self.crown_at > 18.0 {
                    self.crown_at = now;
                    self.shout(&id, format!("TAKES THE {} CROWN", COLORS[side]), [rgb(0xff7f9a), rgb(0x5cc8ff)][side]);
                    self.sound.play(Cue::Crown, now);
                }
            }
            Event::Hype => {
                let mut b = Burst::new("HYPE MODE", 2, 0, "CHEERS COUNT DOUBLE");
                b.huge = true;
                self.picture.burst(b);
                self.picture.confetti(60);
                self.sound.play(Cue::Hype, now);
            }
            Event::Stand { side } => {
                self.picture.burst(Burst::new("LAST STAND", side, side, format!("{} CHEERS COUNT DOUBLE", COLORS[side])));
                self.sound.play(Cue::Cheer, now);
            }
            Event::Overtime => {
                self.picture.burst(Burst::new("OVERTIME", 2, 0, "NEXT LEAD WINS"));
                self.sound.play(Cue::Bell, now);
            }
            Event::Cheer { side, id, boost, first } => {
                if first {
                    self.pop(side, &id, "JOINED", true);
                    self.sound.play(Cue::Join, now);
                } else {
                    self.pop(side, &id, format!("+{boost}"), false);
                }
                if now - self.blip_at > 0.11 {
                    self.blip_at = now;
                    self.sound.play(Cue::Blip, now);
                }
                let m = &self.league.bout;
                if m.pin.is_none() {
                    if m.cheers[side] % 25 == 0 {
                        self.sound.speak(&[Line::Cheer], false, 0.0, now);
                    }
                    if self.clip.is_none() && self.sim - self.taunt_at > 4.5 {
                        self.taunt_at = self.sim;
                        self.animate(Clip::new(Act::Cheer, side, 0));
                    }
                }
            }
            Event::Armed { side, id, mv } => {
                self.pop(side, &id, mv.word(), true);
                self.sound.play(Cue::Block, now);
            }
            Event::Healed { side, id, heal } => {
                if self.clip.is_some() {
                    self.pop(side, &id, format!("+{heal} HP"), true);
                    self.sound.play(Cue::Heal, now);
                } else {
                    let by = By { name: String::new(), id, crowd: false };
                    self.animate(Clip { heal, by: Some(by), ..Clip::new(Act::Heal, side, 0) });
                }
            }
            Event::TagIn { side, id } => {
                self.dress();
                let wrestler = self.league.bout.ids()[side];
                self.sound.play(Cue::Intro(wrestler), now);
                self.sound.speak(&[Line::Name(wrestler)], true, 0.0, now);
                self.pop(side, &id, "TAG", true);
                self.animate(Clip { second: true, ..Clip::new(Act::Entrance, side, 0) });
            }
            Event::Hit { side, mv, damage, by } => {
                let act = match mv {
                    Move::Dropkick => Act::Dropkick,
                    Move::Bodyslam => Act::Bodyslam,
                    Move::Reverse => Act::Reverse,
                    Move::Finisher => Act::Finisher,
                    _ => Act::Slap,
                };
                self.animate(Clip { damage, by, ..Clip::new(act, side, 0) });
            }
            Event::Blocked { side } => self.animate(Clip::new(Act::Block, side, 0)),
            Event::Pin { side } => self.pin_next = Some(side),
            Event::Kickout { side, by, .. } => {
                self.pin_next = None;
                self.animate(Clip { by, ..Clip::new(Act::Save, side, 0) });
            }
            Event::Win { side, champion, mvp } => self.finish(side, champion, mvp),
            Event::Draw => self.no_result(),
        }
    }

    fn finish(&mut self, side: usize, champion: bool, mvp: Option<String>) {
        self.pin_next = None;
        self.animate(Clip { title: champion, ..Clip::new(Act::Win, side, 0) });
        let m = &self.league.bout;
        let (id, by_pin) = (m.ids()[side], m.by_pin);
        let partner = m.bench().map(|b| b[side]);
        let score = mvp.as_ref().and_then(|id| m.score.get(id)).copied().unwrap_or(0.0) as f32;
        let names = match m.partners {
            Some(p) => vec![Line::Name(m.pair[side]), Line::Name(p[side])],
            None => vec![Line::Name(id), if champion { Line::Champion } else { Line::Win }],
        };
        self.out_seq += 1;
        self.outcome = Some(Outcome {
            key: self.out_seq,
            draw: false,
            side,
            name: ROSTER[id],
            partner: partner.map(|p| ROSTER[p]),
            title: champion,
            mvp: mvp.map(|id| (self.who(&id), score)),
            next: self.league.up_next(),
            by_pin,
        });
        self.picture.confetti(if champion { 220 } else { 130 });
        self.sound.play(Cue::Win, self.now);
        self.sound.speak(&names, true, 0.32, self.now);
        self.rest = if champion { 16.0 } else { 9.0 };
        self.board_at = -99.0;
        self.save();
    }

    /// Time ran out with no move called: a draw, and the same pair goes again.
    fn no_result(&mut self) {
        self.pin_next = None;
        self.clip = None;
        self.out_seq += 1;
        self.outcome = Some(Outcome {
            key: self.out_seq,
            draw: true,
            side: 0,
            name: "",
            partner: None,
            title: false,
            mvp: None,
            next: self.league.up_next(),
            by_pin: false,
        });
        self.rest = 9.0;
        self.board_at = -99.0;
        self.dirty = true;
    }

    // ---- viewers ----

    /// One thing that happened in chat: a comment, taps, a follow or a share.
    pub fn action(&mut self, evt: &Value) {
        let user = evt.get("user").unwrap_or(&Value::Null);
        let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        // The host can paste instructions into chat without joining the fight. A plain RED or BLUE
        // during the pick screen is a pick, so the host can start a match on their own.
        if evt.get("host").and_then(Value::as_bool) == Some(true) {
            let plain = text(evt, if evt.get("text").is_some() { "text" } else { "comment" });
            let pick = plain.trim().trim_matches(|c: char| !c.is_alphanumeric());
            let ready = self.league.bout.phase == Phase::Ready;
            if !(ready && (pick.eq_ignore_ascii_case("red") || pick.eq_ignore_ascii_case("blue"))) {
                return;
            }
        }
        let id = text(user, "id");
        let id = if id.is_empty() { text(user, "name") } else { id };
        if id.is_empty() || id.len() > 200 {
            return;
        }
        let name = self.viewers.meet(&id, user, self.canvas.as_ref().map(|c| &c.letters));
        match evt.get("type").and_then(Value::as_str).unwrap_or("chat") {
            "chat" => self.comment(&id, &name, &text(evt, if evt.get("text").is_some() { "text" } else { "comment" })),
            "like" => {
                let count = evt.get("count").and_then(Value::as_f64).unwrap_or(1.0).clamp(1.0, 100.0) as u32;
                self.league.tap(&id, count);
                self.picture.hearts(count);
                self.drain_events();
            }
            "follow" => self.thank(&id, "just followed", GOLD),
            "subscribe" => self.thank(&id, "just subscribed", GOLD),
            "share" => self.thank(&id, "shared the fight", rgb(0x5ce1ff)),
            _ => {}
        }
    }

    fn comment(&mut self, id: &str, name: &str, text: &str) {
        let vote = text.trim().trim_matches(|c: char| !c.is_alphanumeric()).to_ascii_uppercase();
        if self.now < self.late_votes_until && matches!(vote.as_str(), "A" | "B" | "C" | "D" | "1" | "2" | "3" | "4") {
            return;
        }
        let side = self.league.rec.fans.get(id).and_then(|f| f.side).unwrap_or(0);
        let reply = self.league.say(id, text, name);
        self.drain_events();
        match reply {
            Reply::Silent | Reply::Done | Reply::Refused(_) => {}
            Reply::Note(note) => {
                self.pop(side, id, note, true);
                self.dirty = true;
                if self.league.bout.phase == Phase::Ready {
                    self.dress();
                }
            }
            Reply::Wait(side) => self.pop(side, id, "", false),
            Reply::Hello => {
                if self.now - self.invited_at > 12.0 && self.picture.quiet() {
                    self.invited_at = self.now;
                    self.shout(id, "TYPE RED OR BLUE TO JOIN", rgb(0xc9b8ff));
                }
            }
        }
    }

    /// One shout-out per person and kind every ten minutes.
    fn thank(&mut self, id: &str, line: &str, color: Rgba) {
        let key = format!("{line}|{id}");
        if self.greeted.get(&key).is_some_and(|t| self.now - t < 600.0) {
            return;
        }
        if self.greeted.len() > 4000 {
            let now = self.now;
            self.greeted.retain(|_, t| now - *t < 600.0);
        }
        self.greeted.insert(key, self.now);
        self.shout(id, line, color);
        self.picture.confetti(26);
        self.sound.play(Cue::Shout, self.now);
    }

    fn standings(&mut self) {
        if self.now - self.board_at < 0.45 {
            return;
        }
        self.board_at = self.now;
        let mut total = self.league.rec.night.points.clone();
        if self.league.bout.phase != Phase::Result {
            for (id, n) in &self.league.bout.score {
                *total.entry(id.clone()).or_insert(0.0) += n;
            }
        }
        let mut list: Vec<(String, f64)> = total.into_iter().filter(|(_, n)| *n >= 1.0).collect();
        list.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        self.board = list.into_iter().take(3).map(|(id, n)| (self.who(&id), n as f32)).collect();
    }

    // ---- running ----

    /// Moves the show along. Returns true when the next match comes up, which ends a round.
    pub fn advance(&mut self, dt: f64, voting: bool) -> bool {
        let dt = dt.clamp(0.0, 0.25);
        self.now += dt;
        self.pick_up_parts();
        if voting || self.canvas.is_none() {
            return false;
        }
        if let Some(mut crowd) = self.crowd.take() {
            for evt in crowd.act(dt, &self.league, self.rest) {
                self.action(&evt);
            }
            self.crowd = Some(crowd);
        }
        self.step_action(dt.min(0.2));
        self.league.tick(dt);
        self.drain_events();
        let mut next = false;
        match self.league.bout.phase {
            Phase::Ready => {
                // The bell rings as soon as the first fan picks a corner, or when skip forces it.
                self.bell = (self.bell - dt).max(0.0);
                let picks = self.league.picks();
                if self.force_bell || picks[0] + picks[1] >= FANS_TO_START {
                    self.force_bell = false;
                    self.ring_bell();
                }
            }
            Phase::Running => self.count_down(),
            Phase::Result => {
                self.rest -= dt;
                if self.rest <= 0.0 {
                    self.next_match();
                    next = true;
                }
            }
        }
        self.set_mood();
        if self.dirty && self.now - self.saved_at > 20.0 {
            self.save();
        }
        next
    }

    /// The mat gets a slap for each number of the count.
    fn count_down(&mut self) {
        let showing = self.clip.as_ref().is_some_and(|a| a.act == Act::Pin);
        let n = self.league.bout.pin.as_ref().filter(|p| showing && p.wait <= 0.0).map(|p| (((p.total - p.left) / (p.total / 3.0)) as u32 + 1).min(3));
        if let Some(n) = n.filter(|n| *n != self.counted) {
            self.counted = n;
            self.sound.play(Cue::Count, self.now);
        } else if n.is_none() {
            self.counted = 0;
        }
    }

    fn set_mood(&mut self) {
        let m = &self.league.bout;
        let act = self.clip.as_ref().map(|a| a.act);
        let mood = match m.phase {
            Phase::Ready => Mood::Rest,
            Phase::Result if act == Some(Act::Win) && self.rest > 3.0 => Mood::Win,
            Phase::Result => Mood::Rest,
            Phase::Running if m.pin.is_some() && act == Some(Act::Pin) => Mood::Pin,
            Phase::Running if m.surge > 0.0 || m.stand[0] || m.stand[1] => Mood::Hot,
            Phase::Running => Mood::Fight,
        };
        self.sound.mood(mood);
    }

    /// Jumps to the bell, to the end of the match or to the next match.
    pub fn skip(&mut self) {
        match self.league.bout.phase {
            Phase::Ready => {
                self.bell = 0.0;
                self.force_bell = true;
            }
            Phase::Running => self.league.bout.time = 0.0,
            Phase::Result => self.rest = 0.0,
        }
    }

    pub fn save(&mut self) {
        (self.dirty, self.saved_at) = (false, self.now);
        if let Some(store) = &self.store {
            store.save(&self.league.rec);
        }
    }

    /// Takes over art and sound once the background threads are done with them.
    fn pick_up_parts(&mut self) {
        if let Some(look) = self.look.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.look = None;
            self.pictures = look.pictures;
            self.canvas = Some(Canvas::new(look.letters));
        }
        if let Some(bank) = self.bank.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.bank = None;
            if let Some((mixer, volume)) = self.mixer.take() {
                self.sound = Sound::new(&mixer, bank, volume, self.cfg.music_volume.clamp(0.0, 1.0), self.cfg.announcer_volume.clamp(0.0, 1.0));
                if self.on {
                    self.sound.switch(true);
                    self.sound.speak(&[Line::Welcome], true, 0.3, self.now);
                }
            }
        }
    }

    // ---- drawing ----

    fn model(&mut self) -> Model {
        self.standings();
        let round = self.round();
        let board = self.board.clone();
        let ids = self.league.bout.ids();
        let captains = self.league.bout.captain.clone();
        let captain = captains.map(|id| id.map(|id| (self.who(&id), self.league.bout.score.get(&id).copied().unwrap_or(0.0) as f32)));
        let waiting: Vec<(usize, Move, String)> = self.league.bout.queue.iter().map(|q| (q.side, q.mv, q.id.clone())).collect();
        let queue = [0, 1].map(|side| waiting.iter().filter(|q| q.0 == side).map(|q| (q.1, self.who(&q.2))).collect());
        let extra = match self.league.rec.mode {
            Mode::Tag => Some("TYPE TAG ONCE TO BRING IN YOUR PARTNER"),
            Mode::Cage => Some("STEEL CAGE. HARDER HITS AND NO HEALING"),
            Mode::Royale => Some("THE WINNER STAYS IN THE RING"),
            Mode::Classic => None,
        };
        let mut ticker: Vec<String> = extra.into_iter().chain(TICKER).map(str::to_string).collect();
        if !self.cfg.next_show.trim().is_empty() {
            ticker.push(format!("NEXT SHOW: {}", self.cfg.next_show.trim().to_uppercase()));
        }
        let clip = self.clip.as_ref();
        let m = &self.league.bout;
        let running = m.phase == Phase::Running;
        Model {
            t: self.sim,
            phase: m.phase,
            mode: self.league.rec.mode,
            ids,
            looks: self.looks,
            bench: m.bench(),
            hp: m.hp.map(|h| h as f32),
            hold_hp: clip.is_some_and(|a| !a.fired && impact(a.act).is_some()),
            charge: m.momentum.map(|n| (n / 100.0) as f32),
            guards: m.guards,
            stand: m.stand,
            boost: if running { [m.boost(0), m.boost(1)] } else { [1; 2] },
            seconds: m.time.ceil() as u32,
            overtime: m.overtime,
            round,
            captain,
            queue,
            hype: m.hype as f32,
            surge: m.surge as f32,
            pin: m.pin.as_ref().map(|p| PinView {
                side: p.side,
                left: p.left as f32,
                total: p.total as f32,
                cheers: p.cheers,
                need: p.need,
                wait: !(p.wait <= 0.0 && clip.is_some_and(|a| a.act == Act::Pin)),
            }),
            picks: self.league.picks(),
            records: ids.map(|id| self.record(id)),
            bell: Some(self.bell as f32),
            board,
            ticker,
            act: clip.map(|a| Action { act: a.act, side: a.side, p: a.p, wrestler: a.wrestler }),
            title_act: clip.is_some_and(|a| a.title),
            result: self.outcome.clone(),
            recent: self.recent.filter(|(_, until)| self.now < *until).map(|r| r.0),
            saved: m.used.save.map(|n| n > 0),
        }
    }

    /// Moves the art to the graphics card a little at a time while the vote covers the screen.
    pub fn warm_up(&mut self, rs: &RenderState) {
        self.pick_up_parts();
        if self.canvas.is_some() {
            self.supply(rs, 2);
        }
    }

    fn supply(&mut self, rs: &RenderState, most: usize) {
        if self.gpu.is_none() && !self.refused {
            match RingGpu::start(rs) {
                Ok(gpu) => self.gpu = Some(gpu),
                Err(e) => {
                    self.refused = true;
                    eprintln!("ring royale cannot run on this graphics card, so chat votes without it: {e}");
                    // A Windows app has no console, so leave the reason beside the save file.
                    let note = save_path().with_extension("error.txt");
                    let _ = note.parent().map(std::fs::create_dir_all);
                    let _ = std::fs::write(note, e);
                }
            }
        }
        let Some(gpu) = self.gpu.as_mut() else { return };
        for (tex, art) in self.pictures.drain(..most.min(self.pictures.len())) {
            gpu.add_picture(tex, &art);
        }
    }

    /// Draws the stage at a size in pixels. None while the art is still loading.
    pub fn draw(&mut self, rs: &RenderState, size: [u32; 2], dt: f64) -> Option<TextureId> {
        self.canvas.as_ref()?;
        self.supply(rs, usize::MAX);
        let model = self.model();
        let (canvas, gpu) = (self.canvas.as_mut()?, self.gpu.as_mut()?);
        for (n, art) in self.viewers.arrived() {
            gpu.add_picture(Tex::Photo(n), &art);
        }
        for n in self.viewers.retire() {
            gpu.drop_picture(Tex::Photo(n));
        }
        canvas.begin(size[0] as f32 / stage::W);
        let scene = self.picture.draw(canvas, &model, dt.clamp(0.0, 0.1) as f32);
        if let Some(s) = &scene {
            let cast: Vec<(usize, usize, bool)> = s.bodies.iter().map(|b| (b.wrestler, b.side, b.alternate)).collect();
            gpu.dress(&cast);
        }
        Some(gpu.render(rs, canvas, scene.as_ref(), size))
    }

    /// What the local API reports about this game.
    pub fn snapshot(&mut self) -> Value {
        self.standings();
        let board: Vec<Value> = self.board.iter().map(|(w, n)| json!({"name": w.name, "points": n.round()})).collect();
        let captain = self.league.bout.captain.clone().map(|id| id.map(|id| self.who(&id).name));
        let (rec, m) = (&self.league.rec, &self.league.bout);
        let ids = m.ids();
        let picks = self.league.picks();
        let corner = |i: usize| {
            json!({
                "wrestler": ROSTER[ids[i]], "hp": m.hp[i], "finisher": m.momentum[i].floor(), "guard": m.guards[i].map(|g| g.word()),
                "fans": picks[i], "captain": captain[i],
            })
        };
        json!({
            "phase": match m.phase { Phase::Ready => "pick", Phase::Running => "fight", Phase::Result => "result" },
            "tournament": rec.mode.label(), "season": rec.season, "match": self.league.index() + 1, "matches": rec.mode.matches(), "round": self.round(),
            "red": corner(0), "blue": corner(1),
            "time_left": match m.phase { Phase::Ready => self.bell, Phase::Running => m.time, Phase::Result => self.rest }.max(0.0).ceil(),
            "overtime": m.overtime, "hype": m.hype.floor(), "hype_mode": m.surge > 0.0,
            "pin": m.pin.as_ref().map(|p| json!({"down": COLORS[1 - p.side], "cheers": p.cheers.min(p.need), "need": p.need, "left": p.left.ceil()})),
            "winner": m.winner.map(|i| ROSTER[ids[i]]),
            "draw": m.phase == Phase::Result && m.winner.is_none(),
            "top_fans": board,
        })
    }

    /// Shown for the moment before the art is ready.
    pub fn draw_loading(p: &egui::Painter, area: egui::Rect) {
        p.rect_filled(area, 0.0, egui::Color32::from_rgb(9, 5, 18));
        let size = area.width() / 12.0;
        p.text(area.center(), egui::Align2::CENTER_CENTER, "RING ROYALE", egui::FontId::proportional(size), egui::Color32::from_rgb(255, 217, 46));
    }
}

impl Drop for Show {
    fn drop(&mut self) {
        if self.dirty {
            self.save();
        }
    }
}

/// Make-believe viewers for the demo.
struct Crowd {
    fans: Vec<DemoFan>,
    rng: Mulberry32,
    owed: f64,
    taps: f64,
    social: f64,
    swapped: bool,
}

struct DemoFan {
    user: Value,
    side: usize,
    keen: f64,
}

impl Crowd {
    fn new(seed: u32) -> Self {
        let mut rng = Mulberry32::new(seed ^ 0x51ed);
        let fans = crate::demo::ROSTER
            .iter()
            .enumerate()
            .map(|(i, (name, ..))| DemoFan { user: json!({"id": format!("demo-ring-{i}"), "name": name}), side: rng.range_usize(2), keen: 0.35 + rng.next_f64() * 1.3 })
            .collect();
        Self { fans, rng, owed: 0.0, taps: 0.0, social: 9.0, swapped: false }
    }

    fn act(&mut self, dt: f64, league: &League, rest: f64) -> Vec<Value> {
        const CHATTER: [&str; 15] = ["", "", "", "", "go", "lets go", "🔥🔥", "yesss", "slap", "dropkick", "dropkick", "slam", "heal", "block", "finisher"];
        let m = &league.bout;
        let n = self.fans.len();
        let down = m.pin.as_ref().map(|p| 1 - p.side).or_else(|| m.stand.iter().position(|s| *s));
        let mut out = Vec::new();
        self.owed = (self.owed + dt * n as f64 / 9.0).min(40.0);
        while self.owed >= 1.0 {
            self.owed -= 1.0;
            let (fan, luck, word) = (self.rng.range_usize(n), self.rng.next_f64(), self.rng.range_usize(CHATTER.len()));
            let f = &self.fans[fan];
            if luck > f.keen && Some(f.side) != down {
                continue;
            }
            let extra = if m.pin.is_none() { CHATTER[word] } else if self.rng.next_f64() < 0.02 { "save" } else { "" };
            out.push(json!({"type": "chat", "user": f.user, "text": format!("{} {extra}", ["red", "blue"][f.side])}));
        }
        self.taps += dt * n as f64 * 0.7;
        if self.taps >= 4.0 {
            let count = self.taps.floor().min(100.0);
            self.taps -= count;
            out.push(json!({"type": "like", "user": self.fans[self.rng.range_usize(n)].user, "count": count}));
        }
        self.social -= dt;
        if self.social <= 0.0 {
            self.social = 14.0 + self.rng.next_f64() * 12.0;
            let kind = if self.rng.next_f64() < 0.6 { "follow" } else { "share" };
            out.push(json!({"type": kind, "user": self.fans[self.rng.range_usize(n)].user}));
        }
        // Some fans change corners between matches.
        let over = m.phase == Phase::Result && rest > 0.0;
        if over && !self.swapped {
            for f in &mut self.fans {
                if self.rng.next_f64() < 0.5 {
                    f.side = 1 - f.side;
                }
            }
        }
        self.swapped = over;
        out
    }
}
