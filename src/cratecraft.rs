//! Cratecraft, at /cratecraft. One world of blocks that everyone builds in, with sand and water
//! that fall and flow through what they build.
//!
//! One task steps the world 30 times a second with the rules in the `craft-sim` crate. A page gets
//! the whole world once, on a request that stays open, and after that only the edits people made
//! and the ticks they landed on. It steps its own copy with the same rules, built as WebAssembly,
//! and checks once a second that the two still match.
//!
//! Every edit goes in a log of who made it, by a hash of their address, so that a person's edits
//! can be rolled back. The world and the log are kept in the bucket with the site's totals
//! (snapshot.rs), so they outlast a deploy.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use craft_sim::{CELLS, DEPTH, EMPTY, Edit, FORCE, HEIGHT, MAX_LOOSE, SAND, TICKS_PER_BEAT, TICKS_PER_SECOND, WATER, WIDTH, World};
use laravel::head::{self, Head, ImageType, OgImage};
use laravel::http::sse::{Event, EventStream};
use laravel::http::{Json, NoContent, Request};
use laravel::inertia::{self, Page, props};
use laravel::rate_limit::{self, Limit};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::time::MissedTickBehavior;

/// A page checks its world against this one every this many ticks.
const TICKS_PER_CHECK: u32 = TICKS_PER_SECOND;
/// How many cells one request may change.
const MAX_EDITS: usize = 16;
/// How many edits may wait for the next beat. More than that are dropped.
const MAX_WAITING: usize = 1024;
/// How many cells one address may change in a second, and at once: about a block every tenth of a
/// second while a finger is held down, so a few people can't fill the world.
const EDITS_PER_SECOND: f64 = 10.0;
const EDITS_AT_ONCE: f64 = 30.0;
/// How many edits the log keeps, newest last.
const MAX_LOG: usize = 20_000;
/// Whose edits the server's rollbacks are, in the log.
const SERVER: u32 = 0;
/// How long a step takes with a crowd of 20 pouring and building, in microseconds, in Rust and in
/// the same rules written in PHP (craft/bench/craft.php), with PHP 8.4's JIT on and off. Medians
/// of `taskset -c 0 cargo run -p craft-sim --release --example compare` and the PHP script, on one
/// core of the same machine. The two end on the same hash.
const RUST_STEP_MICROS: u64 = 1_330;
const PHP_STEP_MICROS: u64 = 10_730;
const PHP_NO_JIT_STEP_MICROS: u64 = 38_580;

/// One edit in the log: when, who, where, and what the cell held before and after.
#[derive(Clone, Copy)]
struct Entry {
    at: u64,
    who: u32,
    edit: Edit,
    before: u8,
}

struct Craft {
    world: Mutex<World>,
    /// What people changed since the last beat, and who.
    waiting: Mutex<Vec<(Edit, u32)>>,
    /// Each beat as the text every page is sent.
    beats: broadcast::Sender<Arc<str>>,
    here: AtomicU64,
    /// How many cells people have changed, in all.
    edits: AtomicU64,
    log: Mutex<VecDeque<Entry>>,
    /// For each address that edited lately, how many edits it may still make, and when.
    budgets: Mutex<HashMap<IpAddr, (f64, Instant)>>,
    /// Counts up when the world or the log changes, so the bucket gets them only when they did.
    changes: AtomicU64,
    saved: AtomicU64,
}

static CRAFT: LazyLock<Craft> = LazyLock::new(|| {
    tokio::spawn(run());

    Craft {
        world: Mutex::new(World::new()),
        waiting: Mutex::new(Vec::new()),
        beats: broadcast::channel(256).0,
        here: AtomicU64::new(0),
        edits: AtomicU64::new(0),
        log: Mutex::new(VecDeque::new()),
        budgets: Mutex::new(HashMap::new()),
        changes: AtomicU64::new(0),
        saved: AtomicU64::new(0),
    }
});

/// Start stepping the world. It steps whether anyone is looking or not: a quiet world costs little.
pub fn begin() {
    LazyLock::force(&CRAFT);
}

/// Step the world, and on every beat make the edits people sent and tell every page.
async fn run() {
    let mut every_tick = tokio::time::interval(Duration::from_micros(1_000_000 / u64::from(TICKS_PER_SECOND)));
    every_tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut slowest = Duration::ZERO;

    loop {
        every_tick.tick().await;

        let started = Instant::now();
        let mut world = CRAFT.world.lock().unwrap();

        if world.tick % TICKS_PER_BEAT == 0 {
            let waiting = std::mem::take(&mut *CRAFT.waiting.lock().unwrap());
            let mut beat = json!({ "tick": world.tick });

            // The hash is of the world before this beat's edits, which is where a page checks its own...
            if world.tick % TICKS_PER_CHECK == 0 {
                beat["hash"] = world.hash().into();
                beat["here"] = CRAFT.here.load(Ordering::Relaxed).into();
                beat["stepMicros"] = (slowest.as_micros() as u64).into();
                beat["awake"] = world.awake().into();
                beat["loose"] = world.loose().into();
                beat["total"] = CRAFT.edits.load(Ordering::Relaxed).into();
                slowest = Duration::ZERO;
            }

            // Only edits that changed something go out: on the same world, the others change nothing there either...
            let now = unix_seconds();
            let mut made = Vec::new();
            let mut log = CRAFT.log.lock().unwrap();
            for (edit, who) in waiting {
                if let Some(before) = world.edit(&edit) {
                    let Edit { kind, x, y, z } = edit;
                    made.extend([kind, x as u8, (x >> 8) as u8, y as u8, z as u8, (z >> 8) as u8]);
                    if who != SERVER {
                        CRAFT.edits.fetch_add(1, Ordering::Relaxed);
                    }
                    log.push_back(Entry { at: now, who, edit, before });
                }
            }
            if log.len() > MAX_LOG {
                let extra = log.len() - MAX_LOG;
                log.drain(..extra);
            }
            drop(log);

            // Six bytes an edit, in base64: its kind, x low and high, y, and z low and high...
            if !made.is_empty() {
                CRAFT.changes.fetch_add(1, Ordering::Relaxed);
                beat["edits"] = BASE64.encode(&made).into();
            }
            let _ = CRAFT.beats.send(beat.to_string().into());
        }

        world.step();
        drop(world);
        slowest = slowest.max(started.elapsed());
    }
}

fn unix_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}

/// Who an address is in the log: a hash of it with the app's key, so the log never holds the address.
fn who(ip: IpAddr) -> u32 {
    let key = laravel::config().app.key.clone().unwrap_or_default();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.bytes().chain(ip.to_string().into_bytes()) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
    }

    // Never the server's own...
    ((hash >> 32) as u32 ^ hash as u32).max(1)
}

/// How many people are here, and how many cells they've changed, for the gallery.
pub fn glance() -> Value {
    json!({ "here": CRAFT.here.load(Ordering::Relaxed), "edits": CRAFT.edits.load(Ordering::Relaxed) })
}

/// The cells changed, which outlast this process. The world and its log are kept on their own.
pub fn kept() -> Value {
    json!({ "edits": CRAFT.edits.load(Ordering::Relaxed) })
}

/// Take back what the bucket kept: the count, and the world and its log when there are some.
pub fn restore(kept: &Value, world: Option<Vec<u8>>, log: Option<Vec<u8>>) {
    CRAFT.edits.fetch_add(kept["edits"].as_u64().unwrap_or(0), Ordering::Relaxed);

    if let Some(log) = log.and_then(|log| serde_json::from_slice::<Vec<[u64; 7]>>(&log).ok()) {
        let mut kept: VecDeque<Entry> = log
            .into_iter()
            .map(|[at, who, kind, x, y, z, before]| Entry {
                at,
                who: who as u32,
                edit: Edit { kind: kind as u8, x: x as u16, y: y as u16, z: z as u16 },
                before: before as u8,
            })
            .collect();
        let mut current = CRAFT.log.lock().unwrap();
        kept.extend(current.drain(..));
        *current = kept;
    }

    // Pages that loaded the new world find their hash no longer matches, and load the kept one...
    if let Some(bytes) = world {
        replace(&bytes);
    }
}

/// Put a world in place of the one being stepped, from its bytes, carrying on from the same tick.
fn replace(bytes: &[u8]) {
    let mut world = CRAFT.world.lock().unwrap();
    if let Some(replaced) = World::decode(world.tick, bytes) {
        *world = replaced;
        CRAFT.changes.fetch_add(1, Ordering::Relaxed);
    }
}

/// The world and its log as bytes for the bucket, when they changed since they were last saved,
/// with a number to hand [`saved`] once they are.
pub fn unsaved() -> Option<(u64, Vec<u8>, Vec<u8>)> {
    let changes = CRAFT.changes.load(Ordering::Relaxed);
    if changes == CRAFT.saved.load(Ordering::Relaxed) {
        return None;
    }

    let world = CRAFT.world.lock().unwrap().encode();
    let log: Vec<[u64; 7]> = CRAFT
        .log
        .lock()
        .unwrap()
        .iter()
        .map(|entry| {
            let Edit { kind, x, y, z } = entry.edit;
            [entry.at, u64::from(entry.who), u64::from(kind), u64::from(x), u64::from(y), u64::from(z), u64::from(entry.before)]
        })
        .collect();

    Some((changes, world, serde_json::to_vec(&log).unwrap_or_default()))
}

pub fn saved(changes: u64) {
    CRAFT.saved.store(changes, Ordering::Relaxed);
}

pub async fn show() -> Page {
    head::merge(
        Head::new()
            .exact_title("Cratecraft · Laravel Rust")
            .og_title("Cratecraft: build in one world, together")
            .description("Build with blocks in one shared world, and pour sand and water through it. The server and your browser step all million cells with the same Rust, 30 times a second.")
            .canonical()
            .meta("og:url", laravel::url::to("/cratecraft"))
            .og_image(OgImage::new("/cratecraft.png?v=1").mime(ImageType::Png).size(2400, 1260).alt("Cratecraft: a world of flat blocks in Springloaded's colours, with sand and water spilling around the Laravel logo")),
    );

    inertia::render(
        "Cratecraft",
        props! {
            "width" => WIDTH,
            "height" => HEIGHT,
            "depth" => DEPTH,
            "cells" => CELLS,
            "maxLoose" => MAX_LOOSE,
            "ticksPerSecond" => TICKS_PER_SECOND,
            "rustStepMicros" => RUST_STEP_MICROS,
            "phpStepMicros" => PHP_STEP_MICROS,
            "phpNoJitStepMicros" => PHP_NO_JIT_STEP_MICROS,
        },
    )
}

/// A copy of the page, which stops counting when its stream ends.
struct Visit;

impl Visit {
    fn begin() -> Self {
        CRAFT.here.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Visit {
    fn drop(&mut self) {
        CRAFT.here.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The world as it is now, and every beat after it. Both are taken while the world is locked, so
/// no beat falls between them.
fn join() -> (String, broadcast::Receiver<Arc<str>>) {
    let world = CRAFT.world.lock().unwrap();
    let beats = CRAFT.beats.subscribe();

    (json!({ "tick": world.tick, "cells": BASE64.encode(world.encode()) }).to_string(), beats)
}

pub async fn events() -> EventStream {
    EventStream::channel(async move |sse| {
        let _visit = Visit::begin();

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
struct Editing {
    /// Each edit as its kind, then x, y and z.
    edits: Vec<u16>,
}

/// Make edits on the next beat, as many as the address's budget covers.
pub async fn edit(request: Request) -> laravel::Result<NoContent> {
    rate_limit::attempt(&format!("cratecraft:{}", request.ip()), Limit::per_second(20)).await??;

    let Editing { edits } = request.parse()?;
    laravel::abort_unless(edits.len() % 4 == 0 && (1..=MAX_EDITS).contains(&(edits.len() / 4)), 422)?;
    let edits: Vec<Edit> = edits
        .chunks_exact(4)
        .map(|edit| Edit { kind: edit[0].min(255) as u8, x: edit[1], y: edit[2], z: edit[3] })
        .collect();
    laravel::abort_unless(edits.iter().all(Edit::is_allowed), 422)?;

    let affordable = afford(request.ip(), edits.len());
    let who = who(request.ip());
    let mut waiting = CRAFT.waiting.lock().unwrap();
    if waiting.len() + affordable <= MAX_WAITING {
        waiting.extend(edits.into_iter().take(affordable).map(|edit| (edit, who)));
    }

    Ok(NoContent)
}

/// How many of `wanted` edits an address's budget covers, which it spends.
fn afford(ip: IpAddr, wanted: usize) -> usize {
    let mut budgets = CRAFT.budgets.lock().unwrap();
    // An address that hasn't edited for a few seconds has its whole budget back, so it needn't be kept...
    if budgets.len() > 4096 {
        budgets.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(4));
    }

    let now = Instant::now();
    let (left, at) = budgets.entry(ip).or_insert((EDITS_AT_ONCE, now));
    *left = (*left + now.duration_since(*at).as_secs_f64() * EDITS_PER_SECOND).min(EDITS_AT_ONCE);
    *at = now;

    let affordable = (*left as usize).min(wanted);
    *left -= affordable as f64;

    affordable
}

/// Whether a request carries the moderator's token, `CRATECRAFT_TOKEN` in the environment, as a
/// bearer token. Without one set, nobody does.
fn is_moderator(request: &Request) -> bool {
    let Ok(token) = std::env::var("CRATECRAFT_TOKEN") else { return false };
    let given = request.header("authorization").and_then(|header| header.strip_prefix("Bearer "));

    token.len() >= 16 && given == Some(token.as_str())
}

#[laravel::query]
struct Looking {
    /// How far back to look, in minutes. An hour by default.
    minutes: Option<u64>,
}

/// For the moderator: who has edited lately, how much, when, and where.
pub async fn log(request: Request) -> laravel::Result<Json<Value>> {
    laravel::abort_unless(is_moderator(&request), 404)?;
    let since = unix_seconds().saturating_sub(request.query::<Looking>().await?.minutes.unwrap_or(60) * 60);

    let mut people: HashMap<u32, (u64, u64, u64, Edit)> = HashMap::new();
    for entry in CRAFT.log.lock().unwrap().iter().filter(|entry| entry.at >= since && entry.who != SERVER) {
        let person = people.entry(entry.who).or_insert((0, entry.at, entry.at, entry.edit));
        person.0 += 1;
        person.2 = entry.at;
        person.3 = entry.edit;
    }
    let mut people: Vec<_> = people.into_iter().collect();
    people.sort_by_key(|(_, (edits, ..))| std::cmp::Reverse(*edits));

    Ok(Json(json!({
        "people": people.iter().map(|(who, (edits, first, last, edit))| json!({
            "who": format!("{who:08x}"),
            "edits": edits,
            "first": first,
            "last": last,
            "lastAt": [edit.x, edit.y, edit.z],
        })).collect::<Vec<_>>(),
    })))
}

#[laravel::input]
struct Rollback {
    /// Whose edits to take back, as the log shows them.
    who: Option<String>,
    /// Take back every edit made since this Unix time.
    since: Option<u64>,
    /// Start the world afresh instead.
    reset: Option<bool>,
}

/// For the moderator: take back a person's edits, or everyone's since a time, newest first. A cell
/// goes back to what it held unless something else has changed it since. Sand and water people
/// poured have moved on, so they stay. Or start the world afresh.
pub async fn rollback(request: Request) -> laravel::Result<Json<Value>> {
    laravel::abort_unless(is_moderator(&request), 404)?;
    let Rollback { who, since, reset } = request.parse()?;

    if reset == Some(true) {
        replace(&World::new().encode());
        return Ok(Json(json!({ "reset": true })));
    }

    let who = who.and_then(|who| u32::from_str_radix(&who, 16).ok());
    laravel::abort_if(who.is_none() && since.is_none(), 422)?;

    // For each cell they touched, what it held before their first edit, and what their last put there...
    let mut touched: HashMap<(u16, u16, u16), (u8, u8)> = HashMap::new();
    for entry in CRAFT.log.lock().unwrap().iter() {
        if entry.who != SERVER && who.is_none_or(|who| entry.who == who) && since.is_none_or(|since| entry.at >= since) {
            let Edit { kind, x, y, z } = entry.edit;
            touched.entry((x, y, z)).or_insert((entry.before, kind)).1 = kind;
        }
    }

    let undo: Vec<Edit> = {
        let world = CRAFT.world.lock().unwrap();
        touched
            .into_iter()
            .filter(|&((x, y, z), (_, last))| {
                let there = world.at(usize::from(x), usize::from(y), usize::from(z));
                // Blocks and erasures stay where they were made, unless sand or water has since run into a hole...
                match last {
                    SAND | WATER => false,
                    EMPTY => matches!(there, EMPTY | SAND | WATER),
                    block => there == block,
                }
            })
            .map(|((x, y, z), (before, _))| Edit { kind: before | FORCE, x, y, z })
            .collect()
    };

    let taken = undo.len();
    CRAFT.waiting.lock().unwrap().extend(undo.into_iter().map(|edit| (edit, SERVER)));

    Ok(Json(json!({ "rolledBack": taken })))
}
