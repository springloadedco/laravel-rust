//! A shared pixel canvas, at /canvas.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use laravel::head::{self, Head, ImageType, OgImage};
use laravel::http::sse::{Event, EventStream};
use laravel::http::{Json, Request};
use laravel::inertia::{self, Page, props};
use laravel::OrAbort as _;
use laravel::rate_limit::{self, Limit};
use serde::Deserialize as _;
use serde_json::json;
use tokio::sync::broadcast;

/// The canvas is SIZE × SIZE pixels, each one hex digit indexing into the 16-color palette.
const SIZE: usize = 128;

/// Palette index of Laravel red, #FF2D20.
const LARAVEL_RED: u8 = 8;

/// The largest brush, in pixels across.
const MAX_BRUSH: u8 = 8;

/// The longest name on the roster, in characters.
pub(crate) const MAX_NAME: usize = 20;

/// How many painters the all-time leaderboard shows.
const LEADERS: usize = 10;

/// What every open event stream hears about.
#[derive(Clone)]
enum Update {
    /// A `brush` × `brush` square of `color` whose top-left corner is at x, y.
    Stroke { x: u16, y: u16, color: u8, brush: u8 },
    /// The canvas went back to the logo after a vote.
    Reset,
}

/// One open event stream: a person, named once they join, and whether they vote to reset.
#[derive(Default)]
struct Seat {
    name: Option<String>,
    votes_to_reset: bool,
}

/// Everything someone has painted, under the name they last painted with.
struct Painter {
    name: String,
    pixels: u64,
}

struct Canvas {
    pixels: Mutex<Vec<u8>>,
    updates: broadcast::Sender<Update>,
    /// Every open event stream, by the secret token it was given when it connected.
    seats: Mutex<HashMap<String, Seat>>,
    /// How many pixels each name has placed since the last reset.
    painted: Mutex<HashMap<String, u64>>,
    /// Every painter's pixels since the totals began, by the account their page's key names, as
    /// Crab Tag keeps its points. Resets don't touch it, and deploys don't either (snapshot.rs).
    painters: Mutex<HashMap<String, Painter>>,
    pixels_placed: AtomicU64,
    resets: AtomicU64,
    requests: AtomicU64,
    started: Instant,
}

static CANVAS: LazyLock<Canvas> = LazyLock::new(|| Canvas {
    pixels: Mutex::new(logo()),
    updates: broadcast::channel(4096).0,
    seats: Mutex::new(HashMap::new()),
    painted: Mutex::new(HashMap::new()),
    painters: Mutex::new(HashMap::new()),
    pixels_placed: AtomicU64::new(0),
    resets: AtomicU64::new(0),
    requests: AtomicU64::new(0),
    started: Instant::now(),
});

/// A fresh canvas: black, with the Laravel logo, drawn as `#`s in resources/logo.txt, in the middle.
pub(crate) fn logo() -> Vec<u8> {
    let mut pixels = vec![0; SIZE * SIZE];
    let rows: Vec<&str> = include_str!("../resources/logo.txt").lines().collect();
    let (top, left) = ((SIZE - rows.len()) / 2, (SIZE - rows[0].len()) / 2);

    for (y, row) in rows.iter().enumerate() {
        for (x, cell) in row.bytes().enumerate() {
            if cell == b'#' {
                pixels[(top + y) * SIZE + left + x] = LARAVEL_RED;
            }
        }
    }

    pixels
}

fn hex(pixels: &[u8]) -> String {
    pixels.iter().map(|&c| char::from_digit(c.into(), 16).unwrap()).collect()
}

/// How many copies of the canvas are open, and how many pixels have been placed, for the gallery.
pub fn glance() -> serde_json::Value {
    json!({
        "viewers": CANVAS.seats.lock().unwrap().len(),
        "pixelsPlaced": CANVAS.pixels_placed.load(Ordering::Relaxed),
    })
}

/// The pixels placed, resets, requests and everyone's pixels, as accounts, names and pixels,
/// which outlast this process. The canvas doesn't.
pub fn kept() -> serde_json::Value {
    let painters: Vec<_> = CANVAS
        .painters
        .lock()
        .unwrap()
        .iter()
        .map(|(account, painter)| json!([account, painter.name, painter.pixels]))
        .collect();

    json!({
        "pixelsPlaced": CANVAS.pixels_placed.load(Ordering::Relaxed),
        "resets": CANVAS.resets.load(Ordering::Relaxed),
        "requests": CANVAS.requests.load(Ordering::Relaxed),
        "painters": painters,
    })
}

/// Adds what was kept to what this process has counted since it booted. A painter who has
/// painted since keeps the name they painted with.
pub fn restore(kept: &serde_json::Value) {
    let add = |counter: &AtomicU64, key: &str| counter.fetch_add(kept[key].as_u64().unwrap_or(0), Ordering::Relaxed);
    add(&CANVAS.pixels_placed, "pixelsPlaced");
    add(&CANVAS.resets, "resets");
    add(&CANVAS.requests, "requests");

    let earlier = Vec::<(String, String, u64)>::deserialize(&kept["painters"]).unwrap_or_default();
    let mut painters = CANVAS.painters.lock().unwrap();
    for (account, name, pixels) in earlier {
        painters.entry(account).or_insert(Painter { name, pixels: 0 }).pixels += pixels;
    }
}

/// The painters with the most pixels of all time, as names and pixels.
fn leaders() -> Vec<serde_json::Value> {
    let painters = CANVAS.painters.lock().unwrap();
    let mut leaders: Vec<(&str, u64)> = painters.values().map(|painter| (painter.name.as_str(), painter.pixels)).collect();
    leaders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    leaders.into_iter().take(LEADERS).map(|(name, pixels)| json!([name, pixels])).collect()
}

/// Resident memory of this process in bytes, from /proc on Linux.
pub(crate) fn memory() -> u64 {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|statm| statm.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map_or(0, |pages| pages * 4096)
}

/// A name as the roster shows it: trimmed, without control characters, and at most MAX_NAME
/// characters. A blank name is no name.
pub(crate) fn clean_name(name: &str) -> Option<String> {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
    let name = name.trim().to_owned();
    (!name.is_empty()).then_some(name)
}

/// How many named people are here, how many vote to reset, and how many yes votes a reset needs:
/// two thirds of the named people here, so someone alone can reset it.
fn tally(seats: &HashMap<String, Seat>) -> (usize, usize, usize) {
    let named = seats.values().filter(|seat| seat.name.is_some()).count();
    let yes = seats.values().filter(|seat| seat.name.is_some() && seat.votes_to_reset).count();
    let needed = (named * 2).div_ceil(3).max(1);

    (named, yes, needed)
}

fn stats() -> serde_json::Value {
    let seats = CANVAS.seats.lock().unwrap();
    let painted = CANVAS.painted.lock().unwrap();

    // One roster entry per name, even with the page open in several tabs, most pixels first...
    let mut people: HashMap<&str, bool> = HashMap::new();
    for seat in seats.values() {
        if let Some(name) = &seat.name {
            *people.entry(name).or_default() |= seat.votes_to_reset;
        }
    }
    let mut people: Vec<_> = people
        .into_iter()
        .map(|(name, voted)| (name, painted.get(name).copied().unwrap_or(0), voted))
        .collect();
    people.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let people: Vec<_> = people
        .into_iter()
        .take(100)
        .map(|(name, pixels, voted)| json!({ "name": name, "pixels": pixels, "votedToReset": voted }))
        .collect();

    let (named, yes, needed) = tally(&seats);

    json!({
        "people": people,
        "leaders": leaders(),
        "watching": seats.len() - named,
        "viewers": seats.len(),
        "resetVotes": yes,
        "resetVotesNeeded": needed,
        "resets": CANVAS.resets.load(Ordering::Relaxed),
        "pixelsPlaced": CANVAS.pixels_placed.load(Ordering::Relaxed),
        "requests": CANVAS.requests.load(Ordering::Relaxed),
        "memory": memory(),
        "uptime": CANVAS.started.elapsed().as_secs(),
    })
}

pub async fn show() -> Page {
    let started = Instant::now();
    head::merge(
        Head::new()
            .exact_title("Pixel canvas · Laravel Rust")
            .og_title("Pixel canvas: paint together, live")
            .description("One canvas everyone paints on at once. Every viewer holds one open request, so strokes arrive the moment they're painted.")
            .canonical()
            .meta("og:url", laravel::url::to("/canvas"))
            .og_image(OgImage::new("/pixel-canvas.png?v=3").mime(ImageType::Png).size(2400, 1260).alt("A pixel crab, elephant, sun and hearts painted around the Laravel logo")),
    );
    CANVAS.requests.fetch_add(1, Ordering::Relaxed);
    let pixels = hex(&CANVAS.pixels.lock().unwrap());

    inertia::render(
        "Canvas",
        props! {
            "size" => SIZE,
            "maxName" => MAX_NAME,
            "pixels" => pixels,
            "stats" => stats(),
            "renderMicros" => started.elapsed().as_micros() as u64,
        },
    )
}

#[laravel::input]
struct Stroke {
    x: u16,
    y: u16,
    color: u8,
    brush: Option<u8>,
    name: String,
    /// The page's Crab Tag key, which says whose pixels these are.
    key: Option<String>,
}

pub async fn stroke(request: Request) -> laravel::Result<Json<serde_json::Value>> {
    CANVAS.requests.fetch_add(1, Ordering::Relaxed);
    rate_limit::attempt(&format!("strokes:{}", request.ip()), Limit::per_second(60)).await??;

    let Stroke { x, y, color, brush, name, key } = request.parse()?;
    let brush = brush.unwrap_or(1);
    let name = clean_name(&name).or_abort(422)?;
    laravel::abort_if(usize::from(x) >= SIZE || usize::from(y) >= SIZE || color > 15, 422)?;
    laravel::abort_unless((1..=MAX_BRUSH).contains(&brush), 422)?;

    // The square stops at the canvas's right and bottom edges...
    let (left, top) = (usize::from(x), usize::from(y));
    let (right, bottom) = ((left + usize::from(brush)).min(SIZE), (top + usize::from(brush)).min(SIZE));
    {
        let mut pixels = CANVAS.pixels.lock().unwrap();
        for row in top..bottom {
            pixels[row * SIZE + left..row * SIZE + right].fill(color);
        }
    }

    let area = ((right - left) * (bottom - top)) as u64;
    CANVAS.pixels_placed.fetch_add(area, Ordering::Relaxed);
    // A page from before keys counts for its name, which no key can look like...
    let account = key.filter(|key| crate::game::usable_key(key)).unwrap_or_else(|| format!("name:{name}"));
    let mut painters = CANVAS.painters.lock().unwrap();
    let painter = painters.entry(account).or_insert_with(|| Painter { name: name.clone(), pixels: 0 });
    painter.name.clone_from(&name);
    painter.pixels += area;
    drop(painters);
    *CANVAS.painted.lock().unwrap().entry(name).or_default() += area;
    let _ = CANVAS.updates.send(Update::Stroke { x, y, color, brush });

    Ok(Json(json!({ "ok": true })))
}

#[laravel::input]
struct Vote {
    token: String,
    reset: bool,
}

/// Records a named viewer's vote, and resets the canvas once enough of the people here agree.
pub async fn vote(request: Request) -> laravel::Result<Json<serde_json::Value>> {
    CANVAS.requests.fetch_add(1, Ordering::Relaxed);
    let Vote { token, reset } = request.parse()?;

    let mut seats = CANVAS.seats.lock().unwrap();
    let seat = seats.get_mut(&token).or_abort(404)?;
    laravel::abort_if(seat.name.is_none(), 422)?;
    seat.votes_to_reset = reset;

    let (_, yes, needed) = tally(&seats);
    let resetting = yes >= needed;
    if resetting {
        for seat in seats.values_mut() {
            seat.votes_to_reset = false;
        }
        *CANVAS.pixels.lock().unwrap() = logo();
        CANVAS.painted.lock().unwrap().clear();
        CANVAS.resets.fetch_add(1, Ordering::Relaxed);
        let _ = CANVAS.updates.send(Update::Reset);
    }

    Ok(Json(json!({ "reset": resetting })))
}

/// A seat that stays taken for as long as its event stream stays open.
struct Viewer(String);

impl Viewer {
    fn join(name: Option<String>) -> Self {
        let token = laravel::str::random(32);
        CANVAS.seats.lock().unwrap().insert(token.clone(), Seat { name, votes_to_reset: false });
        Viewer(token)
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        CANVAS.seats.lock().unwrap().remove(&self.0);
    }
}

#[laravel::query]
struct Joining {
    name: Option<String>,
}

pub async fn events(request: Request) -> laravel::Result<EventStream> {
    CANVAS.requests.fetch_add(1, Ordering::Relaxed);
    let name = request.query::<Joining>().await?.name.as_deref().and_then(clean_name);

    Ok(EventStream::channel(async move |sse| {
        let viewer = Viewer::join(name);
        let mut updates = CANVAS.updates.subscribe();
        let mut ticker = tokio::time::interval(Duration::from_secs(1));

        // The token lets this viewer, and only this viewer, vote with this seat...
        sse.send(Event::new("seat", viewer.0.clone())).await?;

        loop {
            tokio::select! {
                update = updates.recv() => match update {
                    Ok(Update::Stroke { x, y, color, brush }) => {
                        sse.send(Event::new("stroke", format!("{x},{y},{color},{brush}"))).await?;
                    }
                    // A reset, or a client too slow to keep up, gets the whole canvas again...
                    Ok(Update::Reset) | Err(broadcast::error::RecvError::Lagged(_)) => {
                        let pixels = hex(&CANVAS.pixels.lock().unwrap());
                        sse.send(Event::new("canvas", pixels)).await?;
                    }
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                },
                _ = ticker.tick() => sse.send(Event::new("stats", Json(stats()))).await?,
            }
        }
    })
    .without_end_event())
}
