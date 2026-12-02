//! The Rust half of the comparison on /canvas: `cargo run -p territory --release --example bench`,
//! beside `php territory/bench/territory.php`. Both label the same painted canvas, and their region
//! counts and hashes must match, or the two have drifted apart.

use std::time::Instant;

use territory::{hash, sample, territories};

/// The canvas's size on /canvas.
const WIDTH: usize = 1024;
const RUNS: usize = 21;

fn main() {
    let (pixels, owners) = sample(WIDTH, 60_000, 300, 2026);
    let mut times = Vec::with_capacity(RUNS);
    let mut found = territories(&pixels, &owners, WIDTH, 10);
    for _ in 0..RUNS {
        let started = Instant::now();
        found = territories(&pixels, &owners, WIDTH, 10);
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);

    println!("pixels  {}", pixels.len());
    println!("regions {}", found.regions);
    println!("hash    {}", hash(&found.labels));
    for territory in &found.top[..3] {
        println!("top     colour {:>2}  size {:>6}  first {:>7}  owner {}", territory.color, territory.size, territory.first, territory.owner);
    }
    println!("median  {:.2} ms over {RUNS} runs (fastest {:.2} ms)", times[RUNS / 2], times[0]);
}
