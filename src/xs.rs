// Copyright 2026 Online Tech Support LLC
// Pure game state: no sockets. Boards are letter grids with hidden words; viewers comment a word they spot to score.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::xs_gen::{self as gen, Generated, Placement, Rng, GRID};
use crate::words::WORDS;

/// Round length for one board.
pub const ROUND_TIME: Duration = Duration::from_secs(5 * 60);
/// Time the hidden words stay lit before the leaders card appears.
pub const REVEAL_TIME: Duration = Duration::from_secs(4);
/// Countdown shown before the next board starts.
pub const COUNTDOWN_TIME: Duration = Duration::from_secs(15);
const RECENT_KEEP: usize = 8;
const SCORES_SHOWN: usize = 10;

#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    /// Board is live, timer running.
    Play,
    /// Board fully solved: leaders + confetti, countdown to the next board.
    Solved,
    /// Timer ran out: the hidden words light up on the board for a short pause first.
    Reveal,
    /// Leaders card: countdown to the next board.
    TimeUp,
}

#[derive(Clone)]
pub struct User {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
}

struct Player {
    name: String,
    avatar: Option<String>,
    points: u32,
}

struct Recent {
    name: String,
    word: String,
}

pub struct Game {
    rng: Rng,
    board_no: u32,
    entries: Vec<Placement>,
    letters: Vec<Vec<char>>,
    found: Vec<bool>,
    revealed: Vec<Vec<bool>>,
    recent: VecDeque<Recent>,
    recent_words: VecDeque<Vec<String>>,
    players: HashMap<String, Player>,
    phase: Phase,
    deadline: Instant,
    phase_until: Instant,
    round_time: Duration,
    /// Set while the vote box covers the screen, so the round clock stands still.
    paused_at: Option<Instant>,
}

impl Game {
    pub fn new() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x5EED)
            ^ ((std::process::id() as u64).wrapping_mul(0x9E3779B97F4A7C15));
        let mut game = Game {
            rng: Rng::new(seed),
            board_no: 0,
            entries: Vec::new(),
            letters: Vec::new(),
            found: Vec::new(),
            revealed: Vec::new(),
            recent: VecDeque::new(),
            recent_words: VecDeque::new(),
            players: HashMap::new(),
            phase: Phase::Play,
            deadline: Instant::now(),
            phase_until: Instant::now(),
            round_time: ROUND_TIME,
            paused_at: None,
        };
        game.load_next_board();
        game
    }

    /// Words on the current board (used by --selftest).
    pub fn board_words(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.word.clone()).collect()
    }

    /// Words still hidden on the board, for the terminal log.
    pub fn remaining_words(&self) -> Vec<String> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(i, _)| !self.found[*i])
            .map(|(_, e)| e.word.clone())
            .collect()
    }

    /// Advances to the next board immediately (used by --selftest).
    pub fn force_next_board(&mut self) {
        self.load_next_board();
    }

    /// Demo mode: one viewer finds one random unfound word. Drives the board without TikTok.
    pub fn demo_step(&mut self) -> Option<String> {
        const DEMO_NAMES: &[&str] = &["Maya R.", "Big Tex", "Ana", "Luis", "Kim", "Sam", "Dee"];
        self.tick();
        if self.phase != Phase::Play {
            return None;
        }
        let unsolved: Vec<usize> = (0..self.entries.len()).filter(|i| !self.found[*i]).collect();
        if unsolved.is_empty() {
            return None;
        }
        let pick = unsolved[self.rng.below(unsolved.len())];
        let name = DEMO_NAMES[self.rng.below(DEMO_NAMES.len())];
        let word = self.entries[pick].word.clone();
        let user = User {
            id: format!("demo-{}", name.replace(' ', "-").to_lowercase()),
            name: name.to_string(),
            avatar: None,
        };
        self.chat(user, &word)
    }

    /// Overrides the 5 minute round length (used by --round-seconds for testing).
    pub fn set_round_time(&mut self, secs: u64) {
        self.round_time = Duration::from_secs(secs.max(5));
        if self.phase == Phase::Play {
            self.deadline = Instant::now() + self.round_time;
        }
    }

    fn load_next_board(&mut self) {
        const RECENT_BOARDS: usize = 60;
        let exclude: Vec<String> = self.recent_words.iter().flatten().cloned().collect();
        let Generated { letters, placed } = gen::generate(&mut self.rng, &exclude);
        debug_assert!(placed.len() >= 6, "generator produced a thin board");
        self.recent_words.push_back(placed.iter().map(|e| e.word.clone()).collect());
        while self.recent_words.len() > RECENT_BOARDS {
            self.recent_words.pop_front();
        }
        self.board_no += 1;

        let count = placed.len();
        self.entries = placed;
        self.letters = letters;
        self.found = vec![false; count];
        self.revealed = vec![vec![false; GRID]; GRID];
        self.recent.clear();
        // Scores are per round: a fresh board starts a fresh leaderboard.
        self.players.clear();
        self.phase = Phase::Play;
        let now = Instant::now();
        self.deadline = now + self.round_time;
        self.phase_until = now;
        self.paused_at = None;
    }

    /// Stands the clock still while the vote box is up. `tick` moves it on again.
    pub fn pause(&mut self) {
        if self.paused_at.is_none() {
            self.paused_at = Some(Instant::now());
        }
    }

    pub fn tick(&mut self) {
        let now = Instant::now();
        if let Some(p) = self.paused_at.take() {
            let held = now.saturating_duration_since(p);
            self.deadline += held;
            self.phase_until += held;
        }
        match self.phase {
            Phase::Play => {
                if now >= self.deadline {
                    if self.found.iter().all(|s| !*s) {
                        // Nobody scored in five minutes: just restart the timer on the same board.
                        self.deadline = now + self.round_time;
                    } else {
                        self.phase = Phase::Reveal;
                        self.phase_until = now + REVEAL_TIME;
                    }
                }
            }
            Phase::Reveal => {
                if now >= self.phase_until {
                    self.phase = Phase::TimeUp;
                    self.phase_until = now + COUNTDOWN_TIME;
                }
            }
            Phase::Solved | Phase::TimeUp => {
                if now >= self.phase_until {
                    self.load_next_board();
                }
            }
        }
    }

    /// Applies a chat message. Returns the found word when it scores.
    pub fn chat(&mut self, user: User, text: &str) -> Option<String> {
        self.tick();
        if self.phase != Phase::Play {
            return None;
        }
        let word = normalize_word(text);
        if word.is_empty() {
            return None;
        }
        let found = self
            .entries
            .iter()
            .enumerate()
            .find_map(|(i, e)| (!self.found[i] && e.word == word).then_some(i))?;
        let entry = self.entries[found].clone();

        self.found[found] = true;
        for &(r, c) in &entry.cells {
            self.revealed[r][c] = true;
        }
        let player = self.players.entry(user.id.clone()).or_insert_with(|| Player {
            name: user.name.clone(),
            avatar: None,
            points: 0,
        });
        if !user.name.is_empty() {
            player.name = user.name.clone();
        }
        player.avatar = user.avatar.clone();
        player.points += 1;

        self.recent.push_front(Recent {
            name: display_name(&user),
            word: entry.word.clone(),
        });
        self.recent.truncate(RECENT_KEEP);

        if self.found.iter().all(|s| *s) {
            // Solved early: skip the remaining clock and roll straight into the countdown.
            self.phase = Phase::Solved;
            self.phase_until = Instant::now() + COUNTDOWN_TIME;
        }
        Some(entry.word)
    }

    pub fn snapshot(&self) -> Value {
        let revealing = matches!(self.phase, Phase::Reveal | Phase::TimeUp);
        let mut word_cell = [[false; GRID]; GRID];
        for e in &self.entries {
            for &(r, c) in &e.cells {
                word_cell[r][c] = true;
            }
        }
        let mut grid = Vec::with_capacity(GRID);
        for r in 0..GRID {
            let mut row = Vec::with_capacity(GRID);
            for c in 0..GRID {
                row.push(json!({
                    "ch": self.letters[r][c].to_string(),
                    "s": self.revealed[r][c],
                    "r": revealing && word_cell[r][c],
                }));
            }
            grid.push(row);
        }

        let entries: Vec<Value> = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                json!({
                    "id": i,
                    "word": e.word,
                    "len": e.word.len(),
                    "solved": self.found[i],
                })
            })
            .collect();

        let mut scores: Vec<&Player> = self.players.values().collect();
        scores.sort_by(|a, b| b.points.cmp(&a.points).then_with(|| a.name.cmp(&b.name)));
        let scores: Vec<Value> = scores
            .into_iter()
            .take(SCORES_SHOWN)
            .map(|p| json!({ "name": p.name, "avatar": p.avatar, "points": p.points }))
            .collect();

        let recent: Vec<Value> = self
            .recent
            .iter()
            .map(|r| json!({ "name": r.name, "word": r.word }))
            .collect();

        let now = self.paused_at.unwrap_or_else(Instant::now);
        let (phase, time_left, countdown) = match self.phase {
            Phase::Play => {
                let left = self.deadline.saturating_duration_since(now);
                (Phase::Play, secs_ceil(left), 0)
            }
            Phase::Solved => (Phase::Solved, 0, secs_ceil(self.phase_until.saturating_duration_since(now))),
            Phase::Reveal => (Phase::Reveal, 0, secs_ceil(self.phase_until.saturating_duration_since(now))),
            Phase::TimeUp => (Phase::TimeUp, 0, secs_ceil(self.phase_until.saturating_duration_since(now))),
        };
        let phase_name = match phase {
            Phase::Play => "play",
            Phase::Solved => "solved",
            Phase::Reveal => "reveal",
            Phase::TimeUp => "timeup",
        };

        json!({
            "board": { "number": self.board_no, "bank": WORDS.len() },
            "phase": phase_name,
            "time_left": time_left,
            "countdown": countdown,
            "grid": grid,
            "entries": entries,
            "remaining": self.found.iter().filter(|f| !**f).count(),
            "scores": scores,
            "recent": recent,
            "complete": phase == Phase::Solved,
        })
    }
}

fn secs_ceil(d: Duration) -> u64 {
    let ms = d.as_millis() as u64;
    (ms + 999) / 1000
}

fn display_name(user: &User) -> String {
    if !user.name.is_empty() {
        user.name.clone()
    } else {
        format!("viewer{}", user.id.chars().rev().take(4).collect::<String>())
    }
}

pub fn normalize_word(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphabetic())
        .flat_map(|c| c.to_uppercase())
        .collect()
}
