//! The scenario craft/bench/craft.php runs, in Rust: a crowd of 20 pouring and building for 20
//! seconds, then 10 seconds of the world settling. The two print the same hash, and their step
//! times are what /cratecraft compares. Run it on one core:
//! `taskset -c 0 cargo run -p craft-sim --release --example compare`

use std::time::{Duration, Instant};

use craft_sim::{CHARCOAL, Edit, SAND, WATER, World};

fn main() {
    let mut seed = 1u32;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };

    let (width, height, depth) = (128u32, 64u32, 128u32);
    let mut world = World::sized(width as usize, height as usize, depth as usize);
    let spots: Vec<(u32, u32)> = (0..20).map(|_| (random() % width, random() % depth)).collect();

    let mut crowd = Duration::ZERO;
    for tick in 0..600 {
        if tick % 2 == 0 {
            for _ in 0..16 {
                let (sx, sz) = spots[random() as usize % 20];
                let kind = [SAND, WATER, WATER, CHARCOAL][random() as usize % 4];
                let x = (sx + random() % 9).min(width - 1);
                let z = (sz + random() % 9).min(depth - 1);
                let y = if kind == CHARCOAL { 1 + random() % 6 } else { height / 2 + random() % 8 };
                world.edit(&Edit { kind, x: x as u16, y: y as u16, z: z as u16 });
            }
        }
        let started = Instant::now();
        world.step();
        crowd += started.elapsed();
    }

    let mut settled = Duration::ZERO;
    for _ in 0..300 {
        let started = Instant::now();
        world.step();
        settled += started.elapsed();
    }

    println!(
        "crowd {:.3} ms a step · settled {:.3} ms a step · {} loose · hash {:x}",
        crowd.as_secs_f64() * 1000.0 / 600.0,
        settled.as_secs_f64() * 1000.0 / 300.0,
        world.loose(),
        world.hash(),
    );
}
