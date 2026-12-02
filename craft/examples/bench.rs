//! How long a step takes at a few world sizes, while a crowd pours sand and water and builds.
//! Run it on one core, as the server has: `taskset -c 0 cargo run -p craft-sim --release --example bench`

use std::time::{Duration, Instant};

use craft_sim::{CHARCOAL, Edit, FORCE, SAND, TICKS_PER_BEAT, TICKS_PER_SECOND, WATER, World};

/// A crowd of PEOPLE, each placing EDITS_PER_SECOND cells, for SECONDS.
const PEOPLE: u32 = 20;
const EDITS_PER_SECOND: u32 = 12;
const SECONDS: u32 = 60;

fn main() {
    for (width, height, depth) in [(96, 48, 96), (128, 64, 128), (160, 64, 160), (192, 64, 192)] {
        let mut world = World::sized(width, height, depth);
        let mut seed = 1u32;
        let mut random = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };

        // Each person pours or builds around a spot of their own...
        let spots: Vec<(u32, u32)> = (0..PEOPLE).map(|_| (random() % width as u32, random() % depth as u32)).collect();
        let per_beat = PEOPLE * EDITS_PER_SECOND * TICKS_PER_BEAT / TICKS_PER_SECOND;
        let mut steps = Vec::new();

        for tick in 0..SECONDS * TICKS_PER_SECOND {
            if tick % TICKS_PER_BEAT == 0 {
                for _ in 0..per_beat {
                    let (sx, sz) = spots[random() as usize % spots.len()];
                    let kind = [SAND, WATER, WATER, CHARCOAL][random() as usize % 4];
                    let x = (sx + random() % 9).min(width as u32 - 1) as u16;
                    let z = (sz + random() % 9).min(depth as u32 - 1) as u16;
                    let y = if kind == CHARCOAL { 1 + random() % 6 } else { height as u32 / 2 + random() % 8 } as u16;
                    world.edit(&Edit { kind, x, y, z });
                }
            }
            let started = Instant::now();
            world.step();
            steps.push(started.elapsed());
        }

        let poured = summary(&mut steps);
        let mut quiet = Vec::new();
        for _ in 0..600 {
            let started = Instant::now();
            world.step();
            quiet.push(started.elapsed());
        }
        let settled = summary(&mut quiet);

        // A page that has just loaded the world visits every chunk...
        let bytes = world.encode();
        let started = Instant::now();
        let mut page = World::decode(world.tick, &bytes).unwrap();
        let decode = started.elapsed();
        let started = Instant::now();
        page.step();
        let first = started.elapsed();
        let started = Instant::now();
        let hash = world.hash();
        let hashing = started.elapsed();

        // A 24-cell cube of water let go at once: more than people can place, as a reset might.
        let mut flood = Vec::new();
        for y in 20..44.min(height) {
            for z in 0..24 {
                for x in 0..24 {
                    world.edit(&Edit { kind: WATER | FORCE, x: (width / 2 + x) as u16, y: y as u16, z: (depth / 2 + z) as u16 });
                }
            }
        }
        for _ in 0..300 {
            let started = Instant::now();
            world.step();
            flood.push(started.elapsed());
        }
        let flooding = summary(&mut flood);

        println!(
            "{width}×{height}×{depth} ({} cells): crowd {poured} · settled {settled} · flood {flooding} · page's first step {:.2} ms · decode {:.2} ms · hash {:.2} ms ({hash:x}) · world {} KB, {} loose",
            width * height * depth,
            ms(first),
            ms(decode),
            ms(hashing),
            bytes.len() / 1024,
            world.loose(),
        );
    }
}

fn summary(steps: &mut [Duration]) -> String {
    let mean = steps.iter().sum::<Duration>() / steps.len() as u32;
    steps.sort();
    let p99 = steps[steps.len() * 99 / 100];
    let max = steps[steps.len() - 1];

    format!("mean {:.2} ms, p99 {:.2}, max {:.2}", ms(mean), ms(p99), ms(max))
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}
