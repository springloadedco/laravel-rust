<?php

// The chess engine in chess/src, written again in PHP line for line, so a search to the same depth
// visits the same positions in the same order. Only the language differs, which is what the
// comparison on /chess measures. Run it with `php chess/bench/chess.php`, beside
// `cargo run -p chess --release --example bench`, and the node counts must match.

declare(strict_types=1);

final class Chess
{
    const PAWN = 1, KNIGHT = 2, BISHOP = 3, ROOK = 4, QUEEN = 5, KING = 6;
    const WHITE = 1, BLACK = -1;
    const WK = 1, WQ = 2, BK = 4, BQ = 8;
    const CAPTURE = 1, EN_PASSANT = 2, CASTLE = 4, DOUBLE_PUSH = 8;
    const KNIGHT_STEPS = [33, 31, 18, 14, -33, -31, -18, -14];
    const BISHOP_STEPS = [17, 15, -17, -15];
    const ROOK_STEPS = [16, -16, 1, -1];
    const KING_STEPS = [16, -16, 1, -1, 17, 15, -17, -15];
    const SIDE_KEY = 12 * 128;
    const CASTLING_KEYS = self::SIDE_KEY + 1;
    const EN_PASSANT_KEYS = self::CASTLING_KEYS + 16;

    const MATE = 100000;
    const INFINITY = 1000000;
    const MAX_PLY = 64;
    const TABLE_SIZE = 1 << 18;
    const VALUES = [0, 100, 320, 330, 500, 900, 0];
    const EXACT = 1, LOWER = 2, UPPER = 3;

    const TABLES = [
        1 => [0, 0, 0, 0, 0, 0, 0, 0, 5, 10, 10, -20, -20, 10, 10, 5, 5, -5, -10, 0, 0, -10, -5, 5, 0, 0, 0, 20, 20, 0, 0, 0, 5, 5, 10, 25, 25, 10, 5, 5, 10, 10, 20, 30, 30, 20, 10, 10, 50, 50, 50, 50, 50, 50, 50, 50, 0, 0, 0, 0, 0, 0, 0, 0],
        2 => [-50, -40, -30, -30, -30, -30, -40, -50, -40, -20, 0, 5, 5, 0, -20, -40, -30, 5, 10, 15, 15, 10, 5, -30, -30, 0, 15, 20, 20, 15, 0, -30, -30, 5, 15, 20, 20, 15, 5, -30, -30, 0, 10, 15, 15, 10, 0, -30, -40, -20, 0, 0, 0, 0, -20, -40, -50, -40, -30, -30, -30, -30, -40, -50],
        3 => [-20, -10, -10, -10, -10, -10, -10, -20, -10, 5, 0, 0, 0, 0, 5, -10, -10, 10, 10, 10, 10, 10, 10, -10, -10, 0, 10, 10, 10, 10, 0, -10, -10, 5, 5, 10, 10, 5, 5, -10, -10, 0, 5, 10, 10, 5, 0, -10, -10, 0, 0, 0, 0, 0, 0, -10, -20, -10, -10, -10, -10, -10, -10, -20],
        4 => [0, 0, 0, 5, 5, 0, 0, 0, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, -5, 0, 0, 0, 0, 0, 0, -5, 5, 10, 10, 10, 10, 10, 10, 5, 0, 0, 0, 0, 0, 0, 0, 0],
        5 => [-20, -10, -10, -5, -5, -10, -10, -20, -10, 0, 5, 0, 0, 0, 0, -10, -10, 5, 5, 5, 5, 5, 0, -10, 0, 0, 5, 5, 5, 5, 0, -5, -5, 0, 5, 5, 5, 5, 0, -5, -10, 0, 5, 5, 5, 5, 0, -10, -10, 0, 0, 0, 0, 0, 0, -10, -20, -10, -10, -5, -5, -10, -10, -20],
        6 => [20, 30, 10, 0, 0, 10, 30, 20, 20, 20, 0, 0, 0, 0, 20, 20, -10, -20, -20, -20, -20, -20, -20, -10, -20, -30, -30, -40, -40, -30, -30, -20, -30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40, -30, -30, -40, -40, -50, -50, -40, -40, -30],
    ];

    public static array $keys = [];
    public static array $castlingMasks = [];

    public array $board;
    public int $side;
    public int $castling;
    public int $enPassant;
    public int $halfmoves;
    public int $hash = 0;
    public array $kings = [0, 0];
    public array $history = [];
    public array $undos = [];

    public int $nodes = 0;
    public array $tHash, $tDepth, $tScore, $tBound, $tBest;

    public static function boot(): void
    {
        $x = 0x2545F4914F6CDD1D;
        for ($i = 0; $i < 12 * 128 + 1 + 16 + 8; $i++) {
            // Rust's u64 shifts right without carrying the sign, so mask what PHP's carries in.
            $x ^= $x << 13;
            $x ^= ($x >> 7) & 0x01FFFFFFFFFFFFFF;
            $x ^= $x << 17;
            self::$keys[$i] = $x;
        }
        self::$castlingMasks = array_fill(0, 128, 15);
        self::$castlingMasks[0] = 15 & ~self::WQ;
        self::$castlingMasks[4] = 15 & ~(self::WK | self::WQ);
        self::$castlingMasks[7] = 15 & ~self::WK;
        self::$castlingMasks[112] = 15 & ~self::BQ;
        self::$castlingMasks[116] = 15 & ~(self::BK | self::BQ);
        self::$castlingMasks[119] = 15 & ~self::BK;
    }

    public function __construct(string $fen)
    {
        $fields = preg_split('/\s+/', trim($fen));
        $this->board = array_fill(0, 128, 0);
        $rank = 7;
        $file = 0;
        foreach (str_split($fields[0]) as $c) {
            if ($c === '/') {
                $rank--;
                $file = 0;
            } elseif (ctype_digit($c)) {
                $file += (int) $c;
            } else {
                $kind = strpos('pnbrqk', strtolower($c)) + 1;
                $side = ctype_upper($c) ? self::WHITE : self::BLACK;
                $square = $rank * 16 + $file;
                $this->board[$square] = $kind * $side;
                if ($kind === self::KING) {
                    $this->kings[$side === self::WHITE ? 0 : 1] = $square;
                }
                $file++;
            }
        }
        $this->side = $fields[1] === 'w' ? self::WHITE : self::BLACK;
        $this->castling = 0;
        foreach (str_split($fields[2] ?? '-') as $c) {
            $this->castling |= ['K' => self::WK, 'Q' => self::WQ, 'k' => self::BK, 'q' => self::BQ][$c] ?? 0;
        }
        $ep = $fields[3] ?? '-';
        $this->enPassant = $ep === '-' ? -1 : (ord($ep[1]) - 49) * 16 + (ord($ep[0]) - 97);
        $this->halfmoves = (int) ($fields[4] ?? 0);
        $this->hash = $this->fullHash();
    }

    private static function pieceKey(int $piece, int $square): int
    {
        $index = $piece > 0 ? $piece - 1 : 5 - $piece;
        return self::$keys[$index * 128 + $square];
    }

    private function fullHash(): int
    {
        $hash = 0;
        for ($sq = 0; $sq < 128; $sq++) {
            if (($sq & 0x88) === 0 && $this->board[$sq] !== 0) {
                $hash ^= self::pieceKey($this->board[$sq], $sq);
            }
        }
        if ($this->side === self::BLACK) {
            $hash ^= self::$keys[self::SIDE_KEY];
        }
        $hash ^= self::$keys[self::CASTLING_KEYS + $this->castling];
        if ($this->enPassant >= 0) {
            $hash ^= self::$keys[self::EN_PASSANT_KEYS + ($this->enPassant & 7)];
        }
        return $hash;
    }

    private static function move(int $from, int $to, int $promotion, int $flags): int
    {
        return $from | ($to << 7) | ($promotion << 14) | ($flags << 17);
    }

    public function isAttacked(int $square, int $by): bool
    {
        $b = $this->board;
        $at = static fn (int $t): int => ($t & 0x88) === 0 ? $b[$t] : 0;
        if ($by === self::WHITE) {
            if ($at($square - 15) === self::PAWN || $at($square - 17) === self::PAWN) return true;
        } elseif ($at($square + 15) === -self::PAWN || $at($square + 17) === -self::PAWN) {
            return true;
        }
        foreach (self::KNIGHT_STEPS as $s) if ($at($square + $s) === self::KNIGHT * $by) return true;
        foreach (self::KING_STEPS as $s) if ($at($square + $s) === self::KING * $by) return true;
        foreach (self::BISHOP_STEPS as $s) {
            for ($t = $square + $s; ($t & 0x88) === 0; $t += $s) {
                $p = $b[$t];
                if ($p !== 0) {
                    if ($p === self::BISHOP * $by || $p === self::QUEEN * $by) return true;
                    break;
                }
            }
        }
        foreach (self::ROOK_STEPS as $s) {
            for ($t = $square + $s; ($t & 0x88) === 0; $t += $s) {
                $p = $b[$t];
                if ($p !== 0) {
                    if ($p === self::ROOK * $by || $p === self::QUEEN * $by) return true;
                    break;
                }
            }
        }
        return false;
    }

    public function inCheck(): bool
    {
        return $this->isAttacked($this->kings[$this->side === self::WHITE ? 0 : 1], -$this->side);
    }

    public function leftInCheck(): bool
    {
        return $this->isAttacked($this->kings[$this->side === self::WHITE ? 1 : 0], $this->side);
    }

    public function pseudoMoves(bool $capturesOnly): array
    {
        $moves = [];
        $side = $this->side;
        $forward = $side === self::WHITE ? 16 : -16;
        [$startRank, $lastRank] = $side === self::WHITE ? [1, 7] : [6, 0];

        for ($from = 0; $from < 128; $from++) {
            if ($from & 0x88) continue;
            $piece = $this->board[$from];
            if ($piece === 0 || ($piece > 0) !== ($side > 0)) continue;

            switch (abs($piece)) {
                case self::PAWN:
                    $one = $from + $forward;
                    if (!$capturesOnly && ($one & 0x88) === 0 && $this->board[$one] === 0) {
                        self::pushPawn($moves, $from, $one, 0, $lastRank);
                        $two = $one + $forward;
                        if (($from >> 4) === $startRank && $this->board[$two] === 0) {
                            $moves[] = self::move($from, $two, 0, self::DOUBLE_PUSH);
                        }
                    }
                    foreach ([$one - 1, $one + 1] as $t) {
                        if ($t & 0x88) continue;
                        $v = $this->board[$t];
                        if ($v !== 0 && ($v > 0) !== ($side > 0)) {
                            self::pushPawn($moves, $from, $t, self::CAPTURE, $lastRank);
                        } elseif ($t === $this->enPassant) {
                            $moves[] = self::move($from, $t, 0, self::CAPTURE | self::EN_PASSANT);
                        }
                    }
                    break;
                case self::KNIGHT: $this->steps($moves, $from, self::KNIGHT_STEPS, false, $capturesOnly); break;
                case self::BISHOP: $this->steps($moves, $from, self::BISHOP_STEPS, true, $capturesOnly); break;
                case self::ROOK: $this->steps($moves, $from, self::ROOK_STEPS, true, $capturesOnly); break;
                case self::QUEEN: $this->steps($moves, $from, self::KING_STEPS, true, $capturesOnly); break;
                default:
                    $this->steps($moves, $from, self::KING_STEPS, false, $capturesOnly);
                    if (!$capturesOnly) $this->castles($moves, $from);
            }
        }
        return $moves;
    }

    private function steps(array &$moves, int $from, array $steps, bool $slides, bool $capturesOnly): void
    {
        foreach ($steps as $s) {
            for ($t = $from + $s; ($t & 0x88) === 0; $t += $s) {
                $v = $this->board[$t];
                if ($v === 0) {
                    if (!$capturesOnly) $moves[] = self::move($from, $t, 0, 0);
                } else {
                    if (($v > 0) !== ($this->side > 0)) $moves[] = self::move($from, $t, 0, self::CAPTURE);
                    break;
                }
                if (!$slides) break;
            }
        }
    }

    private function castles(array &$moves, int $from): void
    {
        [$ks, $qs, $home] = $this->side === self::WHITE ? [self::WK, self::WQ, 4] : [self::BK, self::BQ, 116];
        if ($from !== $home || ($this->castling & ($ks | $qs)) === 0 || $this->isAttacked($home, -$this->side)) return;
        if (($this->castling & $ks) && $this->board[$home + 1] === 0 && $this->board[$home + 2] === 0 && !$this->isAttacked($home + 1, -$this->side)) {
            $moves[] = self::move($home, $home + 2, 0, self::CASTLE);
        }
        if (($this->castling & $qs) && $this->board[$home - 1] === 0 && $this->board[$home - 2] === 0 && $this->board[$home - 3] === 0 && !$this->isAttacked($home - 1, -$this->side)) {
            $moves[] = self::move($home, $home - 2, 0, self::CASTLE);
        }
    }

    private static function pushPawn(array &$moves, int $from, int $to, int $flags, int $lastRank): void
    {
        if (($to >> 4) === $lastRank) {
            foreach ([self::QUEEN, self::ROOK, self::BISHOP, self::KNIGHT] as $p) $moves[] = self::move($from, $to, $p, $flags);
        } else {
            $moves[] = self::move($from, $to, 0, $flags);
        }
    }

    public function make(int $mv): void
    {
        $from = $mv & 127;
        $to = ($mv >> 7) & 127;
        $promotion = ($mv >> 14) & 7;
        $flags = $mv >> 17;
        $side = $this->side;
        $piece = $this->board[$from];
        $captured = $this->board[$to];

        $this->undos[] = [$mv, 0, $this->castling, $this->enPassant, $this->halfmoves, $this->hash];
        $this->history[] = $this->hash;

        $hash = $this->hash ^ self::$keys[self::SIDE_KEY] ^ self::$keys[self::CASTLING_KEYS + $this->castling];
        if ($this->enPassant >= 0) $hash ^= self::$keys[self::EN_PASSANT_KEYS + ($this->enPassant & 7)];

        if ($flags & self::EN_PASSANT) {
            $taken = $to - ($side === self::WHITE ? 16 : -16);
            $captured = $this->board[$taken];
            $this->board[$taken] = 0;
            $hash ^= self::pieceKey($captured, $taken);
        } elseif ($captured !== 0) {
            $hash ^= self::pieceKey($captured, $to);
        }

        $landed = $promotion !== 0 ? $promotion * $side : $piece;
        $this->board[$to] = $landed;
        $this->board[$from] = 0;
        $hash ^= self::pieceKey($piece, $from) ^ self::pieceKey($landed, $to);

        if ($flags & self::CASTLE) {
            [$rf, $rt] = $to > $from ? [$from + 3, $from + 1] : [$from - 4, $from - 1];
            $rook = $this->board[$rf];
            $this->board[$rt] = $rook;
            $this->board[$rf] = 0;
            $hash ^= self::pieceKey($rook, $rf) ^ self::pieceKey($rook, $rt);
        }
        if (abs($piece) === self::KING) $this->kings[$side === self::WHITE ? 0 : 1] = $to;

        $this->castling &= self::$castlingMasks[$from] & self::$castlingMasks[$to];
        $this->enPassant = ($flags & self::DOUBLE_PUSH) ? intdiv($from + $to, 2) : -1;
        $hash ^= self::$keys[self::CASTLING_KEYS + $this->castling];
        if ($this->enPassant >= 0) $hash ^= self::$keys[self::EN_PASSANT_KEYS + ($this->enPassant & 7)];

        $this->halfmoves = (abs($piece) === self::PAWN || $captured !== 0) ? 0 : $this->halfmoves + 1;
        $this->side = -$side;
        $this->hash = $hash;
        $this->undos[count($this->undos) - 1][1] = $captured;
    }

    public function unmake(): void
    {
        [$mv, $captured, $castling, $enPassant, $halfmoves, $hash] = array_pop($this->undos);
        array_pop($this->history);
        $from = $mv & 127;
        $to = ($mv >> 7) & 127;
        $promotion = ($mv >> 14) & 7;
        $flags = $mv >> 17;
        $side = -$this->side;
        $piece = $promotion !== 0 ? self::PAWN * $side : $this->board[$to];

        $this->board[$from] = $piece;
        if ($flags & self::EN_PASSANT) {
            $this->board[$to] = 0;
            $this->board[$to - ($side === self::WHITE ? 16 : -16)] = $captured;
        } else {
            $this->board[$to] = $captured;
        }
        if ($flags & self::CASTLE) {
            [$rf, $rt] = $to > $from ? [$from + 3, $from + 1] : [$from - 4, $from - 1];
            $this->board[$rf] = $this->board[$rt];
            $this->board[$rt] = 0;
        }
        if (abs($piece) === self::KING) $this->kings[$side === self::WHITE ? 0 : 1] = $from;

        $this->side = $side;
        $this->castling = $castling;
        $this->enPassant = $enPassant;
        $this->halfmoves = $halfmoves;
        $this->hash = $hash;
    }

    private function isRepetition(): bool
    {
        $len = count($this->history);
        for ($back = 2; $back <= $this->halfmoves && $back <= $len; $back += 2) {
            if ($this->history[$len - $back] === $this->hash) return true;
        }
        return false;
    }

    public function evaluate(): int
    {
        $score = 0;
        for ($sq = 0; $sq < 128; $sq++) {
            if ($sq & 0x88) continue;
            $p = $this->board[$sq];
            if ($p === 0) continue;
            $kind = abs($p);
            $i = ($sq >> 4) * 8 + ($sq & 7);
            if ($p > 0) $score += self::VALUES[$kind] + self::TABLES[$kind][$i];
            else $score -= self::VALUES[$kind] + self::TABLES[$kind][$i ^ 56];
        }
        return $this->side === self::WHITE ? $score : -$score;
    }

    private function ordered(bool $capturesOnly, int $hinted): array
    {
        $moves = $this->pseudoMoves($capturesOnly);
        $keyed = [];
        foreach ($moves as $mv) {
            if ($mv === $hinted) $s = 1000000;
            elseif (($mv >> 17) & self::CAPTURE) {
                $victim = max(abs($this->board[($mv >> 7) & 127]), self::PAWN);
                $s = 10000 + self::VALUES[$victim] * 10 - abs($this->board[$mv & 127]);
            } elseif ((($mv >> 14) & 7) === self::QUEEN) $s = 9000;
            else $s = 0;
            $keyed[] = [$s, $mv];
        }
        usort($keyed, static fn ($a, $b) => $b[0] <=> $a[0]);
        return array_column($keyed, 1);
    }

    public function search(int $depth): array
    {
        $this->nodes = 0;
        $this->tHash = array_fill(0, self::TABLE_SIZE, 0);
        $this->tDepth = array_fill(0, self::TABLE_SIZE, 0);
        $this->tScore = array_fill(0, self::TABLE_SIZE, 0);
        $this->tBound = array_fill(0, self::TABLE_SIZE, 0);
        $this->tBest = array_fill(0, self::TABLE_SIZE, 0);
        $score = 0;
        for ($d = 1; $d <= $depth; $d++) {
            $score = $this->negamax($d, 0, -self::INFINITY, self::INFINITY);
            if (abs($score) >= self::MATE - self::MAX_PLY) break;
        }
        return [$this->tBest[$this->hash & (self::TABLE_SIZE - 1)], $score, $this->nodes];
    }

    private function negamax(int $depth, int $ply, int $alpha, int $beta): int
    {
        $this->nodes++;
        if ($ply > 0 && ($this->isRepetition() || $this->halfmoves >= 100)) return 0;
        $inCheck = $this->inCheck();
        if ($inCheck) $depth++;
        if ($depth <= 0 || $ply >= self::MAX_PLY - 1) return $this->quiesce($ply, $alpha, $beta);

        $slot = $this->hash & (self::TABLE_SIZE - 1);
        $hinted = 0;
        if ($this->tHash[$slot] === $this->hash) {
            $hinted = $this->tBest[$slot];
            if ($ply > 0 && $this->tDepth[$slot] >= $depth) {
                $s = $this->tScore[$slot];
                $bound = $this->tBound[$slot];
                if ($bound === self::EXACT || ($bound === self::LOWER && $s >= $beta) || ($bound === self::UPPER && $s <= $alpha)) return $s;
            }
        }

        $original = $alpha;
        $bestScore = -self::INFINITY;
        $best = 0;
        $legal = 0;
        foreach ($this->ordered(false, $hinted) as $mv) {
            $this->make($mv);
            if ($this->leftInCheck()) {
                $this->unmake();
                continue;
            }
            $legal++;
            $s = -$this->negamax($depth - 1, $ply + 1, -$beta, -$alpha);
            $this->unmake();
            if ($s > $bestScore) {
                $bestScore = $s;
                $best = $mv;
            }
            if ($s > $alpha) $alpha = $s;
            if ($alpha >= $beta) break;
        }
        if ($legal === 0) return $inCheck ? -self::MATE + $ply : 0;

        $bound = $bestScore <= $original ? self::UPPER : ($bestScore >= $beta ? self::LOWER : self::EXACT);
        $this->tHash[$slot] = $this->hash;
        $this->tDepth[$slot] = $depth;
        $this->tScore[$slot] = $bestScore;
        $this->tBound[$slot] = $bound;
        $this->tBest[$slot] = $best;
        return $bestScore;
    }

    private function quiesce(int $ply, int $alpha, int $beta): int
    {
        $this->nodes++;
        $standing = $this->evaluate();
        if ($standing >= $beta) return $standing;
        if ($standing > $alpha) $alpha = $standing;
        if ($ply >= self::MAX_PLY - 1) return $standing;
        foreach ($this->ordered(true, 0) as $mv) {
            $this->make($mv);
            if ($this->leftInCheck()) {
                $this->unmake();
                continue;
            }
            $s = -$this->quiesce($ply + 1, -$beta, -$alpha);
            $this->unmake();
            if ($s >= $beta) return $s;
            if ($s > $alpha) $alpha = $s;
        }
        return $alpha;
    }

    public static function uci(int $mv): string
    {
        $name = static fn (int $sq): string => chr(97 + ($sq & 7)) . (($sq >> 4) + 1);
        $text = $name($mv & 127) . $name(($mv >> 7) & 127);
        $p = ($mv >> 14) & 7;
        return $p ? $text . 'nbrq'[$p - 2] : $text;
    }
}

Chess::boot();

// The same positions and depths as chess/examples/bench.rs.
$positions = [
    ['start', 'rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1', 6],
    ['middlegame', 'r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1', 5],
    ['endgame', '8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1', 8],
];
$totalNodes = 0;
$totalSeconds = 0.0;
foreach ($positions as [$name, $fen, $depth]) {
    $position = new Chess($fen);
    $started = hrtime(true);
    [$best, $score, $nodes] = $position->search($depth);
    $seconds = (hrtime(true) - $started) / 1e9;
    $totalNodes += $nodes;
    $totalSeconds += $seconds;
    printf("%-11s depth %d  best %-5s score %6d  nodes %9d  %7.3f s  %10.0f nodes/s\n", $name, $depth, Chess::uci($best), $score, $nodes, $seconds, $nodes / $seconds);
}
printf("total       nodes %d  %.3f s  %.0f nodes/s  (PHP %s, JIT %s)\n", $totalNodes, $totalSeconds, $totalNodes / $totalSeconds, PHP_VERSION, (function_exists('opcache_get_status') && (opcache_get_status(false)['jit']['on'] ?? false)) ? 'on' : 'off');
