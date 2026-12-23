// Copyright 2026 Online Tech Support LLC
// Criss-cross board generator: shuffled word bank -> interlocking grid.

use crate::words::WORDS;

pub const GRID: usize = 11;
const MAX_ENTRIES: usize = 12;
const ATTEMPTS: usize = 60;
const POOL: usize = 120;

#[derive(Clone)]
pub struct Entry {
    pub row: usize,
    pub col: usize,
    pub across: bool,
    pub word: String,
    pub clue: String,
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

struct Board {
    cells: Vec<Vec<Option<char>>>,
    dirs: Vec<Vec<Option<bool>>>, // true = across
    entries: Vec<Entry>,
}

fn blank(size: usize) -> (Vec<Vec<Option<char>>>, Vec<Vec<Option<bool>>>) {
    (vec![vec![None; size]; size], vec![vec![None; size]; size])
}

fn fits(size: usize, row: isize, col: isize, across: bool, len: usize) -> bool {
    if row < 0 || col < 0 {
        return false;
    }
    let (r, c) = (row as usize, col as usize);
    if across {
        r < size && c + len <= size
    } else {
        c < size && r + len <= size
    }
}

fn cell_of(row: usize, col: usize, across: bool, i: usize) -> (usize, usize) {
    if across {
        (row, col + i)
    } else {
        (row + i, col)
    }
}

fn can_place(board: &Board, size: usize, word: &str, row: usize, col: usize, across: bool) -> bool {
    let len = word.len();
    if !fits(size, row as isize, col as isize, across, len) {
        return false;
    }
    // No letter may sit directly before or after the word along its axis.
    if occupied(board, before(row, col, across), size) {
        return false;
    }
    let (ar, ac) = after(row, col, across, len, size);
    if ar < size && ac < size && board.cells[ar][ac].is_some() {
        return false;
    }

    let mut crossings = 0;
    for (i, ch) in word.chars().enumerate() {
        let (r, c) = cell_of(row, col, across, i);
        match board.cells[r][c] {
            Some(existing) => {
                if existing != ch {
                    return false;
                }
                // A crossing must be with an entry running the other way; same-axis overlap merges words.
                if board.dirs[r][c] == Some(across) {
                    return false;
                }
                crossings += 1;
            }
            None => {
                // Empty cells may not touch a parallel entry sideways.
                let (n1, n2) = side(r, c, across, size);
                if occupied(board, n1, size) || occupied(board, n2, size) {
                    return false;
                }
            }
        }
    }
    crossings > 0
}

// Cell one step before the entry start, clamped to the grid.
fn before(row: usize, col: usize, across: bool) -> (usize, usize) {
    if across {
        if col == 0 { (usize::MAX, usize::MAX) } else { (row, col - 1) }
    } else if row == 0 {
        (usize::MAX, usize::MAX)
    } else {
        (row - 1, col)
    }
}

// Cell one step after the entry end; (size, size) when it falls off the grid.
fn after(row: usize, col: usize, across: bool, len: usize, size: usize) -> (usize, usize) {
    let (r, c) = cell_of(row, col, across, len);
    if r >= size || c >= size { (size, size) } else { (r, c) }
}

fn side(r: usize, c: usize, across: bool, size: usize) -> ((usize, usize), (usize, usize)) {
    if across {
        let up = if r == 0 { (size, size) } else { (r - 1, c) };
        let down = if r + 1 >= size { (size, size) } else { (r + 1, c) };
        (up, down)
    } else {
        let left = if c == 0 { (size, size) } else { (r, c - 1) };
        let right = if c + 1 >= size { (size, size) } else { (r, c + 1) };
        (left, right)
    }
}

// (usize::MAX, usize::MAX) means "off grid", guard before indexing.
fn occupied(board: &Board, cell: (usize, usize), size: usize) -> bool {
    cell.0 < size && cell.1 < size && board.cells[cell.0][cell.1].is_some()
}

fn place(board: &mut Board, word: &str, clue: &str, row: usize, col: usize, across: bool) {
    for (i, ch) in word.chars().enumerate() {
        let (r, c) = cell_of(row, col, across, i);
        board.cells[r][c] = Some(ch);
        board.dirs[r][c] = Some(across);
    }
    board.entries.push(Entry {
        row,
        col,
        across,
        word: word.to_string(),
        clue: clue.to_string(),
    });
}

/// Builds a fresh 11x11 board from the shuffled bank. Tries several layouts and keeps the fullest.
/// Generates a board, skipping words in `exclude` (recently used boards) so viewers do not see repeats.
pub fn generate(rng: &mut Rng, exclude: &[String]) -> Vec<Entry> {
    let blocked: std::collections::HashSet<&str> = exclude.iter().map(|w| w.as_str()).collect();
    let mut order: Vec<usize> = (0..WORDS.len())
        .filter(|i| !blocked.contains(WORDS[*i].0))
        .collect();
    if order.len() < POOL {
        order = (0..WORDS.len()).collect();
    }
    rng.shuffle(&mut order);
    let pool: Vec<usize> = order.into_iter().take(POOL).collect();

    let mut best: Vec<Entry> = Vec::new();

    for _ in 0..ATTEMPTS {
        let mut board = Board {
            cells: blank(GRID).0,
            dirs: blank(GRID).1,
            entries: Vec::new(),
        };

        // Seed word, placed near the middle so crossings have room in every direction.
        let first = pool[rng.below(pool.len())];
        let (fw, fc) = WORDS[first];
        let across = rng.below(2) == 0;
        let len = fw.len();
        let offset = (GRID.saturating_sub(len)) / 2;
        let (row, col) = if across {
            (GRID / 2, offset)
        } else {
            (offset, GRID / 2)
        };
        place(&mut board, fw, fc, row, col, across);

        let mut used = vec![false; pool.len()];
        for (idx, &w) in pool.iter().enumerate() {
            if w == first {
                used[idx] = true;
            }
        }

        'grow: while board.entries.len() < MAX_ENTRIES {
            let mut placed_any = false;
            for (idx, &wi) in pool.iter().enumerate() {
                if used[idx] {
                    continue;
                }
                let (word, clue) = WORDS[wi];
                let mut options: Vec<(usize, usize, bool)> = Vec::new();
                let snapshot: Vec<(usize, usize, bool, String)> = board
                    .entries
                    .iter()
                    .map(|e| (e.row, e.col, e.across, e.word.clone()))
                    .collect();
                for (er, ec, eacross, eword) in &snapshot {
                    for (ei, ech) in eword.chars().enumerate() {
                        let (cr, cc) = cell_of(*er, *ec, *eacross, ei);
                        for (wi2, wch) in word.chars().enumerate() {
                            if wch != ech {
                                continue;
                            }
                            let new_across = !*eacross;
                            let (sr, sc) = if new_across {
                                (cr, cc - wi2)
                            } else {
                                (cr - wi2, cc)
                            };
                            let (sr, sc) = (sr as isize, sc as isize);
                            if !fits(GRID, sr, sc, new_across, word.len()) {
                                continue;
                            }
                            let (sr, sc) = (sr as usize, sc as usize);
                            if can_place(&board, GRID, word, sr, sc, new_across) {
                                options.push((sr, sc, new_across));
                            }
                        }
                    }
                }
                if !options.is_empty() {
                    let (sr, sc, new_across) = options[rng.below(options.len())];
                    place(&mut board, word, clue, sr, sc, new_across);
                    used[idx] = true;
                    placed_any = true;
                    if board.entries.len() >= MAX_ENTRIES {
                        break 'grow;
                    }
                }
            }
            if !placed_any {
                break;
            }
        }

        if board.entries.len() > best.len() {
            best = board.entries;
        }
    }

    best
}
