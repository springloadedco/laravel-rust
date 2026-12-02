//! The rules of chess and an engine that plays them, for /chess.
//!
//! The board is 0x88: 128 squares, of which the 64 whose index has neither bit 3 nor bit 7 set are
//! on the board, so one AND tells whether a step left it. A square is `rank * 16 + file`, with a1 at
//! 0 and h8 at 119. A piece is a small number, positive for white and negative for black.
//!
//! `bench/chess.php` is the same engine written in PHP, line for line, so the two search exactly the
//! same positions in the same order and the only difference between them is the language. Change one
//! and change the other, or the node counts in `examples/bench.rs` stop matching.

mod search;

pub use search::{Event, Iteration, Limits, Outcome, mate_in, search};

pub const PAWN: i8 = 1;
pub const KNIGHT: i8 = 2;
pub const BISHOP: i8 = 3;
pub const ROOK: i8 = 4;
pub const QUEEN: i8 = 5;
pub const KING: i8 = 6;

pub const WHITE: i8 = 1;
pub const BLACK: i8 = -1;

const WHITE_KINGSIDE: u8 = 1;
const WHITE_QUEENSIDE: u8 = 2;
const BLACK_KINGSIDE: u8 = 4;
const BLACK_QUEENSIDE: u8 = 8;

const KNIGHT_STEPS: [i32; 8] = [33, 31, 18, 14, -33, -31, -18, -14];
const BISHOP_STEPS: [i32; 4] = [17, 15, -17, -15];
const ROOK_STEPS: [i32; 4] = [16, -16, 1, -1];
const KING_STEPS: [i32; 8] = [16, -16, 1, -1, 17, 15, -17, -15];

/// What castling rights stay when a move leaves or lands on a square: moving a king or a rook, or
/// taking a rook, loses the rights that need it.
const fn castling_masks() -> [u8; 128] {
    let mut masks = [15u8; 128];
    masks[0] = 15 & !WHITE_QUEENSIDE;
    masks[4] = 15 & !(WHITE_KINGSIDE | WHITE_QUEENSIDE);
    masks[7] = 15 & !WHITE_KINGSIDE;
    masks[112] = 15 & !BLACK_QUEENSIDE;
    masks[116] = 15 & !(BLACK_KINGSIDE | BLACK_QUEENSIDE);
    masks[119] = 15 & !BLACK_KINGSIDE;
    masks
}
const CASTLING_MASKS: [u8; 128] = castling_masks();

/// A move packed into a number: from (7 bits), to (7 bits), the piece a pawn becomes (3 bits), and flags.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Move(pub u32);

const CAPTURE: u32 = 1;
const EN_PASSANT: u32 = 2;
const CASTLE: u32 = 4;
const DOUBLE_PUSH: u32 = 8;

impl Move {
    pub const NONE: Move = Move(0);

    fn new(from: usize, to: usize, promotion: i8, flags: u32) -> Self {
        Move(from as u32 | (to as u32) << 7 | (promotion as u32) << 14 | flags << 17)
    }

    pub fn from(self) -> usize {
        (self.0 & 127) as usize
    }

    pub fn to(self) -> usize {
        (self.0 >> 7 & 127) as usize
    }

    /// The piece a pawn becomes, or 0.
    pub fn promotion(self) -> i8 {
        (self.0 >> 14 & 7) as i8
    }

    fn flags(self) -> u32 {
        self.0 >> 17
    }

    pub fn is_capture(self) -> bool {
        self.flags() & CAPTURE != 0
    }

    pub fn is_castle(self) -> bool {
        self.flags() & CASTLE != 0
    }

    /// The move as UCI writes it, such as e2e4 or e7e8q.
    pub fn uci(self) -> String {
        let mut text = format!("{}{}", square_name(self.from()), square_name(self.to()));
        if self.promotion() != 0 {
            text.push(['n', 'b', 'r', 'q'][(self.promotion() - KNIGHT) as usize]);
        }
        text
    }
}

pub fn square_name(square: usize) -> String {
    format!("{}{}", (b'a' + (square & 7) as u8) as char, (square >> 4) + 1)
}

/// Random numbers for hashing positions, from a fixed seed so every run, and the PHP engine, agree.
/// xorshift64 uses only shifts and XOR, which PHP's signed integers do the same way.
const fn keys() -> [u64; 12 * 128 + 1 + 16 + 8] {
    let mut keys = [0u64; 12 * 128 + 1 + 16 + 8];
    let mut x: u64 = 0x2545F4914F6CDD1D;
    let mut i = 0;
    while i < keys.len() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        keys[i] = x;
        i += 1;
    }
    keys
}
const KEYS: [u64; 12 * 128 + 1 + 16 + 8] = keys();
const SIDE_KEY: usize = 12 * 128;
const CASTLING_KEYS: usize = SIDE_KEY + 1;
const EN_PASSANT_KEYS: usize = CASTLING_KEYS + 16;

fn piece_key(piece: i8, square: usize) -> u64 {
    let index = if piece > 0 { piece - 1 } else { 5 - piece } as usize;
    KEYS[index * 128 + square]
}

#[derive(Clone)]
struct Undo {
    moved: Move,
    captured: i8,
    castling: u8,
    en_passant: i32,
    halfmoves: u32,
    hash: u64,
}

/// A position, with what it takes to take moves back and to see repetitions.
#[derive(Clone)]
pub struct Position {
    pub board: [i8; 128],
    /// `WHITE` or `BLACK`.
    pub side: i8,
    castling: u8,
    /// The square a pawn may take en passant, or -1.
    en_passant: i32,
    /// Moves since a pawn moved or a piece was taken, for the fifty-move rule.
    pub halfmoves: u32,
    pub fullmoves: u32,
    kings: [usize; 2],
    pub hash: u64,
    /// The hash of every position before this one in the game.
    history: Vec<u64>,
    undos: Vec<Undo>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Status {
    Playing,
    /// The side to move is mated.
    Checkmate,
    Stalemate,
    Repetition,
    FiftyMoves,
    InsufficientMaterial,
}

impl Position {
    pub fn start() -> Self {
        Self::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap()
    }

    pub fn from_fen(fen: &str) -> Option<Self> {
        let mut fields = fen.split_whitespace();
        let mut board = [0i8; 128];
        let mut kings = [0usize; 2];
        let mut rank = 7i32;
        let mut file = 0i32;

        for c in fields.next()?.chars() {
            match c {
                '/' => {
                    rank -= 1;
                    file = 0;
                }
                '1'..='8' => file += c as i32 - '0' as i32,
                _ => {
                    let kind = match c.to_ascii_lowercase() {
                        'p' => PAWN,
                        'n' => KNIGHT,
                        'b' => BISHOP,
                        'r' => ROOK,
                        'q' => QUEEN,
                        'k' => KING,
                        _ => return None,
                    };
                    if !(0..8).contains(&rank) || !(0..8).contains(&file) {
                        return None;
                    }
                    let square = (rank * 16 + file) as usize;
                    let side = if c.is_ascii_uppercase() { WHITE } else { BLACK };
                    board[square] = kind * side;
                    if kind == KING {
                        kings[if side == WHITE { 0 } else { 1 }] = square;
                    }
                    file += 1;
                }
            }
        }

        let side = match fields.next()? {
            "w" => WHITE,
            "b" => BLACK,
            _ => return None,
        };
        let mut castling = 0;
        for c in fields.next().unwrap_or("-").chars() {
            castling |= match c {
                'K' => WHITE_KINGSIDE,
                'Q' => WHITE_QUEENSIDE,
                'k' => BLACK_KINGSIDE,
                'q' => BLACK_QUEENSIDE,
                _ => 0,
            };
        }
        let en_passant = match fields.next().unwrap_or("-").as_bytes() {
            [file @ b'a'..=b'h', rank @ b'1'..=b'8'] => i32::from(rank - b'1') * 16 + i32::from(file - b'a'),
            _ => -1,
        };
        let halfmoves = fields.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let fullmoves = fields.next().and_then(|n| n.parse().ok()).unwrap_or(1);

        let mut position = Position { board, side, castling, en_passant, halfmoves, fullmoves, kings, hash: 0, history: Vec::new(), undos: Vec::new() };
        position.hash = position.full_hash();
        Some(position)
    }

    fn full_hash(&self) -> u64 {
        let mut hash = 0;
        for square in 0..128 {
            if square & 0x88 == 0 && self.board[square] != 0 {
                hash ^= piece_key(self.board[square], square);
            }
        }
        if self.side == BLACK {
            hash ^= KEYS[SIDE_KEY];
        }
        hash ^= KEYS[CASTLING_KEYS + self.castling as usize];
        if self.en_passant >= 0 {
            hash ^= KEYS[EN_PASSANT_KEYS + (self.en_passant & 7) as usize];
        }
        hash
    }

    /// The board as the first field of FEN.
    pub fn placement(&self) -> String {
        let mut text = String::new();
        for rank in (0..8).rev() {
            let mut empty = 0;
            for file in 0..8 {
                let piece = self.board[rank * 16 + file];
                if piece == 0 {
                    empty += 1;
                    continue;
                }
                if empty > 0 {
                    text.push_str(&empty.to_string());
                    empty = 0;
                }
                let c = b"pnbrqk"[(piece.abs() - 1) as usize] as char;
                text.push(if piece > 0 { c.to_ascii_uppercase() } else { c });
            }
            if empty > 0 {
                text.push_str(&empty.to_string());
            }
            if rank > 0 {
                text.push('/');
            }
        }
        text
    }

    pub fn king(&self, side: i8) -> usize {
        self.kings[if side == WHITE { 0 } else { 1 }]
    }

    /// Whether `by` attacks `square`.
    pub fn is_attacked(&self, square: usize, by: i8) -> bool {
        let square = square as i32;
        let board = &self.board;
        let at = |target: i32| -> i8 { if target & 0x88 == 0 { board[target as usize] } else { 0 } };

        // A white pawn attacks up the board, so it stands below the square...
        if by == WHITE {
            if at(square - 15) == PAWN || at(square - 17) == PAWN {
                return true;
            }
        } else if at(square + 15) == -PAWN || at(square + 17) == -PAWN {
            return true;
        }
        for step in KNIGHT_STEPS {
            if at(square + step) == KNIGHT * by {
                return true;
            }
        }
        for step in KING_STEPS {
            if at(square + step) == KING * by {
                return true;
            }
        }
        for step in BISHOP_STEPS {
            let mut target = square + step;
            while target & 0x88 == 0 {
                let piece = board[target as usize];
                if piece != 0 {
                    if piece == BISHOP * by || piece == QUEEN * by {
                        return true;
                    }
                    break;
                }
                target += step;
            }
        }
        for step in ROOK_STEPS {
            let mut target = square + step;
            while target & 0x88 == 0 {
                let piece = board[target as usize];
                if piece != 0 {
                    if piece == ROOK * by || piece == QUEEN * by {
                        return true;
                    }
                    break;
                }
                target += step;
            }
        }
        false
    }

    pub fn in_check(&self) -> bool {
        self.is_attacked(self.king(self.side), -self.side)
    }

    /// Every move the pieces of the side to move can make, including ones that leave its own king in
    /// check, in a fixed order. With `captures_only`, only moves that take a piece.
    pub fn pseudo_moves(&self, moves: &mut Vec<Move>, captures_only: bool) {
        moves.clear();
        let side = self.side;
        let forward: i32 = if side == WHITE { 16 } else { -16 };
        let (start_rank, last_rank) = if side == WHITE { (1, 7) } else { (6, 0) };

        for from in 0..128usize {
            if from & 0x88 != 0 {
                continue;
            }
            let piece = self.board[from];
            if piece == 0 || (piece > 0) != (side > 0) {
                continue;
            }
            let from_i = from as i32;

            match piece.abs() {
                PAWN => {
                    let one = from_i + forward;
                    if !captures_only && one & 0x88 == 0 && self.board[one as usize] == 0 {
                        push_pawn(moves, from, one as usize, 0, last_rank);
                        let two = one + forward;
                        if from >> 4 == start_rank && self.board[two as usize] == 0 {
                            moves.push(Move::new(from, two as usize, 0, DOUBLE_PUSH));
                        }
                    }
                    for target in [one - 1, one + 1] {
                        if target & 0x88 != 0 {
                            continue;
                        }
                        let victim = self.board[target as usize];
                        if victim != 0 && (victim > 0) != (side > 0) {
                            push_pawn(moves, from, target as usize, CAPTURE, last_rank);
                        } else if target == self.en_passant {
                            moves.push(Move::new(from, target as usize, 0, CAPTURE | EN_PASSANT));
                        }
                    }
                }
                KNIGHT => self.steps(moves, from, &KNIGHT_STEPS, false, captures_only),
                BISHOP => self.steps(moves, from, &BISHOP_STEPS, true, captures_only),
                ROOK => self.steps(moves, from, &ROOK_STEPS, true, captures_only),
                QUEEN => self.steps(moves, from, &KING_STEPS, true, captures_only),
                _ => {
                    self.steps(moves, from, &KING_STEPS, false, captures_only);
                    if !captures_only {
                        self.castles(moves, from);
                    }
                }
            }
        }
    }

    fn steps(&self, moves: &mut Vec<Move>, from: usize, steps: &[i32], slides: bool, captures_only: bool) {
        for &step in steps {
            let mut target = from as i32 + step;
            while target & 0x88 == 0 {
                let victim = self.board[target as usize];
                if victim == 0 {
                    if !captures_only {
                        moves.push(Move::new(from, target as usize, 0, 0));
                    }
                } else {
                    if (victim > 0) != (self.side > 0) {
                        moves.push(Move::new(from, target as usize, 0, CAPTURE));
                    }
                    break;
                }
                if !slides {
                    break;
                }
                target += step;
            }
        }
    }

    /// Castling, when the rights are there, the squares between are empty, and the king is not in
    /// check and does not pass through one. Landing in check is caught like any other move.
    fn castles(&self, moves: &mut Vec<Move>, from: usize) {
        let (kingside, queenside, home) = if self.side == WHITE { (WHITE_KINGSIDE, WHITE_QUEENSIDE, 4) } else { (BLACK_KINGSIDE, BLACK_QUEENSIDE, 116) };
        if from != home || self.castling & (kingside | queenside) == 0 || self.is_attacked(home, -self.side) {
            return;
        }
        if self.castling & kingside != 0 && self.board[home + 1] == 0 && self.board[home + 2] == 0 && !self.is_attacked(home + 1, -self.side) {
            moves.push(Move::new(home, home + 2, 0, CASTLE));
        }
        if self.castling & queenside != 0
            && self.board[home - 1] == 0
            && self.board[home - 2] == 0
            && self.board[home - 3] == 0
            && !self.is_attacked(home - 1, -self.side)
        {
            moves.push(Move::new(home, home - 2, 0, CASTLE));
        }
    }

    /// Play a move from `pseudo_moves`. It may leave the mover's king in check, which `left_in_check`
    /// then tells.
    pub fn make(&mut self, mv: Move) {
        let (from, to) = (mv.from(), mv.to());
        let side = self.side;
        let piece = self.board[from];
        let mut captured = self.board[to];

        self.undos.push(Undo { moved: mv, captured: 0, castling: self.castling, en_passant: self.en_passant, halfmoves: self.halfmoves, hash: self.hash });
        self.history.push(self.hash);

        let mut hash = self.hash ^ KEYS[SIDE_KEY] ^ KEYS[CASTLING_KEYS + self.castling as usize];
        if self.en_passant >= 0 {
            hash ^= KEYS[EN_PASSANT_KEYS + (self.en_passant & 7) as usize];
        }

        if mv.flags() & EN_PASSANT != 0 {
            let taken = (to as i32 - if side == WHITE { 16 } else { -16 }) as usize;
            captured = self.board[taken];
            self.board[taken] = 0;
            hash ^= piece_key(captured, taken);
        } else if captured != 0 {
            hash ^= piece_key(captured, to);
        }

        let landed = if mv.promotion() != 0 { mv.promotion() * side } else { piece };
        self.board[to] = landed;
        self.board[from] = 0;
        hash ^= piece_key(piece, from) ^ piece_key(landed, to);

        if mv.flags() & CASTLE != 0 {
            let (rook_from, rook_to) = if to > from { (from + 3, from + 1) } else { (from - 4, from - 1) };
            let rook = self.board[rook_from];
            self.board[rook_to] = rook;
            self.board[rook_from] = 0;
            hash ^= piece_key(rook, rook_from) ^ piece_key(rook, rook_to);
        }
        if piece.abs() == KING {
            self.kings[if side == WHITE { 0 } else { 1 }] = to;
        }

        self.castling &= CASTLING_MASKS[from] & CASTLING_MASKS[to];
        self.en_passant = if mv.flags() & DOUBLE_PUSH != 0 { (from + to) as i32 / 2 } else { -1 };
        hash ^= KEYS[CASTLING_KEYS + self.castling as usize];
        if self.en_passant >= 0 {
            hash ^= KEYS[EN_PASSANT_KEYS + (self.en_passant & 7) as usize];
        }

        self.halfmoves = if piece.abs() == PAWN || captured != 0 { 0 } else { self.halfmoves + 1 };
        if side == BLACK {
            self.fullmoves += 1;
        }
        self.side = -side;
        self.hash = hash;
        self.undos.last_mut().unwrap().captured = captured;
    }

    /// Take back the last move `make` played.
    pub fn unmake(&mut self) {
        let undo = self.undos.pop().unwrap();
        self.history.pop();
        let mv = undo.moved;
        let (from, to) = (mv.from(), mv.to());
        let side = -self.side;
        let landed = self.board[to];
        let piece = if mv.promotion() != 0 { PAWN * side } else { landed };

        self.board[from] = piece;
        if mv.flags() & EN_PASSANT != 0 {
            self.board[to] = 0;
            self.board[(to as i32 - if side == WHITE { 16 } else { -16 }) as usize] = undo.captured;
        } else {
            self.board[to] = undo.captured;
        }
        if mv.flags() & CASTLE != 0 {
            let (rook_from, rook_to) = if to > from { (from + 3, from + 1) } else { (from - 4, from - 1) };
            self.board[rook_from] = self.board[rook_to];
            self.board[rook_to] = 0;
        }
        if piece.abs() == KING {
            self.kings[if side == WHITE { 0 } else { 1 }] = from;
        }

        if side == BLACK {
            self.fullmoves -= 1;
        }
        self.side = side;
        self.castling = undo.castling;
        self.en_passant = undo.en_passant;
        self.halfmoves = undo.halfmoves;
        self.hash = undo.hash;
    }

    /// Whether the move just made left its own king in check, which makes it illegal.
    pub fn left_in_check(&self) -> bool {
        self.is_attacked(self.king(-self.side), self.side)
    }

    pub fn legal_moves(&mut self) -> Vec<Move> {
        let mut moves = Vec::with_capacity(64);
        self.pseudo_moves(&mut moves, false);
        moves.retain(|&mv| {
            self.make(mv);
            let legal = !self.left_in_check();
            self.unmake();
            legal
        });
        moves
    }

    /// Whether this position came up before, since the last move that can't be undone. Searching
    /// counts one repetition as a draw, which is what playing it twice more would be.
    pub fn is_repetition(&self) -> bool {
        let len = self.history.len();
        let mut back = 2;
        while back <= self.halfmoves as usize && back <= len {
            if self.history[len - back] == self.hash {
                return true;
            }
            back += 2;
        }
        false
    }

    /// Whether neither side has the pieces left to mate: kings alone, or with one knight or bishop.
    fn is_insufficient(&self) -> bool {
        let mut minors = 0;
        for square in 0..128 {
            if square & 0x88 != 0 {
                continue;
            }
            match self.board[square].abs() {
                0 | KING => {}
                KNIGHT | BISHOP => minors += 1,
                _ => return false,
            }
        }
        minors <= 1
    }

    /// Whether the game goes on, and why it ended if it didn't.
    pub fn status(&mut self) -> Status {
        if self.legal_moves().is_empty() {
            return if self.in_check() { Status::Checkmate } else { Status::Stalemate };
        }
        if self.history.iter().filter(|&&hash| hash == self.hash).count() >= 2 {
            return Status::Repetition;
        }
        if self.halfmoves >= 100 {
            return Status::FiftyMoves;
        }
        if self.is_insufficient() {
            return Status::InsufficientMaterial;
        }
        Status::Playing
    }

    /// The legal move UCI writes this way, such as e2e4 or e7e8q.
    pub fn parse_uci(&mut self, text: &str) -> Option<Move> {
        self.legal_moves().into_iter().find(|mv| mv.uci() == text)
    }

    /// A legal move as people write it, such as Nf3, exd5, O-O or e8=Q+.
    pub fn san(&mut self, mv: Move) -> String {
        let (from, to) = (mv.from(), mv.to());
        let kind = self.board[from].abs();
        let mut text = if mv.is_castle() {
            if to > from { "O-O".to_string() } else { "O-O-O".to_string() }
        } else if kind == PAWN {
            let mut text = String::new();
            if mv.is_capture() {
                text.push((b'a' + (from & 7) as u8) as char);
                text.push('x');
            }
            text.push_str(&square_name(to));
            if mv.promotion() != 0 {
                text.push('=');
                text.push(b"PNBRQK"[(mv.promotion() - 1) as usize] as char);
            }
            text
        } else {
            let mut text = String::from(b"PNBRQK"[(kind - 1) as usize] as char);
            let rivals: Vec<usize> = self
                .legal_moves()
                .into_iter()
                .filter(|other| other.to() == to && other.from() != from && self.board[other.from()].abs() == kind)
                .map(Move::from)
                .collect();
            if !rivals.is_empty() {
                let file = (b'a' + (from & 7) as u8) as char;
                let rank = (b'1' + (from >> 4) as u8) as char;
                if rivals.iter().all(|&rival| rival & 7 != from & 7) {
                    text.push(file);
                } else if rivals.iter().all(|&rival| rival >> 4 != from >> 4) {
                    text.push(rank);
                } else {
                    text.push(file);
                    text.push(rank);
                }
            }
            if mv.is_capture() {
                text.push('x');
            }
            text.push_str(&square_name(to));
            text
        };

        self.make(mv);
        if self.in_check() {
            text.push(if self.legal_moves().is_empty() { '#' } else { '+' });
        }
        self.unmake();
        text
    }
}

fn push_pawn(moves: &mut Vec<Move>, from: usize, to: usize, flags: u32, last_rank: usize) {
    if to >> 4 == last_rank {
        for promotion in [QUEEN, ROOK, BISHOP, KNIGHT] {
            moves.push(Move::new(from, to, promotion, flags));
        }
    } else {
        moves.push(Move::new(from, to, 0, flags));
    }
}

/// How many move sequences of `depth` there are, which tests move generation against known counts.
pub fn perft(position: &mut Position, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let mut moves = Vec::with_capacity(64);
    position.pseudo_moves(&mut moves, false);
    let mut count = 0;
    for mv in moves {
        position.make(mv);
        if !position.left_in_check() {
            count += perft(position, depth - 1);
        }
        position.unmake();
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    // Counts from https://www.chessprogramming.org/Perft_Results, each a position that catches a
    // different kind of mistake: castling through check, en passant that exposes the king, and
    // promotions that give check.
    const POSITIONS: [(&str, &[u64]); 5] = [
        ("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", &[20, 400, 8902, 197281]),
        ("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1", &[48, 2039, 97862, 4085603]),
        ("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", &[14, 191, 2812, 43238, 674624]),
        ("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1", &[6, 264, 9467, 422333]),
        ("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8", &[44, 1486, 62379, 2103487]),
    ];

    #[test]
    fn move_generation_matches_known_counts() {
        for (fen, counts) in POSITIONS {
            let mut position = Position::from_fen(fen).unwrap();
            for (depth, &expected) in counts.iter().enumerate() {
                assert_eq!(perft(&mut position, depth as u32 + 1), expected, "{fen} at depth {}", depth + 1);
            }
        }
    }

    #[test]
    fn hashing_as_you_go_matches_hashing_from_scratch() {
        let mut position = Position::from_fen(POSITIONS[1].0).unwrap();
        fn walk(position: &mut Position, depth: u32) {
            assert_eq!(position.hash, position.full_hash());
            if depth == 0 {
                return;
            }
            for mv in position.legal_moves() {
                position.make(mv);
                walk(position, depth - 1);
                position.unmake();
            }
        }
        walk(&mut position, 3);
    }

    fn play(position: &mut Position, moves: &str) {
        for text in moves.split_whitespace() {
            let mv = position.parse_uci(text).unwrap_or_else(|| panic!("{text} is not legal"));
            position.make(mv);
        }
    }

    #[test]
    fn games_end_the_way_the_rules_say() {
        let mut mate = Position::start();
        play(&mut mate, "f2f3 e7e5 g2g4 d8h4");
        assert_eq!(mate.status(), Status::Checkmate);

        let mut repeated = Position::start();
        play(&mut repeated, "g1f3 g8f6 f3g1 f6g8 g1f3 g8f6 f3g1");
        assert_eq!(repeated.status(), Status::Playing);
        play(&mut repeated, "f6g8");
        assert_eq!(repeated.status(), Status::Repetition);

        assert_eq!(Position::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap().status(), Status::Stalemate);
        assert_eq!(Position::from_fen("8/8/4k3/8/8/2N5/4K3/8 w - - 0 1").unwrap().status(), Status::InsufficientMaterial);
        assert_eq!(Position::from_fen("8/8/4k3/8/8/2R5/4K3/8 w - - 0 1").unwrap().status(), Status::Playing);
    }

    #[test]
    fn moves_are_written_the_way_people_write_them() {
        let mut position = Position::from_fen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1").unwrap();
        let san = |position: &mut Position, uci: &str| {
            let mv = position.parse_uci(uci).unwrap();
            position.san(mv)
        };
        assert_eq!(san(&mut position, "e1g1"), "O-O");
        assert_eq!(san(&mut position, "e1c1"), "O-O-O");
        assert_eq!(san(&mut position, "e5f7"), "Nxf7");
        assert_eq!(san(&mut position, "d5e6"), "dxe6");
        assert_eq!(san(&mut position, "c3b1"), "Nb1");
        assert_eq!(san(&mut position, "d2c1"), "Bc1");

        // Two rooks on the same file, so the rank tells them apart, and a promotion that mates.
        let mut rooks = Position::from_fen("7k/8/R7/8/8/8/R7/4K3 w - - 0 1").unwrap();
        assert_eq!(san(&mut rooks, "a2a4"), "R2a4");
        let mut promotion = Position::from_fen("7k/4P3/6K1/8/8/8/8/8 w - - 0 1").unwrap();
        assert_eq!(san(&mut promotion, "e7e8q"), "e8=Q#");
    }
}
