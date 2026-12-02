//! The engine: iterative deepening alpha-beta with a quiescence search, a transposition table,
//! and captures tried before quiet moves. Every choice is deterministic, so a search to a fixed
//! depth visits the same positions in the same order here and in `bench/chess.php`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::{BISHOP, KNIGHT, Move, PAWN, Position, QUEEN, ROOK, WHITE};

const MATE: i32 = 100_000;
const INFINITY: i32 = 1_000_000;
const MAX_PLY: usize = 64;
/// Entries in the transposition table, a power of two.
const TABLE_SIZE: usize = 1 << 18;

const VALUES: [i32; 7] = [0, 100, 320, 330, 500, 900, 0];

/// Bonuses by square for white, a1 first, from the "simplified evaluation function" on the Chess
/// Programming Wiki. Black reads them mirrored.
const PAWN_TABLE: [i32; 64] = [
    0, 0, 0, 0, 0, 0, 0, 0, 5, 10, 10, -20, -20, 10, 10, 5, 5, -5, -10, 0, 0, -10, -5, 5, 0, 0, 0, 20, 20, 0, 0, 0, 5, 5, 10, 25, 25, 10, 5, 5, 10, 10, 20, 30,
    30, 20, 10, 10, 50, 50, 50, 50, 50, 50, 50, 50, 0, 0, 0, 0, 0, 0, 0, 0,
];
const KNIGHT_TABLE: [i32; 64] = [
    -50, -40, -30, -30, -30, -30, -40, -50, -40, -20, 0, 5, 5, 0, -20, -40, -30, 5, 10, 15, 15, 10, 5, -30, -30, 0, 15, 20, 20, 15, 0, -30, -30, 5, 15, 20, 20,
    15, 5, -30, -30, 0, 10, 15, 15, 10, 0, -30, -40, -20, 0, 0, 0, 0, -20, -40, -50, -40, -30, -30, -30, -30, -40, -50,
];
const BISHOP_TABLE: [i32; 64] = [
    -20, -10, -10, -10, -10, -10, -10, -20, -10, 5, 0, 0, 0, 0, 5, -10, -10, 10, 10, 10, 10, 10, 10, -10, -10, 0, 10, 10, 10, 10, 0, -10, -10, 5, 5, 10, 10, 5,
    5, -10, -10, 0, 5, 10, 10, 5, 0, -10, -10, 0, 0, 0, 0, 0, 0, -10, -20, -10, -10, -10, -10, -10, -10, -20,
];
const ROOK_TABLE: [i32; 64] = [
    0, 0, 0, 5, 5, 0, 0, 0, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, 5,
    10, 10, 10, 10, 10, 10, 5, 0, 0, 0, 0, 0, 0, 0, 0,
];
const QUEEN_TABLE: [i32; 64] = [
    -20, -10, -10, -5, -5, -10, -10, -20, -10, 0, 5, 0, 0, 0, 0, -10, -10, 5, 5, 5, 5, 5, 0, -10, 0, 0, 5, 5, 5, 5, 0, -5, -5, 0, 5, 5, 5, 5, 0, -5, -10, 0, 5,
    5, 5, 5, 0, -10, -10, 0, 0, 0, 0, 0, 0, -10, -20, -10, -10, -5, -5, -10, -10, -20,
];
const KING_TABLE: [i32; 64] = [
    20, 30, 10, 0, 0, 10, 30, 20, 20, 20, 0, 0, 0, 0, 20, 20, -10, -20, -20, -20, -20, -20, -20, -10, -20, -30, -30, -40, -40, -30, -30, -20, -30, -40, -40, -50,
    -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40, -30,
];

fn table(kind: i8) -> &'static [i32; 64] {
    match kind {
        PAWN => &PAWN_TABLE,
        KNIGHT => &KNIGHT_TABLE,
        BISHOP => &BISHOP_TABLE,
        ROOK => &ROOK_TABLE,
        QUEEN => &QUEEN_TABLE,
        _ => &KING_TABLE,
    }
}

/// The position's score for the side to move, in centipawns.
pub fn evaluate(position: &Position) -> i32 {
    let mut score = 0;
    for square in 0..128usize {
        if square & 0x88 != 0 {
            continue;
        }
        let piece = position.board[square];
        if piece == 0 {
            continue;
        }
        let kind = piece.abs();
        let index = (square >> 4) * 8 + (square & 7);
        if piece > 0 {
            score += VALUES[kind as usize] + table(kind)[index];
        } else {
            score -= VALUES[kind as usize] + table(kind)[index ^ 56];
        }
    }
    if position.side == WHITE { score } else { -score }
}

/// In how many moves a score mates: positive when the side it scores for mates, negative when it's
/// mated, and `None` when the score isn't a mate.
pub fn mate_in(score: i32) -> Option<i32> {
    if score.abs() < MATE - MAX_PLY as i32 {
        return None;
    }
    let moves = (MATE - score.abs() + 1) / 2;
    Some(if score > 0 { moves } else { -moves })
}

const EXACT: u8 = 1;
const LOWER: u8 = 2;
const UPPER: u8 = 3;

#[derive(Clone, Copy, Default)]
struct Entry {
    hash: u64,
    depth: i32,
    score: i32,
    bound: u8,
    best: Move,
}

/// When to stop. Depth alone is what the benchmark uses, because it ends both engines at the same
/// node; the server adds a time limit and a stop flag.
pub struct Limits<'a> {
    pub depth: u32,
    pub time: Option<Duration>,
    pub stop: Option<&'a AtomicBool>,
}

/// One finished depth of the search.
#[derive(Clone, Debug)]
pub struct Iteration {
    pub depth: u32,
    pub score: i32,
    /// Positions visited so far in the whole search.
    pub nodes: u64,
    pub elapsed: Duration,
    /// The moves the engine expects, best first.
    pub line: Vec<Move>,
}

pub enum Event<'a> {
    Iteration(&'a Iteration),
    /// Sent every 16,384 positions, so a page can watch the count climb inside a depth.
    Nodes(u64),
}

pub struct Outcome {
    pub best: Move,
    /// The last depth that finished, which is what `best` comes from.
    pub last: Option<Iteration>,
    /// Every depth that finished, shallowest first.
    pub iterations: Vec<Iteration>,
    pub nodes: u64,
    pub elapsed: Duration,
}

struct Searcher<'a, 'b> {
    table: Vec<Entry>,
    nodes: u64,
    started: Instant,
    limits: &'a Limits<'a>,
    stopped: bool,
    on_event: &'b mut dyn FnMut(Event),
}

/// Search `position` and pick a move, calling `on_event` as it goes.
pub fn search(position: &mut Position, limits: &Limits, on_event: &mut dyn FnMut(Event)) -> Outcome {
    let mut searcher = Searcher { table: vec![Entry::default(); TABLE_SIZE], nodes: 0, started: Instant::now(), limits, stopped: false, on_event };
    let mut iterations: Vec<Iteration> = Vec::new();
    let mut best = position.legal_moves().first().copied().unwrap_or(Move::NONE);

    for depth in 1..=limits.depth.min(MAX_PLY as u32 - 1) {
        let score = searcher.negamax(position, depth as i32, 0, -INFINITY, INFINITY);
        if searcher.stopped {
            break;
        }
        let line = searcher.line(position, depth);
        if let Some(&first) = line.first() {
            best = first;
        }
        let iteration = Iteration { depth, score, nodes: searcher.nodes, elapsed: searcher.started.elapsed(), line };
        (searcher.on_event)(Event::Iteration(&iteration));
        iterations.push(iteration);
        if score.abs() >= MATE - MAX_PLY as i32 {
            break;
        }
    }

    Outcome { best, last: iterations.last().cloned(), iterations, nodes: searcher.nodes, elapsed: searcher.started.elapsed() }
}

impl Searcher<'_, '_> {
    fn should_stop(&mut self) -> bool {
        if self.nodes & 16383 == 0 {
            (self.on_event)(Event::Nodes(self.nodes));
            let late = self.limits.time.is_some_and(|time| self.started.elapsed() >= time);
            let told = self.limits.stop.is_some_and(|stop| stop.load(Ordering::Relaxed));
            if late || told {
                self.stopped = true;
            }
        }
        self.stopped
    }

    fn negamax(&mut self, position: &mut Position, depth: i32, ply: usize, mut alpha: i32, beta: i32) -> i32 {
        self.nodes += 1;
        if self.should_stop() {
            return 0;
        }
        if ply > 0 && (position.is_repetition() || position.halfmoves >= 100) {
            return 0;
        }
        let in_check = position.in_check();
        let depth = if in_check { depth + 1 } else { depth };
        if depth <= 0 || ply >= MAX_PLY - 1 {
            return self.quiesce(position, ply, alpha, beta);
        }

        let slot = (position.hash as usize) & (TABLE_SIZE - 1);
        let entry = self.table[slot];
        let mut hinted = Move::NONE;
        if entry.hash == position.hash {
            hinted = entry.best;
            if ply > 0 && entry.depth >= depth {
                let score = entry.score;
                if entry.bound == EXACT || (entry.bound == LOWER && score >= beta) || (entry.bound == UPPER && score <= alpha) {
                    return score;
                }
            }
        }

        let moves = ordered(position, false, hinted);
        let original = alpha;
        let mut best_score = -INFINITY;
        let mut best = Move::NONE;
        let mut legal = 0;

        for mv in moves {
            position.make(mv);
            if position.left_in_check() {
                position.unmake();
                continue;
            }
            legal += 1;
            let score = -self.negamax(position, depth - 1, ply + 1, -beta, -alpha);
            position.unmake();
            if self.stopped {
                return 0;
            }
            if score > best_score {
                best_score = score;
                best = mv;
            }
            if score > alpha {
                alpha = score;
            }
            if alpha >= beta {
                break;
            }
        }

        if legal == 0 {
            return if in_check { -MATE + ply as i32 } else { 0 };
        }

        let bound = if best_score <= original {
            UPPER
        } else if best_score >= beta {
            LOWER
        } else {
            EXACT
        };
        self.table[slot] = Entry { hash: position.hash, depth, score: best_score, bound, best };
        best_score
    }

    /// Keep taking pieces until the position is quiet, so a search never stops in the middle of an exchange.
    fn quiesce(&mut self, position: &mut Position, ply: usize, mut alpha: i32, beta: i32) -> i32 {
        self.nodes += 1;
        if self.should_stop() {
            return 0;
        }
        let standing = evaluate(position);
        if standing >= beta {
            return standing;
        }
        if standing > alpha {
            alpha = standing;
        }
        if ply >= MAX_PLY - 1 {
            return standing;
        }

        for mv in ordered(position, true, Move::NONE) {
            position.make(mv);
            if position.left_in_check() {
                position.unmake();
                continue;
            }
            let score = -self.quiesce(position, ply + 1, -beta, -alpha);
            position.unmake();
            if self.stopped {
                return 0;
            }
            if score >= beta {
                return score;
            }
            if score > alpha {
                alpha = score;
            }
        }
        alpha
    }

    /// The line the table holds from here, checked to be legal and cut short on a repeat.
    fn line(&self, position: &mut Position, depth: u32) -> Vec<Move> {
        let mut line = Vec::new();
        let mut seen = Vec::new();
        while line.len() < depth as usize {
            let entry = self.table[(position.hash as usize) & (TABLE_SIZE - 1)];
            if entry.hash != position.hash || entry.best == Move::NONE || seen.contains(&position.hash) {
                break;
            }
            if !position.legal_moves().contains(&entry.best) {
                break;
            }
            seen.push(position.hash);
            position.make(entry.best);
            line.push(entry.best);
        }
        for _ in 0..line.len() {
            position.unmake();
        }
        line
    }
}

/// The moves to try, best guesses first: the table's move, then captures of the most valuable
/// piece by the least valuable one, then the rest in the order they were generated. The sort is
/// stable, which the PHP engine's `usort` matches.
fn ordered(position: &Position, captures_only: bool, hinted: Move) -> Vec<Move> {
    let mut moves = Vec::with_capacity(64);
    position.pseudo_moves(&mut moves, captures_only);
    let score = |mv: &Move| -> i32 {
        if *mv == hinted {
            return 1_000_000;
        }
        if mv.is_capture() {
            let victim = position.board[mv.to()].abs().max(PAWN);
            let attacker = position.board[mv.from()].abs();
            return 10_000 + VALUES[victim as usize] * 10 - attacker as i32;
        }
        if mv.promotion() == QUEEN {
            return 9_000;
        }
        0
    };
    moves.sort_by_key(|mv| -score(mv));
    moves
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best(fen: &str, depth: u32) -> String {
        let mut position = Position::from_fen(fen).unwrap();
        search(&mut position, &Limits { depth, time: None, stop: None }, &mut |_| {}).best.uci()
    }

    #[test]
    fn it_finds_mate_in_one() {
        assert_eq!(best("6k1/5ppp/8/8/8/8/8/R5K1 w - - 0 1", 3), "a1a8");
    }

    #[test]
    fn it_takes_a_hanging_queen() {
        assert_eq!(best("4k3/8/8/3q4/8/8/8/3RK3 w - - 0 1", 3), "d1d5");
    }

    #[test]
    fn it_does_not_take_a_defended_pawn_with_its_queen() {
        assert_ne!(best("4k3/8/2p5/3p4/8/8/8/3QK3 w - - 0 1", 4), "d1d5");
    }

    #[test]
    fn a_search_to_a_depth_always_visits_the_same_positions() {
        let count = || {
            let mut position = Position::start();
            search(&mut position, &Limits { depth: 5, time: None, stop: None }, &mut |_| {}).nodes
        };
        assert_eq!(count(), count());
    }
}
