// Copyright 2026 Online Tech Support LLC
// Word search generator: shuffled word bank -> 11x11 letter grid with hidden words.

use crate::words::WORDS;

pub const GRID: usize = 11;
const MAX_WORDS: usize = 10;
const MIN_WORDS: usize = 8;
const ROUNDS: usize = 30;
const CANDIDATES: usize = 80;

/// Letters hidden in the grid, in order, with the cells they occupy.
#[derive(Clone)]
pub struct Placement {
    pub word: String,
    pub cells: Vec<(usize, usize)>,
}

pub struct Generated {
    pub letters: Vec<Vec<char>>,
    pub placed: Vec<Placement>,
}

pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(if seed == 0 { 0x9E3779B97F4A7C15 } else { seed })
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next_u64() % n as u64) as usize
        }
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i + 1);
            items.swap(i, j);
        }
    }
}

/// Reading directions: across, down, diagonal down-right, diagonal down-left.
const DIRS: [(isize, isize); 4] = [(0, 1), (1, 0), (1, 1), (1, -1)];

fn in_bounds(r: isize, c: isize) -> bool {
    r >= 0 && c >= 0 && (r as usize) < GRID && (c as usize) < GRID
}

fn fits(word: &str, row: isize, col: isize, dir: (isize, isize)) -> bool {
    let end = word.len() as isize - 1;
    in_bounds(row, col) && in_bounds(row + dir.0 * end, col + dir.1 * end)
}

fn compatible(grid: &[Vec<Option<char>>], word: &str, row: usize, col: usize, dir: (isize, isize)) -> bool {
    let mut overlap = 0;
    for (i, ch) in word.chars().enumerate() {
        let r = (row as isize + dir.0 * i as isize) as usize;
        let c = (col as isize + dir.1 * i as isize) as usize;
        match grid[r][c] {
            Some(existing) => {
                if existing != ch {
                    return false;
                }
                overlap += 1;
            }
            None => {}
        }
    }
    // Two words sharing every letter would be the same word in the same spot; avoid stacking new words mostly on top of one.
    overlap < word.len()
}

fn place(grid: &mut [Vec<Option<char>>], word: &str, row: usize, col: usize, dir: (isize, isize)) -> Placement {
    let mut cells = Vec::with_capacity(word.len());
    for (i, ch) in word.chars().enumerate() {
        let r = (row as isize + dir.0 * i as isize) as usize;
        let c = (col as isize + dir.1 * i as isize) as usize;
        grid[r][c] = Some(ch);
        cells.push((r, c));
    }
    Placement { word: word.to_string(), cells }
}

/// Letter weights loosely matching English usage, so the filler looks like a real word search.
const FILLER: &[(char, u32)] = &[
    ('E', 127), ('T', 91), ('A', 82), ('O', 75), ('I', 70), ('N', 67), ('S', 63), ('H', 61),
    ('R', 60), ('D', 43), ('L', 40), ('C', 28), ('U', 28), ('M', 24), ('W', 24), ('F', 22),
    ('G', 20), ('Y', 20), ('P', 19), ('B', 15), ('V', 10), ('K', 8), ('J', 2), ('X', 2),
    ('Q', 1), ('Z', 1),
];

fn filler_letter(rng: &mut Rng) -> char {
    let total: u32 = FILLER.iter().map(|(_, w)| *w).sum();
    let mut pick = (rng.next_u64() % total as u64) as u32;
    for (ch, w) in FILLER {
        if pick < *w {
            return *ch;
        }
        pick -= *w;
    }
    'E'
}

/// Builds an 11x11 word search grid, skipping words in `exclude` (recent boards) so words do not repeat.
pub fn generate(rng: &mut Rng, exclude: &[String]) -> Generated {
    let blocked: std::collections::HashSet<&str> = exclude.iter().map(|w| w.as_str()).collect();
    let mut order: Vec<usize> = (0..WORDS.len())
        .filter(|i| !blocked.contains(WORDS[*i].0))
        .collect();
    if order.len() < CANDIDATES {
        order = (0..WORDS.len()).collect();
    }
    rng.shuffle(&mut order);
    let pool: Vec<usize> = order.into_iter().take(CANDIDATES).collect();

    let mut best: Option<Generated> = None;

    for _ in 0..ROUNDS {
        let mut grid: Vec<Vec<Option<char>>> = vec![vec![None; GRID]; GRID];
        let mut placed: Vec<Placement> = Vec::new();
        let mut used = vec![false; pool.len()];
        let mut order: Vec<usize> = (0..pool.len()).collect();
        rng.shuffle(&mut order);

        for &slot in &order {
            if placed.len() >= MAX_WORDS {
                break;
            }
            let word = WORDS[pool[slot]].0;
            let len = word.len();
            if len > GRID {
                continue;
            }
            for _ in 0..60 {
                let dir = DIRS[rng.below(DIRS.len())];
                let rows = GRID as isize - (dir.0.max(0) * (len as isize - 1));
                let cols = GRID as isize - (dir.1.max(0) * (len as isize - 1));
                let r = rng.below(rows as usize) as isize;
                let c0 = if dir.1 < 0 { len as isize - 1 } else { 0 };
                let c = c0 + rng.below((cols - c0) as usize) as isize;
                if !fits(word, r, c, dir) {
                    continue;
                }
                if !compatible(&grid, word, r as usize, c as usize, dir) {
                    continue;
                }
                placed.push(place(&mut grid, word, r as usize, c as usize, dir));
                used[slot] = true;
                break;
            }
        }

        let letters: Vec<Vec<char>> = grid
            .iter()
            .map(|row| row.iter().map(|c| c.unwrap_or(' ')).collect())
            .collect();
        let mut letters = letters;
        for row in letters.iter_mut() {
            for cell in row.iter_mut() {
                if *cell == ' ' {
                    *cell = filler_letter(rng);
                }
            }
        }

        let candidate = Generated { letters, placed };
        let better = match &best {
            None => true,
            Some(b) => candidate.placed.len() > b.placed.len(),
        };
        if better {
            best = Some(candidate);
        }
        if let Some(b) = &best {
            if b.placed.len() >= MAX_WORDS {
                break;
            }
        }
    }

    let mut out = best.unwrap_or_else(|| Generated {
        letters: vec![vec!['E'; GRID]; GRID],
        placed: Vec::new(),
    });
    if out.placed.len() < MIN_WORDS {
        debug_assert!(false, "generator produced a thin board: {}", out.placed.len());
    }
    // Keep the word list in a stable order (by word) so the on-screen list does not jump around.
    out.placed.sort_by(|a, b| a.word.cmp(&b.word));
    out
}
