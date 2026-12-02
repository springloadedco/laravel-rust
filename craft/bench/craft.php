<?php

// Cratecraft's step in craft/src/lib.rs, written again in PHP line for line, so the same world
// with the same edits comes out the same, cell for cell. Only the language differs, which is what
// the comparison on /cratecraft measures. Run it with
// `php -d opcache.enable_cli=1 -d opcache.jit=tracing -d opcache.jit_buffer_size=64M craft/bench/craft.php`
// beside `cargo run -p craft-sim --release --example compare`, and the hashes must match.

declare(strict_types=1);

final class World
{
    const CHUNK = 16;
    const REACH = 4;
    const WAKE = self::REACH + 1;
    const EMPTY = 0, CHARCOAL = 1, SAND = 8, WATER = 9, FLOOR = 10, LOGO = 11, SPRINGLOADED = 12, KINDS = 13;
    const FORCE = 0x80;
    const SIDES = [[1, 0], [0, 1], [-1, 0], [0, -1]];
    const U32 = 0xffffffff;

    public int $tick = 0;
    public int $loose = 0;
    public array $cells;
    public array $moved;
    public array $awake;
    public array $dirty;

    public function __construct(public int $width, public int $height, public int $depth)
    {
        $cells = $width * $height * $depth;
        $chunks = intdiv($cells, self::CHUNK ** 3);
        $this->cells = array_fill(0, $cells, self::EMPTY);
        for ($at = 0; $at < $width * $depth; $at++) {
            $this->cells[$at] = self::FLOOR;
        }
        $this->moved = array_fill(0, $cells, 0);
        $this->awake = array_fill(0, $chunks, 1);
        $this->dirty = array_fill(0, $chunks, 1);
    }

    public function at(int $x, int $y, int $z): int
    {
        return $this->cells[($y * $this->depth + $z) * $this->width + $x];
    }

    public function hash(): int
    {
        $hash = (0x811c9dc5 ^ $this->tick) & self::U32;
        foreach ($this->cells as $cell) {
            $hash = (($hash ^ $cell) * 0x01000193) & self::U32;
        }

        return $hash;
    }

    public function edit(int $kind, int $x, int $y, int $z): ?int
    {
        $force = ($kind & self::FORCE) !== 0;
        $kind &= ~self::FORCE;
        if ($kind >= self::KINDS || $x >= $this->width || $y >= $this->height || $z >= $this->depth || (!$force && $y === 0)) {
            return null;
        }

        $there = $this->at($x, $y, $z);
        $may = $force || match ($kind) {
            self::EMPTY => !in_array($there, [self::EMPTY, self::FLOOR, self::LOGO, self::SPRINGLOADED], true),
            self::WATER => $there === self::EMPTY,
            default => $there === self::EMPTY || $there === self::WATER,
        };
        $full = !$force && self::isLoose($kind) && !self::isLoose($there) && $this->loose >= intdiv(count($this->cells), 8);
        if (!$may || $full || $there === $kind) {
            return null;
        }

        $this->set($x, $y, $z, $kind);

        return $there;
    }

    public function step(): void
    {
        $tick = $this->tick;
        $stamp = ($tick + 1) & self::U32;
        $across = intdiv($this->width, self::CHUNK);
        $deep = intdiv($this->depth, self::CHUNK);

        for ($y = 1; $y < $this->height; $y++) {
            $flipX = (($tick + $y) & 1) === 1;
            $flipZ = (($tick >> 1) & 1) === 1;
            $layer = intdiv($y, self::CHUNK) * $deep;

            for ($row = 0; $row < $this->depth; $row++) {
                $z = $flipZ ? $this->depth - 1 - $row : $row;
                $line = ($layer + intdiv($z, self::CHUNK)) * $across;

                for ($column = 0; $column < $across; $column++) {
                    $cx = $flipX ? $across - 1 - $column : $column;
                    if ($this->awake[$line + $cx] < $tick) {
                        continue;
                    }

                    for ($offset = 0; $offset < self::CHUNK; $offset++) {
                        $x = $cx * self::CHUNK + ($flipX ? self::CHUNK - 1 - $offset : $offset);
                        $at = ($y * $this->depth + $z) * $this->width + $x;
                        $kind = $this->cells[$at];
                        if (!self::isLoose($kind) || $this->moved[$at] === $stamp) {
                            continue;
                        }

                        if ($kind === self::SAND) {
                            $this->sand($x, $y, $z, $stamp);
                        } else {
                            $this->water($x, $y, $z, $stamp);
                        }
                    }
                }
            }
        }

        $this->tick = $stamp;
    }

    private function sand(int $x, int $y, int $z, int $stamp): void
    {
        if (self::isOpen($this->at($x, $y - 1, $z))) {
            $this->swap($x, $y, $z, $x, $y - 1, $z, $stamp);
            return;
        }

        foreach ($this->sides($x, $y, $z) as [$dx, $dz]) {
            $beside = $this->beside($x, $z, $dx, $dz, 1);
            if ($beside === null) {
                continue;
            }
            [$sx, $sz] = $beside;
            if (self::isOpen($this->at($sx, $y, $sz)) && self::isOpen($this->at($sx, $y - 1, $sz))) {
                $this->swap($x, $y, $z, $sx, $y - 1, $sz, $stamp);
                return;
            }
        }
    }

    private function water(int $x, int $y, int $z, int $stamp): void
    {
        if ($this->at($x, $y - 1, $z) === self::EMPTY) {
            $this->swap($x, $y, $z, $x, $y - 1, $z, $stamp);
            return;
        }

        $nearest = null;
        foreach ($this->sides($x, $y, $z) as [$dx, $dz]) {
            for ($far = 1; $far <= self::REACH; $far++) {
                if ($nearest !== null && $nearest[2] <= $far) {
                    break;
                }
                $beside = $this->beside($x, $z, $dx, $dz, $far);
                if ($beside === null) {
                    break;
                }
                [$sx, $sz] = $beside;
                if ($this->at($sx, $y, $sz) !== self::EMPTY) {
                    break;
                }
                if ($this->at($sx, $y - 1, $sz) === self::EMPTY) {
                    [$nx, $nz] = $this->beside($x, $z, $dx, $dz, 1);
                    $nearest = [$nx, $nz, $far];
                    break;
                }
            }
        }

        if ($nearest !== null) {
            [$nx, $nz, $far] = $nearest;
            $this->swap($x, $y, $z, $nx, $far === 1 ? $y - 1 : $y, $nz, $stamp);
        }
    }

    private function sides(int $x, int $y, int $z): array
    {
        $roll = self::roll($x, $y, $z, $this->tick);
        $first = $roll & 3;
        $turn = ($roll & 4) === 0 ? 1 : 3;

        return [
            self::SIDES[$first],
            self::SIDES[($first + $turn) % 4],
            self::SIDES[($first + 2 * $turn) % 4],
            self::SIDES[($first + 3 * $turn) % 4],
        ];
    }

    private function beside(int $x, int $z, int $dx, int $dz, int $far): ?array
    {
        $x += $dx * $far;
        $z += $dz * $far;

        return $x < 0 || $x >= $this->width || $z < 0 || $z >= $this->depth ? null : [$x, $z];
    }

    private function swap(int $ax, int $ay, int $az, int $bx, int $by, int $bz, int $stamp): void
    {
        $a = ($ay * $this->depth + $az) * $this->width + $ax;
        $b = ($by * $this->depth + $bz) * $this->width + $bx;
        [$this->cells[$a], $this->cells[$b]] = [$this->cells[$b], $this->cells[$a]];
        $this->moved[$a] = $stamp;
        $this->moved[$b] = $stamp;
        $this->wake($ax, $ay, $az);
        $this->wake($bx, $by, $bz);
    }

    private function set(int $x, int $y, int $z, int $kind): void
    {
        $at = ($y * $this->depth + $z) * $this->width + $x;
        $this->loose += (self::isLoose($kind) ? 1 : 0) - (self::isLoose($this->cells[$at]) ? 1 : 0);
        $this->cells[$at] = $kind;
        $this->wake($x, $y, $z);
    }

    private function wake(int $x, int $y, int $z): void
    {
        $across = intdiv($this->width, self::CHUNK);
        $deep = intdiv($this->depth, self::CHUNK);
        $until = ($this->tick + 1) & self::U32;
        $low = fn (int $at) => intdiv(max(0, $at - self::WAKE), self::CHUNK);
        $high = fn (int $at, int $size) => intdiv(min($at + self::WAKE, $size - 1), self::CHUNK);

        for ($cy = $low($y); $cy <= $high($y, $this->height); $cy++) {
            for ($cz = $low($z); $cz <= $high($z, $this->depth); $cz++) {
                for ($cx = $low($x); $cx <= $high($x, $this->width); $cx++) {
                    $this->awake[($cy * $deep + $cz) * $across + $cx] = $until;
                }
            }
        }
        $this->dirty[(intdiv($y, self::CHUNK) * $deep + intdiv($z, self::CHUNK)) * $across + intdiv($x, self::CHUNK)] = 1;
    }

    private static function isLoose(int $kind): bool
    {
        return $kind === self::SAND || $kind === self::WATER;
    }

    private static function isOpen(int $kind): bool
    {
        return $kind === self::EMPTY || $kind === self::WATER;
    }

    public static function roll(int $x, int $y, int $z, int $tick): int
    {
        $hash = (($x * 0x9e3779b1) & self::U32) ^ (($y * 0x85ebca77) & self::U32) ^ (($z * 0xc2b2ae3d) & self::U32) ^ (($tick * 0x27d4eb2f) & self::U32);
        $hash ^= $hash >> 15;
        $hash = ($hash * 0x2c1b3c6d) & self::U32;
        $hash ^= $hash >> 12;
        $hash = ($hash * 0x297a2d39) & self::U32;

        return $hash ^ ($hash >> 15);
    }
}

// The scenario in craft/examples/compare.rs: a crowd of 20 pouring and building for 20 seconds,
// then 10 seconds of the world settling.
$seed = 1;
$random = function () use (&$seed): int {
    $seed ^= ($seed << 13) & World::U32;
    $seed ^= $seed >> 17;
    $seed ^= ($seed << 5) & World::U32;

    return $seed;
};

[$width, $height, $depth] = [128, 64, 128];
$world = new World($width, $height, $depth);
$spots = [];
for ($person = 0; $person < 20; $person++) {
    $spots[] = [$random() % $width, $random() % $depth];
}

$crowd = 0;
for ($tick = 0; $tick < 600; $tick++) {
    if ($tick % 2 === 0) {
        for ($n = 0; $n < 16; $n++) {
            [$sx, $sz] = $spots[$random() % 20];
            $kind = [World::SAND, World::WATER, World::WATER, World::CHARCOAL][$random() % 4];
            $x = min($sx + $random() % 9, $width - 1);
            $z = min($sz + $random() % 9, $depth - 1);
            $y = $kind === World::CHARCOAL ? 1 + $random() % 6 : intdiv($height, 2) + $random() % 8;
            $world->edit($kind, $x, $y, $z);
        }
    }
    $started = hrtime(true);
    $world->step();
    $crowd += hrtime(true) - $started;
}

$settled = 0;
for ($tick = 0; $tick < 300; $tick++) {
    $started = hrtime(true);
    $world->step();
    $settled += hrtime(true) - $started;
}

printf("crowd %.3f ms a step · settled %.3f ms a step · %d loose · hash %x\n", $crowd / 600 / 1e6, $settled / 300 / 1e6, $world->loose, $world->hash());
