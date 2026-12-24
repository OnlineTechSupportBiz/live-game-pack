// Ring Royale: match rules and league records. There is no drawing, sound or networking in here.
// Viewers only ever spend Ring Coins, which are free points with no cash value.
use super::chat::{self, Call};
use crate::rng::Mulberry32;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};

pub const COLORS: [&str; 2] = ["RED", "BLUE"];
pub const ROSTER: [&str; 16] = [
    "Scarlett Havoc", "Diamond Fury", "Raven Riot", "Texas Trouble", "Jade Viper", "Brooklyn Bombshell", "Arctic Angel", "Lola Loco",
    "Queen Karma", "Storm Santiago", "Midnight Mercy", "Roxie Rampage", "Velvet Venom", "Savannah Steel", "Nova Knockout", "Katana Rose",
];
/// Signature finisher of each wrestler, in roster order.
pub const SPECIAL: [&str; 16] = [
    "Crimson Crash", "Diamond Crush", "Raven Spin", "Rodeo Drop", "Viper Strike", "Blockbuster", "Avalanche", "Lucha Launch",
    "Royal Decree", "Hurricane Press", "Midnight Twist", "Riot Dive", "Venom Rush", "Steel Hammer", "Supernova", "Rose Dive",
];

/// Seconds of cheering the crowd meters remember.
const MEMORY: f64 = 12.0;
/// Share of the kickout bar a last stand can fill in advance.
const BANKED: f64 = 0.5;
const MAX_FANS: usize = 4000;
/// A break this long starts a new show for the "top fans tonight" board.
const NIGHT_GAP_MS: i64 = 4 * 3600 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Move {
    Slap,
    Block,
    Dropkick,
    Bodyslam,
    Heal,
    Reverse,
    Finisher,
    Save,
    Tag,
}

impl Move {
    pub fn cost(self) -> i64 {
        match self {
            Move::Slap => 10,
            Move::Block => 15,
            Move::Dropkick => 25,
            Move::Bodyslam | Move::Heal => 50,
            Move::Reverse => 75,
            Move::Finisher => 150,
            Move::Save => 200,
            Move::Tag => 0,
        }
    }

    /// Damage of the attacks. Everything else returns None.
    pub fn damage(self) -> Option<i32> {
        match self {
            Move::Slap => Some(6),
            Move::Dropkick => Some(12),
            Move::Bodyslam => Some(19),
            Move::Finisher => Some(35),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Move::Slap => "SLAP",
            Move::Block => "BLOCK",
            Move::Dropkick => "DROPKICK",
            Move::Bodyslam => "SLAM",
            Move::Heal => "HEAL",
            Move::Reverse => "REVERSE",
            Move::Finisher => "FINISHER",
            Move::Save => "SAVE",
            Move::Tag => "TAG",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    #[default]
    Classic,
    Cage,
    Tag,
    Royale,
}

impl Mode {
    pub const ALL: [Mode; 4] = [Mode::Classic, Mode::Cage, Mode::Tag, Mode::Royale];

    pub fn matches(self) -> usize {
        if self == Mode::Tag { 7 } else { 15 }
    }

    pub fn label(self) -> &'static str {
        match self {
            Mode::Classic => "Classic",
            Mode::Cage => "Steel cage",
            Mode::Tag => "Tag team",
            Mode::Royale => "Royale",
        }
    }

    pub fn parse(name: &str) -> Option<Mode> {
        match name.trim().to_ascii_lowercase().as_str() {
            "classic" => Some(Mode::Classic),
            "cage" | "steel cage" => Some(Mode::Cage),
            "tag" | "tag team" => Some(Mode::Tag),
            "royale" | "gauntlet" => Some(Mode::Royale),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The versus screen: viewers pick a corner before the bell.
    Ready,
    Running,
    Result,
}

/// Who set off a move. `crowd` marks a finisher that cheering paid for.
#[derive(Clone, Debug, PartialEq)]
pub struct By {
    pub id: String,
    pub name: String,
    pub crowd: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Return { id: String, days: u32 },
    Pick { side: usize, id: String, first: bool },
    Switch { side: usize, id: String },
    Called { side: usize, id: String, mv: Move },
    Charged { side: usize },
    Captain { side: usize, id: String, first: bool },
    Hype,
    Stand { side: usize },
    Overtime,
    Cheer { side: usize, id: String, boost: u32, first: bool },
    Armed { side: usize, id: String, mv: Move },
    Healed { side: usize, id: String, heal: i32 },
    TagIn { side: usize, id: String },
    /// An attack that landed. A reversal lands as `Move::Reverse` for the defender.
    Hit { side: usize, mv: Move, damage: i32, by: Option<By> },
    Blocked { side: usize },
    Pin { side: usize },
    Kickout { side: usize, by: Option<By>, free: bool },
    Win { side: usize, champion: bool, mvp: Option<String> },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Career {
    pub wins: u32,
    pub losses: u32,
    pub titles: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Fan {
    pub name: String,
    pub coins: i64,
    pub day: String,
    #[serde(default)]
    pub days: u32,
    #[serde(default)]
    pub club: Option<usize>,
    #[serde(default)]
    pub wins: u32,
    #[serde(default)]
    pub matches: u32,
    #[serde(default)]
    pub mvps: u32,
    /// Vote for the style of a future recruit, 1 to 3.
    #[serde(default)]
    pub recruit: Option<u8>,
    #[serde(skip)]
    pub side: Option<usize>,
    #[serde(skip)]
    heard: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Row {
    pub pair: [usize; 2],
    pub winner: usize,
    #[serde(default)]
    pub partner: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Title {
    pub season: u32,
    pub mode: Mode,
    pub champion: usize,
    #[serde(default)]
    pub partner: Option<usize>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Night {
    pub at: i64,
    pub points: HashMap<String, f64>,
}

/// Everything that outlives one match. This is what the save file holds.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Records {
    pub version: u32,
    pub mode: Mode,
    pub season: u32,
    pub seeds: Vec<usize>,
    pub results: Vec<Row>,
    pub careers: Vec<Career>,
    #[serde(default)]
    pub champion: Option<usize>,
    #[serde(default)]
    pub history: Vec<Title>,
    #[serde(default)]
    pub fans: HashMap<String, Fan>,
    /// Running total of gear votes per wrestler. Above zero means the alternate look.
    #[serde(default)]
    pub gear: Vec<i32>,
    #[serde(default)]
    pub ballots: HashMap<String, i32>,
    #[serde(default)]
    pub night: Night,
}

impl Default for Records {
    fn default() -> Self {
        Self {
            version: 1,
            mode: Mode::Classic,
            season: 1,
            seeds: (0..16).collect(),
            results: Vec::new(),
            careers: vec![Career::default(); 16],
            champion: None,
            history: Vec::new(),
            fans: HashMap::new(),
            gear: vec![0; 16],
            ballots: HashMap::new(),
            night: Night::default(),
        }
    }
}

impl Records {
    /// A save file is only trusted when the bracket in it can be played.
    fn sound(&self) -> bool {
        let mut seen = [false; 16];
        for &s in &self.seeds {
            if s < 16 {
                seen[s] = true;
            }
        }
        self.version == 1
            && self.seeds.len() == 16
            && seen.iter().all(|x| *x)
            && self.careers.len() == 16
            && self.gear.len() == 16
            && self.results.len() <= self.mode.matches()
            && self.results.iter().all(|r| r.winner < 16 && r.pair.iter().all(|p| *p < 16) && r.partner.map_or(true, |p| p < 16))
    }
}

#[derive(Clone, Debug)]
pub struct Pin {
    /// The corner on top.
    pub side: usize,
    /// Delay before the count starts, so the slam can finish on screen.
    pub wait: f64,
    pub left: f64,
    pub total: f64,
    pub cheers: u32,
    pub need: u32,
}

#[derive(Clone, Debug)]
pub struct Queued {
    pub id: String,
    pub name: String,
    pub side: usize,
    pub mv: Move,
}

#[derive(Clone, Debug, Default)]
pub struct Used {
    pub heal: [u32; 2],
    pub guard: [u32; 2],
    pub finisher: [u32; 2],
    pub save: [u32; 2],
}

/// One match.
#[derive(Clone, Debug)]
pub struct Bout {
    pub pair: [usize; 2],
    pub partners: Option<[usize; 2]>,
    pub tagged: [bool; 2],
    pub phase: Phase,
    pub hp: [i32; 2],
    /// Finisher bars, 0 to 100.
    pub momentum: [f64; 2],
    pub guards: [Option<Move>; 2],
    pub cheers: [u32; 2],
    pub time: f64,
    pub winner: Option<usize>,
    pub by_pin: bool,
    pub pin: Option<Pin>,
    pub overtime: bool,
    pub elapsed: f64,
    pub stand: [bool; 2],
    pub kickouts: [u32; 2],
    pub queue: Vec<Queued>,
    pub used: Used,
    pub score: HashMap<String, f64>,
    pub captain: [Option<String>; 2],
    /// Shared tap meter, 0 to 100, and seconds of hype mode left.
    pub hype: f64,
    pub surge: f64,
    pub joined: Vec<String>,
    joined_set: HashSet<String>,
    cooldown: f64,
    opening: f64,
    auto_delay: f64,
    last_side: Option<usize>,
    streak: u32,
    charged: VecDeque<By2>,
    rate: [f64; 2],
    bank: [f64; 2],
    rest_heal: [f64; 2],
    rest_guard: [f64; 2],
    tap_rate: f64,
    rng: u32,
}

#[derive(Clone, Debug)]
struct By2 {
    side: usize,
    id: String,
    name: String,
}

/// What came of one comment, for the note that flies up beside the viewer's name.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Silent,
    /// Cheered, picked, switched or called a move. Events carry the details.
    Done,
    Note(String),
    /// Between matches: the name still goes up in that corner.
    Wait(usize),
    /// A newcomer who has not picked a corner yet.
    Hello,
    CoinsShort { side: usize, coins: i64 },
    /// The move was refused, so the comment counted as a cheer.
    Refused(&'static str),
}

pub struct League {
    pub rec: Records,
    pub bout: Bout,
    pub events: Vec<Event>,
    pub match_seconds: f64,
    pub pin_seconds: f64,
    pace: [f64; 3],
    rng: Mulberry32,
}

fn today(shift: i64) -> String {
    (chrono::Local::now() + chrono::Duration::days(shift)).format("%Y-%m-%d").to_string()
}

fn now_ms() -> i64 {
    chrono::Local::now().timestamp_millis()
}

/// Names go on a public screen, so control and direction characters are dropped.
fn clean_name(name: &str) -> String {
    let kept: String = name
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200b}'..='\u{200f}'))
        .collect();
    kept.trim().chars().take(35).collect()
}

impl Bout {
    fn build(rec: &Records, seconds: f64, pace: [f64; 3], seed: u32) -> Self {
        let n = rec.results.len().min(rec.mode.matches() - 1);
        let opening = if rec.mode == Mode::Tag { 4 } else { 8 };
        let won = |i: usize| rec.results.get(i).map(|r| r.winner).unwrap_or(rec.seeds[i % 16]);
        let pair = if rec.mode == Mode::Royale {
            [if n > 0 { won(n - 1) } else { rec.seeds[0] }, rec.seeds[n + 1]]
        } else if n < opening {
            [rec.seeds[n * 2], rec.seeds[n * 2 + 1]]
        } else {
            [won(2 * (n - opening)), won(2 * (n - opening) + 1)]
        };
        let partners = (rec.mode == Mode::Tag).then(|| {
            pair.map(|id| {
                let at = rec.seeds.iter().position(|s| *s == id).unwrap_or(0);
                rec.seeds[(at + 8) % 16]
            })
        });
        Self {
            pair,
            partners,
            tagged: [false; 2],
            phase: Phase::Ready,
            hp: [100; 2],
            momentum: [0.0; 2],
            guards: [None; 2],
            cheers: [0; 2],
            time: seconds,
            winner: None,
            by_pin: false,
            pin: None,
            overtime: false,
            elapsed: 0.0,
            stand: [false; 2],
            kickouts: [0; 2],
            queue: Vec::new(),
            used: Used::default(),
            score: HashMap::new(),
            captain: [None, None],
            hype: 0.0,
            surge: 0.0,
            joined: Vec::new(),
            joined_set: HashSet::new(),
            cooldown: 0.0,
            opening: 0.0,
            auto_delay: 2.8,
            last_side: None,
            streak: 0,
            charged: VecDeque::new(),
            rate: [pace[0] * 0.8, pace[1] * 0.8],
            bank: [0.0; 2],
            rest_heal: [0.0; 2],
            rest_guard: [0.0; 2],
            tap_rate: pace[2] * 0.8,
            rng: seed.max(1),
        }
    }

    /// Wrestlers in the ring right now. A tag swaps in the partner.
    pub fn ids(&self) -> [usize; 2] {
        [0, 1].map(|i| match self.partners {
            Some(p) if self.tagged[i] => p[i],
            _ => self.pair[i],
        })
    }

    /// Partners waiting on the apron in a tag match.
    pub fn bench(&self) -> Option<[usize; 2]> {
        self.partners.map(|p| [0, 1].map(|i| if self.tagged[i] { self.pair[i] } else { p[i] }))
    }

    fn random(&mut self) -> f64 {
        self.rng = self.rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.rng as f64 / 4_294_967_296.0
    }

    /// Cheers that fill a finisher bar. The target follows the size of the crowd in that corner.
    fn need(&self, side: usize) -> f64 {
        let [a, b] = self.rate;
        (22.0 * (0.12 * (a + b) / 2.0 + 0.88 * self.rate[side])).max(8.0)
    }

    fn escape_need(&self, side: usize) -> u32 {
        let base = (self.rate[side] * 20.0).max(4.0);
        (base * [1.0, 1.6, 2.6, 4.2, 7.0][self.kickouts[side].min(4) as usize]).ceil() as u32
    }

    fn hype_need(&self) -> f64 {
        (self.tap_rate * 55.0).max(150.0)
    }

    /// How much one cheer counts: more in hype mode and more in a last stand.
    pub fn boost(&self, side: usize) -> u32 {
        1 + (self.surge > 0.0) as u32 + self.stand[side] as u32
    }

    fn join(&mut self, id: &str) {
        if self.joined_set.insert(id.to_string()) {
            self.joined.push(id.to_string());
        }
    }
}

impl League {
    pub fn new(saved: Option<Records>, seed: u32) -> Self {
        let rec = saved.filter(Records::sound).unwrap_or_default();
        let mut rng = Mulberry32::new(seed);
        let first = (rng.next_f64() * 4_294_967_295.0) as u32;
        let bout = Bout::build(&rec, 90.0, [0.0; 3], first);
        let mut league = Self { rec, bout, events: Vec::new(), match_seconds: 90.0, pin_seconds: 11.0, pace: [0.0; 3], rng };
        if league.rec.results.len() >= league.rec.mode.matches() {
            let mode = league.rec.mode;
            league.restart(mode);
        }
        league
    }

    /// Matches decided so far, not counting the one on screen.
    pub fn index(&self) -> usize {
        self.rec.results.len() - (self.bout.phase == Phase::Result) as usize
    }

    pub fn is_final(&self) -> bool {
        self.index() + 1 == self.rec.mode.matches()
    }

    pub fn alternate_look(&self, id: usize) -> bool {
        self.rec.gear.get(id).is_some_and(|v| *v > 0)
    }

    pub fn fan_name(&self, id: &str) -> String {
        self.rec.fans.get(id).map(|f| f.name.clone()).unwrap_or_else(|| "Fan".into())
    }

    /// Points since the show started. A gap of four hours starts a new night.
    fn night(&mut self) -> &mut Night {
        let now = now_ms();
        if now - self.rec.night.at > NIGHT_GAP_MS {
            self.rec.night = Night { at: now, points: HashMap::new() };
        }
        &mut self.rec.night
    }

    /// Finds or creates a viewer. First visits start with 100 coins and each new day adds 200.
    fn fan(&mut self, id: &str, name: &str) -> &mut Fan {
        let day = today(0);
        let shown = clean_name(name);
        let mut back = 0;
        let f = self.rec.fans.entry(id.to_string()).or_insert_with(|| Fan {
            name: String::new(), coins: 100, day: day.clone(), days: 1, club: None, wins: 0, matches: 0, mvps: 0, recruit: None, side: None, heard: None,
        });
        if !shown.is_empty() {
            f.name = shown;
        } else if f.name.is_empty() {
            f.name = "Fan".into();
        }
        if day > f.day {
            f.coins += 200;
            f.days = if f.day == today(-1) { f.days.max(1) + 1 } else { 1 };
            f.day = day;
            back = f.days;
        }
        if back > 1 {
            self.events.push(Event::Return { id: id.to_string(), days: back });
        }
        self.rec.fans.get_mut(id).expect("just added")
    }

    pub fn start(&mut self) {
        if self.bout.phase != Phase::Ready {
            return;
        }
        let picks = self.picks();
        let top = picks[0].max(picks[1]);
        let m = &mut self.bout;
        m.time = self.match_seconds;
        m.opening = 2.6;
        // The corner with more early picks starts with more of its finisher bar filled.
        if top > 0 {
            m.momentum = picks.map(|n| (40.0 * n as f64 / top as f64).round());
        }
        m.phase = Phase::Running;
    }

    fn reset_bout(&mut self) {
        for id in &self.bout.joined {
            if let Some(f) = self.rec.fans.get_mut(id) {
                f.side = None;
                f.heard = None;
            }
        }
        self.pace = [self.bout.rate[0], self.bout.rate[1], self.bout.tap_rate];
        let seed = (self.rng.next_f64() * 4_294_967_295.0) as u32;
        self.bout = Bout::build(&self.rec, self.match_seconds, self.pace, seed);
    }

    /// Moves on from a finished match. After a final it starts a new season in `mode_after`.
    pub fn next(&mut self, mode_after: Mode) {
        if self.bout.phase != Phase::Result {
            return;
        }
        if self.rec.results.len() >= self.rec.mode.matches() {
            self.restart(mode_after);
        } else {
            self.reset_bout();
        }
    }

    pub fn restart(&mut self, mode: Mode) {
        self.rec.mode = mode;
        self.rec.season += 1;
        let champ = self.rec.champion;
        let mut order: Vec<usize> = (0..16).filter(|i| Some(*i) != champ).collect();
        for j in (1..order.len()).rev() {
            let i = self.rng.range_usize(j + 1);
            order.swap(i, j);
        }
        if let Some(c) = champ {
            order.insert(0, c);
        }
        // An undefeated tag team returns together to defend the belt.
        if let (Mode::Tag, Some(last)) = (mode, self.rec.history.last()) {
            if let (Some(p), true) = (last.partner, Some(last.champion) == champ) {
                if let Some(j) = order.iter().position(|x| *x == p) {
                    order.swap(8, j);
                }
            }
        }
        self.rec.seeds = order;
        self.rec.results.clear();
        self.refund();
        self.reset_bout();
    }

    /// The next pairing, or None after a final.
    pub fn up_next(&self) -> Option<[usize; 2]> {
        if self.rec.results.len() >= self.rec.mode.matches() {
            return None;
        }
        Some(Bout::build(&self.rec, 1.0, [0.0; 3], 1).pair)
    }

    pub fn picks(&self) -> [u32; 2] {
        let mut n = [0; 2];
        for id in &self.bout.joined {
            if let Some(side) = self.rec.fans.get(id).and_then(|f| f.side) {
                n[side] += 1;
            }
        }
        n
    }

    fn refund(&mut self) {
        for q in std::mem::take(&mut self.bout.queue) {
            if let Some(f) = self.rec.fans.get_mut(&q.id) {
                f.coins += q.mv.cost();
            }
        }
    }

    fn points(&mut self, id: &str, side: usize, n: f64) {
        let m = &mut self.bout;
        let entry = m.score.entry(id.to_string()).or_insert(0.0);
        *entry += n;
        let now = *entry;
        if now < 3.0 || m.captain[side].as_deref() == Some(id) {
            return;
        }
        let takes = match &m.captain[side] {
            None => true,
            Some(c) => self.rec.fans.get(c).and_then(|f| f.side) != Some(side) || now > m.score.get(c).copied().unwrap_or(0.0),
        };
        if takes {
            let first = m.captain[side].is_none();
            m.captain[side] = Some(id.to_string());
            self.events.push(Event::Captain { side, id: id.to_string(), first });
        }
    }

    /// Puts a viewer in a corner. True when they were not in this match before.
    fn join(&mut self, id: &str, side: usize) -> bool {
        let f = self.rec.fans.get_mut(id).expect("known fan");
        let first = f.side.is_none();
        f.side = Some(side);
        self.bout.join(id);
        first
    }

    fn finish(&mut self, side: usize) {
        if self.bout.phase != Phase::Running {
            return;
        }
        self.refund();
        let m = &mut self.bout;
        let (winner, loser) = (m.pair[side], m.pair[1 - side]);
        m.by_pin = m.pin.is_some();
        m.phase = Phase::Result;
        m.winner = Some(side);
        m.cooldown = 0.0;
        m.pin = None;
        m.surge = 0.0;
        let partner = m.partners.map(|p| p[side]);
        if let Some(p) = m.partners {
            self.rec.careers[p[side]].wins += 1;
            self.rec.careers[p[1 - side]].losses += 1;
        }
        self.rec.results.push(Row { pair: m.pair, winner, partner });
        self.rec.careers[winner].wins += 1;
        self.rec.careers[loser].losses += 1;
        let champion = self.rec.results.len() == self.rec.mode.matches();
        if champion {
            self.rec.champion = Some(winner);
            self.rec.careers[winner].titles += 1;
            if let Some(p) = partner {
                self.rec.careers[p].titles += 1;
            }
            self.rec.history.push(Title { season: self.rec.season, mode: self.rec.mode, champion: winner, partner });
            if self.rec.history.len() > 200 {
                self.rec.history.remove(0);
            }
        }
        self.night().at = now_ms();
        let mut top: [Option<String>; 2] = [None, None];
        for id in self.bout.joined.clone() {
            let Some(f) = self.rec.fans.get_mut(&id) else { continue };
            f.matches += 1;
            f.coins += 25;
            if f.side == Some(side) {
                f.wins += 1;
                f.coins += 50;
            }
            if f.matches % 5 == 0 {
                f.coins += 100;
            }
            let pts = self.bout.score.get(&id).copied().unwrap_or(0.0);
            if pts > 0.0 {
                let total = self.rec.night.points.entry(id.clone()).or_insert(0.0);
                *total = ((*total + pts) * 10.0).round() / 10.0;
            }
            let Some(s) = f.side else { continue };
            let best = top[s].as_ref().map(|b| self.bout.score.get(b).copied().unwrap_or(0.0));
            if pts >= 1.0 && best.map_or(true, |b| pts > b) {
                top[s] = Some(id);
            }
        }
        let mvp = top[side].clone();
        if let Some(f) = mvp.as_ref().and_then(|id| self.rec.fans.get_mut(id)) {
            f.coins += 50;
            f.mvps += 1;
        }
        self.trim();
        self.events.push(Event::Win { side, champion, mvp });
    }

    /// Drops the longest-absent viewers so the save file never grows without end.
    fn trim(&mut self) {
        let total = self.rec.fans.len();
        if total <= MAX_FANS {
            return;
        }
        let mut idle: Vec<(String, u32, String)> = self
            .rec
            .fans
            .iter()
            .filter(|(id, _)| !self.bout.joined_set.contains(*id))
            .map(|(id, f)| (f.day.clone(), f.matches, id.clone()))
            .collect();
        idle.sort();
        for (_, _, id) in idle.into_iter().take(total - MAX_FANS + 400) {
            self.rec.fans.remove(&id);
            self.rec.night.points.remove(&id);
        }
        let fans = &self.rec.fans;
        self.rec.ballots.retain(|k, _| k.rsplit_once('|').is_some_and(|(id, _)| fans.contains_key(id)));
    }

    fn attack(&mut self, side: usize, mv: Move, by: Option<By>) {
        let cage = self.rec.mode == Mode::Cage;
        let m = &mut self.bout;
        let opponent = 1 - side;
        let guard = m.guards[opponent].take();
        if guard.is_some() {
            m.rest_guard[opponent] = 10.0;
        }
        m.cooldown = if mv == Move::Finisher { 3.2 } else { 1.35 };
        m.opening = m.cooldown + 1.5;
        m.auto_delay = m.cooldown + 1.7 + m.random() * 1.2;
        m.streak = if m.last_side == Some(side) { m.streak + 1 } else { 1 };
        m.last_side = Some(side);
        if guard == Some(Move::Block) {
            self.events.push(Event::Blocked { side: opponent });
            return;
        }
        let counter = guard == Some(Move::Reverse);
        let (attacker, target) = if counter { (opponent, side) } else { (side, opponent) };
        let own = mv.damage().unwrap_or(0);
        let base = if counter { own.max(18) } else { own };
        let damage = m.hp[target].min(if cage { (base as f64 * 1.2).round() as i32 } else { base });
        m.hp[target] -= damage;
        self.events.push(Event::Hit { side: attacker, mv: if counter { Move::Reverse } else { mv }, damage, by: if counter { None } else { by } });
        let m = &mut self.bout;
        if m.hp[target] <= 0 {
            let crowd = m.rate[0] > 0.05 || m.rate[1] > 0.05;
            let seconds = if crowd { self.pin_seconds } else { 6.0 };
            let need = m.escape_need(target);
            let banked = ((need as f64 * BANKED).floor() as u32).min(m.bank[target].round() as u32);
            m.pin = Some(Pin {
                side: attacker,
                wait: if !counter && mv == Move::Finisher { 2.3 } else { 0.9 },
                left: seconds,
                total: seconds,
                cheers: banked,
                need,
            });
            m.bank[target] = 0.0;
            m.stand[target] = false;
            self.events.push(Event::Pin { side: attacker });
        } else if !m.stand[target] && m.hp[target] <= 25 && m.hp[target] < m.hp[attacker] {
            m.stand[target] = true;
            m.bank[target] = 0.0;
            self.events.push(Event::Stand { side: target });
        }
    }

    fn escape(&mut self, by: Option<By>, free: bool) {
        let m = &mut self.bout;
        let Some(pin) = m.pin.take() else { return };
        let side = 1 - pin.side;
        m.hp[side] = if free { 15 } else { 30 };
        m.kickouts[side] += 1;
        m.stand[side] = true;
        m.bank[side] = 0.0;
        m.cooldown = 1.35;
        m.opening = m.cooldown + 1.5;
        m.auto_delay = 3.4;
        self.events.push(Event::Kickout { side, by, free });
    }

    /// Lets the finisher that cheering paid for go off.
    fn signature(&mut self) {
        let m = &mut self.bout;
        if m.cooldown > 0.0 || m.pin.is_some() {
            return;
        }
        let Some(c) = m.charged.pop_front() else { return };
        m.momentum[c.side] = 0.0;
        self.attack(c.side, Move::Finisher, Some(By { id: c.id, name: c.name, crowd: true }));
    }

    fn cheer(&mut self, id: &str, side: usize) {
        self.bout.cheers[side] += 1;
        self.bout.rate[side] += 1.0 / MEMORY;
        let first = self.join(id, side);
        self.points(id, side, 1.0);
        let name = self.fan_name(id);
        let m = &mut self.bout;
        if let Some(pin) = &mut m.pin {
            if pin.side != side {
                pin.cheers += 1;
            }
            let done = pin.cheers >= pin.need;
            self.events.push(Event::Cheer { side, id: id.to_string(), boost: 1, first });
            if done {
                self.escape(Some(By { id: id.to_string(), name, crowd: true }), true);
            }
            return;
        }
        if m.stand[side] {
            m.bank[side] += 1.0;
        }
        let boost = m.boost(side);
        if m.momentum[side] < 100.0 {
            m.momentum[side] = (m.momentum[side] + 100.0 * boost as f64 / m.need(side)).min(100.0);
            if m.momentum[side] >= 99.999 {
                m.momentum[side] = 100.0;
                m.charged.push_back(By2 { side, id: id.to_string(), name });
                self.events.push(Event::Charged { side });
            }
        }
        self.events.push(Event::Cheer { side, id: id.to_string(), boost, first });
    }

    fn pick(&mut self, id: &str, side: usize, name: &str) {
        let was = self.fan(id, name).side;
        let first = self.join(id, side);
        if first || was != Some(side) {
            self.events.push(Event::Pick { side, id: id.to_string(), first });
        }
    }

    /// Plays or lines up a paid move. The error says why it was refused, in words fit for the screen.
    fn play(&mut self, id: &str, side: usize, mv: Move) -> Result<(), Reply> {
        let no = |why: &'static str| Err(Reply::Refused(why));
        let mode = self.rec.mode;
        let m = &self.bout;
        match mv {
            Move::Heal if mode == Mode::Cage => return no("No healing in the cage"),
            Move::Tag if mode != Mode::Tag => return no("Tag matches only"),
            Move::Tag if m.tagged[side] => return no("Already tagged in"),
            Move::Tag if m.hp[side] > 85 => return no("Save the tag until she is hurt"),
            _ => {}
        }
        if let Some(pin) = &m.pin {
            if mv != Move::Save {
                return no("Pin! Cheer or use SAVE");
            }
            if pin.side == side {
                return no("Your wrestler is on top");
            }
            if m.used.save[side] > 0 {
                return no("SAVE is used up");
            }
        } else if mv == Move::Save {
            return no("SAVE only works while pinned");
        }
        if mv == Move::Heal {
            if m.hp[side] > 82 {
                return no("HEAL works at 82 HP or lower");
            }
            if m.used.heal[side] >= 2 {
                return no("Both heals are used");
            }
            if m.rest_heal[side] > 0.0 {
                return no("HEAL is recharging");
            }
        }
        if matches!(mv, Move::Block | Move::Reverse) {
            if m.guards[side].is_some() {
                return no("Defense already armed");
            }
            if m.used.guard[side] >= 3 {
                return no("All three defenses are used");
            }
            if m.rest_guard[side] > 0.0 {
                return no("Defense is recharging");
            }
        }
        if mv == Move::Finisher && m.used.finisher[side] > 0 {
            return no("One bought finisher per match");
        }
        if mv.damage().is_some() {
            if m.queue.iter().any(|q| q.id == id) {
                return no("Your move is already up next");
            }
            if m.queue.iter().filter(|q| q.side == side).count() >= 3 {
                return no("Three moves are already up next");
            }
        }
        let coins = self.rec.fans.get(id).map(|f| f.coins).unwrap_or(0);
        if coins < mv.cost() {
            return Err(Reply::CoinsShort { side, coins: mv.cost() - coins });
        }
        self.join(id, side);
        self.rec.fans.get_mut(id).expect("known fan").coins -= mv.cost();
        self.points(id, side, 3.0);
        let name = self.fan_name(id);
        let who = id.to_string();
        let m = &mut self.bout;
        match mv {
            Move::Slap | Move::Dropkick | Move::Bodyslam | Move::Finisher => {
                if mv == Move::Finisher {
                    m.used.finisher[side] += 1;
                }
                m.queue.push(Queued { id: who.clone(), name, side, mv });
                self.events.push(Event::Called { side, id: who, mv });
            }
            Move::Tag => {
                m.tagged[side] = true;
                m.hp[side] += 15.min(100 - m.hp[side]);
                self.events.push(Event::TagIn { side, id: who });
            }
            Move::Block | Move::Reverse => {
                m.guards[side] = Some(mv);
                m.used.guard[side] += 1;
                self.events.push(Event::Armed { side, id: who, mv });
            }
            Move::Heal => {
                let heal = 18.min(100 - m.hp[side]);
                m.hp[side] += heal;
                m.used.heal[side] += 1;
                m.rest_heal[side] = 12.0;
                if m.hp[side] > 25 {
                    m.stand[side] = false;
                }
                self.events.push(Event::Healed { side, id: who, heal });
            }
            Move::Save => {
                m.used.save[side] += 1;
                self.escape(Some(By { id: who, name, crowd: false }), false);
            }
        }
        Ok(())
    }

    /// Plays the next called attack. The corners take turns when both have calls waiting.
    fn called(&mut self) {
        let m = &mut self.bout;
        if m.cooldown > 0.0 || m.opening > 0.0 || m.pin.is_some() || m.queue.is_empty() {
            return;
        }
        let at = m.queue.iter().position(|q| Some(q.side) != m.last_side).unwrap_or(0);
        let q = m.queue.remove(at);
        self.attack(q.side, q.mv, Some(By { id: q.id, name: q.name, crowd: false }));
    }

    fn vote_look(&mut self, id: &str, wrestler: usize, alternate: bool) {
        let key = format!("{id}|{wrestler}");
        let value = if alternate { 1 } else { -1 };
        let old = self.rec.ballots.insert(key, value).unwrap_or(0);
        self.rec.gear[wrestler] += value - old;
    }

    /// Reads one viewer comment. Once a viewer has a corner, every comment counts as a cheer.
    pub fn say(&mut self, id: &str, text: &str, name: &str) -> Reply {
        if id.is_empty() || id.len() > 256 {
            return Reply::Silent;
        }
        let r = chat::read(text, Some(self.bout.ids()));
        if r.empty {
            return Reply::Silent;
        }
        if let Some((wrestler, alternate)) = r.look {
            self.fan(id, name);
            self.vote_look(id, wrestler, alternate);
            return Reply::Note("LOOK VOTE".into());
        }
        if let Some(v) = r.vote {
            self.fan(id, name).recruit = Some(v);
            return Reply::Note("VOTED".into());
        }
        if let Some(c) = r.club {
            self.fan(id, name).club = Some(c);
            return Reply::Note(format!("CLUB {}", c + 1));
        }
        if r.coins {
            return Reply::Note(format!("{} COINS", self.fan(id, name).coins));
        }
        let known = self.rec.fans.get(id).and_then(|f| f.side);
        let Some(mut side) = r.side.or(known).or(r.soft) else { return Reply::Hello };
        match self.bout.phase {
            Phase::Ready => {
                self.pick(id, side, name);
                return Reply::Done;
            }
            Phase::Result => return Reply::Wait(side),
            Phase::Running => {}
        }
        let elapsed = self.bout.elapsed;
        let f = self.fan(id, name);
        // One comment every 0.35 seconds is plenty for a person and too slow for a flood.
        if f.heard.is_some_and(|t| elapsed >= t && elapsed - t < 0.35) {
            return Reply::Silent;
        }
        f.heard = Some(elapsed);
        let mut locked = false;
        if let Some(current) = f.side.filter(|s| *s != side) {
            if elapsed < 20.0 && self.bout.pin.is_none() {
                self.rec.fans.get_mut(id).expect("known fan").side = Some(side);
                for c in &mut self.bout.captain {
                    if c.as_deref() == Some(id) {
                        *c = None;
                    }
                }
                self.events.push(Event::Switch { side, id: id.to_string() });
            } else {
                side = current;
                locked = true;
            }
        }
        let mut reply = Reply::Done;
        if let (Some(Call::Move(mv)), false) = (r.call, locked) {
            match self.play(id, side, mv) {
                Ok(()) => return Reply::Done,
                Err(why) => reply = why,
            }
        }
        self.cheer(id, side);
        reply
    }

    /// Screen taps are a shared goal. A full meter makes every cheer count double.
    pub fn tap(&mut self, id: &str, count: u32) {
        let n = count.min(50) as f64;
        if n <= 0.0 {
            return;
        }
        self.bout.tap_rate += n / 20.0;
        if self.bout.phase != Phase::Running {
            return;
        }
        if let Some(side) = self.rec.fans.get(id).and_then(|f| f.side) {
            if self.bout.joined_set.contains(id) {
                self.points(id, side, n / 15.0);
            }
        }
        let m = &mut self.bout;
        if m.surge <= 0.0 && m.pin.is_none() {
            m.hype = (m.hype + 100.0 * n / m.hype_need()).min(100.0);
            if m.hype >= 99.999 {
                m.hype = 0.0;
                m.surge = 15.0;
                self.events.push(Event::Hype);
            }
        }
    }

    /// With nobody calling moves the wrestlers keep fighting by themselves.
    fn auto(&mut self) {
        let m = &mut self.bout;
        let lead = (m.momentum[0] - m.momentum[1]) / 600.0;
        let behind = ((m.hp[1] - m.hp[0]) as f64 / 400.0).clamp(-0.15, 0.15);
        let mut side = if m.random() < 0.5 + lead + behind { 0 } else { 1 };
        if m.streak >= 2 && m.last_side == Some(side) {
            side = 1 - side;
        }
        let r = m.random();
        let mv = if r < 0.39 { Move::Slap } else if r < 0.78 { Move::Dropkick } else { Move::Bodyslam };
        self.attack(side, mv, None);
    }

    pub fn tick(&mut self, dt: f64) {
        if self.bout.phase != Phase::Running || !dt.is_finite() || dt <= 0.0 {
            return;
        }
        // Small steps, so a slow frame can never skip a pin, a recharge or the bell.
        let mut left = dt.min(180.0);
        while left > 1e-7 && self.bout.phase == Phase::Running {
            let d = left.min(0.05);
            left -= d;
            let m = &mut self.bout;
            m.elapsed += d;
            let fade = (-d / MEMORY).exp();
            m.rate = m.rate.map(|r| r * fade);
            m.tap_rate *= (-d / 20.0).exp();
            m.cooldown = (m.cooldown - d).max(0.0);
            if m.cooldown < 1e-7 {
                m.cooldown = 0.0;
            }
            m.opening = (m.opening - d).max(0.0);
            m.rest_heal = m.rest_heal.map(|r| (r - d).max(0.0));
            m.rest_guard = m.rest_guard.map(|r| (r - d).max(0.0));
            m.surge = (m.surge - d).max(0.0);
            if let Some(pin) = &mut m.pin {
                if pin.wait > 0.0 {
                    pin.wait -= d;
                    continue;
                }
                pin.left = (pin.left - d).max(0.0);
                let (over, side) = (pin.left < 1e-7, pin.side);
                if over {
                    self.finish(side);
                }
                continue;
            }
            m.time = (m.time - d).max(0.0);
            if m.time < 1e-7 {
                m.time = 0.0;
                if m.hp[0] != m.hp[1] {
                    let side = if m.hp[0] > m.hp[1] { 0 } else { 1 };
                    self.finish(side);
                    break;
                }
                if !m.overtime {
                    self.events.push(Event::Overtime);
                }
                m.overtime = true;
                m.time = 5.0;
            }
            m.auto_delay -= d;
            if m.cooldown == 0.0 {
                if !m.charged.is_empty() {
                    if m.opening <= 0.0 {
                        self.signature();
                    }
                } else if !m.queue.is_empty() {
                    self.called();
                } else if m.auto_delay <= 0.0 {
                    self.auto();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs matches with `fans` viewers until the season ends. Returns the number of matches.
    fn season(l: &mut League, fans: usize, mood: impl Fn(usize) -> &'static str) -> usize {
        let mut rng = Mulberry32::new(fans as u32 + 9);
        let mut matches = 0;
        loop {
            for i in 0..fans {
                l.say(&format!("f{i}"), if rng.next_f64() < 0.5 { "red" } else { "blue" }, "Fan");
            }
            l.start();
            let mut time = 0.0;
            while l.bout.phase == Phase::Running {
                for _ in 0..(fans / 20).max(usize::from(rng.next_f64() < 0.2)).min(fans) {
                    let i = rng.range_usize(fans);
                    l.say(&format!("f{i}"), mood(rng.range_usize(1000)), "Fan");
                }
                l.tick(0.25);
                l.events.clear();
                time += 0.25;
                let m = &l.bout;
                assert!(m.hp.iter().all(|h| (0..=100).contains(h)), "health out of range: {:?}", m.hp);
                assert!(m.momentum.iter().all(|h| (0.0..=100.0).contains(h)));
                assert!(l.rec.fans.values().all(|f| f.coins >= 0), "nobody may owe coins");
                assert!(time < 1200.0, "a match must end");
            }
            matches += 1;
            assert!(l.bout.queue.is_empty(), "calls that never happened are paid back");
            if l.rec.results.len() == l.rec.mode.matches() {
                return matches;
            }
            let mode = l.rec.mode;
            l.next(mode);
            assert_eq!(l.bout.phase, Phase::Ready);
        }
    }

    #[test]
    fn every_tournament_crowns_a_champion() {
        let chat = |n: usize| ["go", "slap", "dropkick", "slam", "heal", "block", "reverse", "finisher", "save", "tag"][n % 10];
        for mode in Mode::ALL {
            for fans in [0, 1, 3, 40, 300] {
                let mut l = League::new(None, 5);
                l.restart(mode);
                let played = season(&mut l, fans, chat);
                assert_eq!(played, mode.matches());
                let champ = l.rec.champion.expect("a champion");
                assert_eq!(l.rec.careers[champ].titles, 1);
                let (wins, losses) = l.rec.careers.iter().fold((0, 0), |t, c| (t.0 + c.wins, t.1 + c.losses));
                assert_eq!(wins, losses);
                assert!(l.rec.sound());
                l.next(mode);
                assert_eq!((l.rec.results.len(), l.rec.seeds[0]), (0, champ), "the champion opens the next season");
            }
        }
    }

    #[test]
    fn a_save_file_brings_everything_back() {
        let mut l = League::new(None, 3);
        season(&mut l, 12, |_| "go");
        let text = serde_json::to_string(&l.rec).unwrap();
        let back = League::new(Some(serde_json::from_str(&text).unwrap()), 8);
        assert_eq!(back.rec.careers, l.rec.careers);
        assert_eq!(back.rec.fans.len(), 12);
        assert_eq!(back.rec.season, l.rec.season + 1, "a finished season moves on");
        // A file somebody edited by hand must not crash the show.
        let mut broken = l.rec.clone();
        broken.seeds = vec![99; 16];
        assert_eq!(League::new(Some(broken), 1).rec.results.len(), 0);
    }

    #[test]
    fn cheers_save_a_pinned_wrestler_and_moves_cost_coins() {
        let mut l = League::new(None, 1);
        l.say("ana", "red", "Ana");
        l.say("ben", "blue", "Ben");
        l.start();
        l.bout.hp = [100, 5];
        l.tick(3.0);
        assert_eq!(l.say("ana", "slap", "Ana"), Reply::Done);
        assert_eq!(l.rec.fans["ana"].coins, 90);
        while l.bout.pin.is_none() {
            l.tick(0.1);
        }
        assert_eq!(l.bout.pin.as_ref().unwrap().side, 0);
        for _ in 0..80 {
            l.tick(0.4);
            l.say("ben", "blue", "Ben");
            if l.bout.pin.is_none() {
                break;
            }
        }
        assert_eq!((l.bout.phase, l.bout.hp[1], l.bout.kickouts[1]), (Phase::Running, 15, 1));
        l.tick(0.4);
        assert!(matches!(l.say("ben", "finisher", "Ben"), Reply::CoinsShort { side: 1, coins: 50 }));
    }

    #[test]
    fn a_full_hype_meter_doubles_cheers() {
        let mut l = League::new(None, 1);
        l.say("ana", "red", "Ana");
        l.start();
        for _ in 0..40 {
            l.tap("ana", 50);
            l.tick(0.1);
        }
        assert!(l.bout.surge > 0.0);
        assert_eq!(l.bout.boost(0), 2);
    }
}
