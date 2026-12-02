//! Sand, at /sand. One world of falling sand that everyone pours into.
//!
//! One task steps the world 60 times a second with the rules in the `sand-sim` crate. A page gets
//! the whole world once, on a request that stays open, and after that only what people painted
//! and when. It steps its own copy with the same rules, built as WebAssembly, and checks once a
//! second that the two still match. When enough of the people here vote for it, gravity turns
//! over on the next beat, and the beat says so.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::OrAbort as _;
use laravel::head::{self, Head, ImageType, OgImage};
use laravel::http::sse::{Event, EventStream};
use laravel::http::{Json, NoContent, Request};
use laravel::inertia::{self, Page, props};
use laravel::rate_limit::{self, Limit};
use sand_sim::{HEIGHT, Stroke, TICKS_PER_BEAT, TICKS_PER_SECOND, WIDTH, World};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::time::MissedTickBehavior;

/// A page checks its world against this one every this many ticks.
const TICKS_PER_CHECK: u32 = TICKS_PER_SECOND;
/// How many cells one request's path may pass through.
const MAX_POINTS: usize = 64;
/// How many strokes may wait for the next beat. More than that are dropped.
const MAX_WAITING: usize = 2048;
/// How many cells the brushes of one address may cover in a second, and at once: a stroke across
/// half the world on the widest brush, or a finger held still on it for a second and a half. Past
/// this, the rest of a path is dropped until the brush has some back, so a few people pouring at
/// once can't bury the world.
const CELLS_PER_SECOND: f64 = 1500.0;

struct Sand {
    world: Mutex<World>,
    /// What people painted since the last beat.
    waiting: Mutex<Vec<Stroke>>,
    /// Each beat as the text every page is sent.
    beats: broadcast::Sender<Arc<str>>,
    /// How many copies of the page are open.
    here: AtomicU64,
    /// Every open copy of the page, by the secret token its stream gave it, and whether it votes to
    /// turn gravity over.
    seats: Mutex<HashMap<String, bool>>,
    /// Whether gravity turns over on the next beat, because enough people voted for it.
    turning: AtomicBool,
    strokes: AtomicU64,
    /// For each address that painted lately, how many cells it may still cover, and when.
    budgets: Mutex<HashMap<IpAddr, (f64, Instant)>>,
}

static SAND: LazyLock<Sand> = LazyLock::new(|| {
    tokio::spawn(run());

    Sand {
        world: Mutex::new(World::new()),
        waiting: Mutex::new(Vec::new()),
        beats: broadcast::channel(256).0,
        here: AtomicU64::new(0),
        seats: Mutex::new(HashMap::new()),
        turning: AtomicBool::new(false),
        strokes: AtomicU64::new(0),
        budgets: Mutex::new(HashMap::new()),
    }
});

/// Step the world, and on every beat paint what people sent and tell every page.
async fn run() {
    let mut every_tick = tokio::time::interval(Duration::from_micros(1_000_000 / u64::from(TICKS_PER_SECOND)));
    every_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut slowest = Duration::ZERO;

    loop {
        every_tick.tick().await;

        // The world waits while nobody is looking at it...
        if SAND.here.load(Ordering::Relaxed) == 0 {
            continue;
        }

        let started = Instant::now();
        let mut world = SAND.world.lock().unwrap();

        if world.tick % TICKS_PER_BEAT == 0 {
            let strokes = std::mem::take(&mut *SAND.waiting.lock().unwrap());
            let mut beat = json!({ "tick": world.tick, "strokes": strokes.iter().map(wire).collect::<Vec<_>>() });

            // The hash is of the world before this beat's strokes, which is where a page checks its own...
            if world.tick % TICKS_PER_CHECK == 0 {
                beat["hash"] = world.hash().into();
                beat["here"] = SAND.here.load(Ordering::Relaxed).into();
                beat["stepMicros"] = (slowest.as_micros() as u64).into();
                slowest = Duration::ZERO;
                let (votes, needed) = tally(&SAND.seats.lock().unwrap());
                beat["votes"] = votes.into();
                beat["votesNeeded"] = needed.into();
            }

            // A page turns gravity where the beat says, after its check and before the strokes...
            if SAND.turning.swap(false, Ordering::Relaxed) {
                world.turn();
                beat["turn"] = true.into();
            }

            for stroke in &strokes {
                world.paint(stroke);
            }
            let _ = SAND.beats.send(beat.to_string().into());
        }

        let down = world.gravity();
        world.step();
        // Votes are to turn gravity from the way it was, so they end when it turns...
        if world.gravity() != down {
            SAND.seats.lock().unwrap().values_mut().for_each(|vote| *vote = false);
        }
        drop(world);
        slowest = slowest.max(started.elapsed());
    }
}

/// A stroke as a page reads it.
fn wire(stroke: &Stroke) -> [u16; 6] {
    [u16::from(stroke.element), stroke.radius, stroke.from.0, stroke.from.1, stroke.to.0, stroke.to.1]
}

/// The world as it is now, and every beat after it. Both are taken while the world is locked, so
/// no beat falls between them.
fn join() -> (String, broadcast::Receiver<Arc<str>>) {
    let world = SAND.world.lock().unwrap();
    let beats = SAND.beats.subscribe();

    (json!({ "tick": world.tick, "cells": BASE64.encode(world.encode()) }).to_string(), beats)
}

/// How many people are here, and how many strokes they've painted, for the gallery.
pub fn glance() -> Value {
    json!({ "here": SAND.here.load(Ordering::Relaxed), "strokes": SAND.strokes.load(Ordering::Relaxed) })
}

/// The strokes poured, which outlast this process.
pub fn kept() -> Value {
    json!({ "strokes": SAND.strokes.load(Ordering::Relaxed) })
}

pub fn restore(kept: &Value) {
    SAND.strokes.fetch_add(kept["strokes"].as_u64().unwrap_or(0), Ordering::Relaxed);
}

pub async fn show() -> Page {
    head::merge(
        Head::new()
            .exact_title("Sand · Laravel Rust")
            .og_title("Sand: one world everyone pours into")
            .description("Pour sand, water and lava into one shared world. The server and your browser step it with the same Rust, 60 times a second.")
            .canonical()
            .meta("og:url", laravel::url::to("/sand"))
            .og_image(OgImage::new("/sand.png?v=3").mime(ImageType::Png).size(2400, 1260).alt("Streams of sand, water and lava spilling around the Laravel logo")),
    );

    inertia::render("Sand", props! { "width" => WIDTH, "height" => HEIGHT })
}

/// A copy of the page with a seat, which it gives up when its stream ends.
struct Visit(String);

impl Visit {
    fn begin() -> Self {
        SAND.here.fetch_add(1, Ordering::Relaxed);
        let token = laravel::str::random(32);
        SAND.seats.lock().unwrap().insert(token.clone(), false);
        Self(token)
    }
}

impl Drop for Visit {
    fn drop(&mut self) {
        SAND.here.fetch_sub(1, Ordering::Relaxed);
        SAND.seats.lock().unwrap().remove(&self.0);
    }
}

/// How many of the people here vote to turn gravity over, and how many votes turn it: two thirds.
fn tally(seats: &HashMap<String, bool>) -> (usize, usize) {
    let votes = seats.values().filter(|&&vote| vote).count();

    (votes, (seats.len() * 2).div_ceil(3).max(1))
}

pub async fn events() -> EventStream {
    EventStream::channel(async move |sse| {
        let visit = Visit::begin();
        // The token lets this page, and only this page, vote with its seat...
        sse.send(Event::new("seat", visit.0.clone())).await?;

        loop {
            let (world, mut beats) = join();
            sse.send(Event::new("world", world)).await?;

            loop {
                match beats.recv().await {
                    Ok(beat) => sse.send(Event::new("beat", &*beat)).await?,
                    // A page too slow to keep up gets the whole world again...
                    Err(broadcast::error::RecvError::Lagged(_)) => break,
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                }
            }
        }
    })
    .without_end_event()
}

#[laravel::input]
struct Painting {
    element: u8,
    radius: u16,
    /// The cells the brush passed through, as x then y for each.
    path: Vec<u16>,
}

/// Paint a path on the next beat. One cell is a dot, and more are a line through them.
pub async fn paint(request: Request) -> laravel::Result<NoContent> {
    rate_limit::attempt(&format!("sand:{}", request.ip()), Limit::per_second(60)).await??;

    let Painting { element, radius, path } = request.parse()?;
    laravel::abort_unless(path.len() >= 2 && path.len() % 2 == 0 && path.len() <= MAX_POINTS * 2, 422)?;

    let points: Vec<(u16, u16)> = path.chunks_exact(2).map(|point| (point[0], point[1])).collect();
    let strokes: Vec<Stroke> = match points.as_slice() {
        [dot] => vec![Stroke { element, radius, from: *dot, to: *dot }],
        line => line.windows(2).map(|ends| Stroke { element, radius, from: ends[0], to: ends[1] }).collect(),
    };
    laravel::abort_unless(strokes.iter().all(Stroke::is_allowed), 422)?;
    let strokes = afford(request.ip(), strokes);

    let mut waiting = SAND.waiting.lock().unwrap();
    if waiting.len() + strokes.len() <= MAX_WAITING {
        SAND.strokes.fetch_add(strokes.len() as u64, Ordering::Relaxed);
        waiting.extend(strokes);
    }

    Ok(NoContent)
}

/// The strokes from the start of a path that an address's budget covers, which it spends.
fn afford(ip: IpAddr, mut strokes: Vec<Stroke>) -> Vec<Stroke> {
    let mut budgets = SAND.budgets.lock().unwrap();
    // An address that hasn't painted for a second has its whole budget back, so it needn't be kept...
    if budgets.len() > 4096 {
        budgets.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(1));
    }

    let now = Instant::now();
    let (left, at) = budgets.entry(ip).or_insert((CELLS_PER_SECOND, now));
    *left = (*left + now.duration_since(*at).as_secs_f64() * CELLS_PER_SECOND).min(CELLS_PER_SECOND);
    *at = now;

    let mut fits = 0;
    for stroke in &strokes {
        let cost = area(stroke);
        if cost > *left {
            break;
        }
        *left -= cost;
        fits += 1;
    }
    strokes.truncate(fits);

    strokes
}

/// About how many cells a stroke covers: a square for a dot, and a band for a line, whose round
/// ends the next and last strokes of its path cover.
fn area(stroke: &Stroke) -> f64 {
    let across = f64::from(2 * stroke.radius + 1);
    let (dx, dy) = (stroke.from.0.abs_diff(stroke.to.0), stroke.from.1.abs_diff(stroke.to.1));

    across * if dx == 0 && dy == 0 { across } else { f64::from(dx.max(dy)) }
}

#[laravel::input]
struct Vote {
    token: String,
    turn: bool,
}

/// Records a page's vote, and turns gravity over on the next beat once enough of the people here agree.
pub async fn vote(request: Request) -> laravel::Result<Json<Value>> {
    rate_limit::attempt(&format!("sand-votes:{}", request.ip()), Limit::per_second(4)).await??;
    let Vote { token, turn } = request.parse()?;

    let mut seats = SAND.seats.lock().unwrap();
    *seats.get_mut(&token).or_abort(404)? = turn;

    let (votes, needed) = tally(&seats);
    let turning = votes >= needed;
    if turning {
        seats.values_mut().for_each(|vote| *vote = false);
        SAND.turning.store(true, Ordering::Relaxed);
    }

    Ok(Json(json!({ "votes": if turning { 0 } else { votes }, "votesNeeded": needed, "turning": turning })))
}
