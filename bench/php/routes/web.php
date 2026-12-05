<?php

// The PHP side of the Rust-vs-PHP benchmark: the same three routes as `bench/rust`.

use Illuminate\Support\Facades\Route;

/** Counts the primes below $n by trial division: the same loop as the Rust app's `/work`. */
function primes_below(int $n): int
{
    $count = 0;
    for ($i = 2; $i < $n; $i++) {
        $prime = true;
        for ($d = 2; $d * $d <= $i; $d++) {
            if ($i % $d === 0) {
                $prime = false;
                break;
            }
        }
        $count += (int) $prime;
    }

    return $count;
}

$read = fn (string $path) => is_readable($path) ? (int) trim(file_get_contents($path)) : null;

Route::get('/', fn () => ['framework' => 'php', 'hello' => 'world']);
Route::get('/work', fn () => ['framework' => 'php', 'primes' => primes_below(20_000)]);
Route::get('/memory', fn () => ['framework' => 'php', 'memory' => [
    'current' => $read('/sys/fs/cgroup/memory.current'),
    'peak' => $read('/sys/fs/cgroup/memory.peak'),
]]);
