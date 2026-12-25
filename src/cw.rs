// Copyright 2026 Online Tech Support LLC
// Pure game state: no sockets. Boards are shuffled from the word bank, every solved word scores a point.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::cw_gen::{self as gen, Entry, Rng, GRID};
use crate::words::WORDS;

/// Round length for one board.
pub const ROUND_TIME: Duration = Duration::from_secs(5 * 60);
/// Time the finished answers stay lit before the leaders card appears.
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
    /// Timer ran out: the answers light up on the board for a short pause first.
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
    entries: Vec<Entry>,
    cells: Vec<Vec<Option<char>>>,
    numbers: HashMap<(usize, usize), u32>,
    entry_cells: Vec<Vec<(usize, usize)>>,
    solved: Vec<bool>,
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
            cells: Vec::new(),
            numbers: HashMap::new(),
            entry_cells: Vec::new(),
            solved: Vec::new(),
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

    /// Advances to the next board immediately (used by --selftest).
    pub fn force_next_board(&mut self) {
        self.load_next_board();
    }

    /// Demo mode: one viewer solves one random unsolved word. Drives the board without TikTok.
    pub fn demo_step(&mut self) -> Option<(String, String)> {
        const DEMO_NAMES: &[&str] = &["Maya R.", "Big Tex", "Ana", "Luis", "Kim", "Sam", "Dee"];
        self.tick();
        if self.phase != Phase::Play {
            return None;
        }
        let unsolved: Vec<usize> = (0..self.entries.len()).filter(|i| !self.solved[*i]).collect();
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
        let entries = gen::generate(&mut self.rng, &exclude);
        debug_assert!(entries.len() >= 6, "generator produced a thin board");
        self.recent_words.push_back(entries.iter().map(|e| e.word.clone()).collect());
        while self.recent_words.len() > RECENT_BOARDS {
            self.recent_words.pop_front();
        }
        self.board_no += 1;

        let mut cells = vec![vec![None; GRID]; GRID];
        let mut entry_cells = Vec::with_capacity(entries.len());
        for entry in &entries {
            let mut coords = Vec::with_capacity(entry.word.len());
            for (i, ch) in entry.word.chars().enumerate() {
                let (r, c) = cell_of(entry, i);
                assert!(r < GRID && c < GRID, "{} runs off the grid", entry.word);
                if let Some(existing) = cells[r][c] {
                    assert_eq!(existing, ch, "{} conflicts at ({r},{c})", entry.word);
                }
                cells[r][c] = Some(ch);
                coords.push((r, c));
            }
            entry_cells.push(coords);
        }

        // Standard crossword numbering: row-major scan of entry start cells.
        let mut numbers = HashMap::new();
        let mut next = 0;
        for r in 0..GRID {
            for c in 0..GRID {
                if cells[r][c].is_some() && entries.iter().any(|e| e.row == r && e.col == c) {
                    next += 1;
                    numbers.insert((r, c), next);
                }
            }
        }

        let count = entries.len();
        self.entries = entries;
        self.cells = cells;
        self.numbers = numbers;
        self.entry_cells = entry_cells;
        self.solved = vec![false; count];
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
                    if self.solved.iter().all(|s| !*s) {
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

    /// Applies a chat message. Returns the solved entry's (word, clue) when it scores.
    pub fn chat(&mut self, user: User, text: &str) -> Option<(String, String)> {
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
            .find_map(|(i, e)| (!self.solved[i] && e.word == word).then_some(i))?;
        let entry = self.entries[found].clone();

        self.solved[found] = true;
        for &(r, c) in &self.entry_cells[found] {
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

        if self.solved.iter().all(|s| *s) {
            // Solved early: skip the remaining clock and roll straight into the countdown.
            self.phase = Phase::Solved;
            self.phase_until = Instant::now() + COUNTDOWN_TIME;
        }
        Some((entry.word, entry.clue))
    }

    pub fn snapshot(&self) -> Value {
        // While paused (vote box up) the clock reads as standing still.
        let revealing = matches!(self.phase, Phase::Reveal | Phase::TimeUp);
        let mut grid = Vec::with_capacity(GRID);
        for r in 0..GRID {
            let mut row = Vec::with_capacity(GRID);
            for c in 0..GRID {
                match self.cells[r][c] {
                    None => row.push(Value::Null),
                    Some(ch) => {
                        let shown = self.revealed[r][c];
                        row.push(json!({
                            "ch": if shown || revealing { ch.to_string() } else { String::new() },
                            "s": shown,
                            "r": revealing,
                            "n": self.numbers.get(&(r, c)).copied(),
                        }));
                    }
                }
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
                    "n": self.numbers.get(&(e.row, e.col)),
                    "across": e.across,
                    "clue": e.clue,
                    "len": e.word.len(),
                    "solved": self.solved[i],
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

fn cell_of(entry: &Entry, i: usize) -> (usize, usize) {
    if entry.across {
        (entry.row, entry.col + i)
    } else {
        (entry.row + i, entry.col)
    }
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
