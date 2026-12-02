<?php

// The canvas's territories in territory/src, written again in PHP line for line, so both find the
// same regions in the same order. Only the language differs, which is what the comparison on
// /canvas measures. Run it with `php territory/bench/territory.php`, beside
// `cargo run -p territory --release --example bench`, and the regions and hash must match.

declare(strict_types=1);

const WIDTH = 1024;
const RUNS = 21;

/**
 * Finds every region of $width-wide $pixels, where a region is painted pixels of one colour that
 * touch up, down, left or right, and ranks the $count biggest. Unpainted pixels are in none.
 */
function territories(array $pixels, array $owners, int $width, int $count): array
{
    $n = count($pixels);
    $labels = array_fill(0, $n, 0);
    $parent = [0];

    for ($i = 0; $i < $n; $i++) {
        $color = $pixels[$i];
        if ($color === 0 || $owners[$i] === 0) {
            continue;
        }
        $x = $i % $width;
        $left = $x > 0 && $pixels[$i - 1] === $color ? $labels[$i - 1] : 0;
        $up = $i >= $width && $pixels[$i - $width] === $color ? $labels[$i - $width] : 0;
        if ($left === 0 && $up === 0) {
            $label = count($parent);
            $parent[] = $label;
            $labels[$i] = $label;
        } elseif ($up === 0) {
            $labels[$i] = $left;
        } elseif ($left === 0) {
            $labels[$i] = $up;
        } else {
            $labels[$i] = $left;
            if ($left !== $up) {
                $a = find($parent, $left);
                $b = find($parent, $up);
                if ($a < $b) {
                    $parent[$b] = $a;
                } elseif ($b < $a) {
                    $parent[$a] = $b;
                }
            }
        }
    }

    $labelCount = count($parent);
    $numbers = array_fill(0, $labelCount, 0);
    $regions = 0;
    for ($label = 1; $label < $labelCount; $label++) {
        $root = find($parent, $label);
        if ($root === $label) {
            $regions++;
            $numbers[$label] = $regions;
        } else {
            $numbers[$label] = $numbers[$root];
        }
    }

    $regionsLen = $regions + 1;
    $sizes = array_fill(0, $regionsLen, 0);
    $firsts = array_fill(0, $regionsLen, 0);
    $colors = array_fill(0, $regionsLen, 0);
    for ($i = 0; $i < $n; $i++) {
        $label = $numbers[$labels[$i]];
        $labels[$i] = $label;
        if ($label === 0) {
            continue;
        }
        if ($sizes[$label] === 0) {
            $firsts[$label] = $i;
            $colors[$label] = $pixels[$i];
        }
        $sizes[$label]++;
    }

    $best = [];
    for ($region = 1; $region < $regionsLen; $region++) {
        $size = $sizes[$region];
        $at = count($best);
        while ($at > 0 && $sizes[$best[$at - 1]] < $size) {
            $at--;
        }
        if ($at < $count) {
            array_splice($best, $at, 0, [$region]);
            if (count($best) > $count) {
                array_pop($best);
            }
        }
    }

    $slots = array_fill(0, $regionsLen, 0);
    foreach ($best as $slot => $region) {
        $slots[$region] = $slot + 1;
    }
    $tallies = array_fill(0, count($best), []);
    for ($i = 0; $i < $n; $i++) {
        $slot = $slots[$labels[$i]];
        if ($slot !== 0) {
            $tallies[$slot - 1][$owners[$i]] = ($tallies[$slot - 1][$owners[$i]] ?? 0) + 1;
        }
    }

    $top = [];
    foreach ($best as $slot => $region) {
        $owner = [0, 0];
        foreach ($tallies[$slot] as $who => $pixels) {
            if ($pixels > $owner[1] || ($pixels === $owner[1] && $who < $owner[0])) {
                $owner = [$who, $pixels];
            }
        }
        $top[] = ['label' => $region, 'color' => $colors[$region], 'size' => $sizes[$region], 'first' => $firsts[$region], 'owner' => $owner[0]];
    }

    return ['labels' => $labels, 'regions' => $regions, 'top' => $top];
}

/** The root of a label's region, halving the path to it on the way. */
function find(array &$parent, int $label): int
{
    while ($parent[$label] !== $label) {
        $parent[$label] = $parent[$parent[$label]];
        $label = $parent[$label];
    }
    return $label;
}

function checksum(array $labels): int
{
    $hash = 0;
    foreach ($labels as $label) {
        $hash = ($hash * 31 + $label) % 1_000_000_007;
    }
    return $hash;
}

/** The canvas the Rust bench paints, from the same seed. */
function sample(int $width, int $strokes, int $painters, int $seed): array
{
    $next = function () use (&$seed): int {
        // Rust's u32 drops what shifts past 32 bits, so mask what PHP keeps.
        $seed ^= ($seed << 13) & 0xFFFFFFFF;
        $seed ^= $seed >> 17;
        $seed ^= ($seed << 5) & 0xFFFFFFFF;
        return $seed;
    };
    $pixels = array_fill(0, $width * $width, 0);
    $owners = array_fill(0, $width * $width, 0);
    for ($s = 0; $s < $strokes; $s++) {
        $x = $next() % $width;
        $y = $next() % $width;
        $brush = 1 + $next() % 16;
        $color = $next() % 16;
        $owner = 1 + $next() % $painters;
        for ($row = $y; $row < min($y + $brush, $width); $row++) {
            for ($col = $x; $col < min($x + $brush, $width); $col++) {
                $pixels[$row * $width + $col] = $color;
                $owners[$row * $width + $col] = $owner;
            }
        }
    }
    return [$pixels, $owners];
}

[$pixels, $owners] = sample(WIDTH, 60_000, 300, 2026);
$found = territories($pixels, $owners, WIDTH, 10);
$times = [];
for ($run = 0; $run < RUNS; $run++) {
    $started = hrtime(true);
    $found = territories($pixels, $owners, WIDTH, 10);
    $times[] = (hrtime(true) - $started) / 1e6;
}
sort($times);

printf("pixels  %d\n", count($pixels));
printf("regions %d\n", $found['regions']);
printf("hash    %d\n", checksum($found['labels']));
foreach (array_slice($found['top'], 0, 3) as $territory) {
    printf("top     colour %2d  size %6d  first %7d  owner %d\n", $territory['color'], $territory['size'], $territory['first'], $territory['owner']);
}
printf("median  %.2f ms over %d runs (fastest %.2f ms)\n", $times[intdiv(RUNS, 2)], RUNS, $times[0]);
