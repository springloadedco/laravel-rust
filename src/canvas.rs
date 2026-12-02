//! A shared pixel canvas, at /canvas, and its territories: once a second, while anyone has the
//! page open, every patch of touching pixels of one colour across the whole canvas, found by the
//! `territory` crate. `territory/bench/territory.php` is the same code in PHP, and the page's PHP
//! times come from running the two side by side.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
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
use tokio::time::MissedTickBehavior;

/// The canvas is SIZE × SIZE pixels, each an index into the 16-color palette.
const SIZE: usize = 1024;

/// Each `#` of resources/logo.txt is a square this many pixels across.
const LOGO_SCALE: usize = 8;

/// Palette index of Laravel red, #FF2D20.
const LARAVEL_RED: u8 = 8;

/// The largest brush, in pixels across.
const MAX_BRUSH: u8 = 16;

/// How far the brush may move between two points of a stroke, in pixels along each axis, and how
/// many points may follow the first. A page splits longer drags.
const MAX_REACH: u16 = 64;
const MAX_POINTS: usize = 32;

/// How many territories the page ranks and outlines.
const TERRITORIES: usize = 10;

/// How many times longer the same labelling took in PHP 8.4 than in Rust, on one core of the same
/// machine, with the JIT on and off: `cargo run -p territory --release --example bench` beside
/// `php territory/bench/territory.php`, as the README shows. Both found the same regions.
const PHP_JIT: f64 = 3.7;
const PHP_NO_JIT: f64 = 15.3;

/// The longest name on the roster, in characters.
pub(crate) const MAX_NAME: usize = 20;

/// How many painters the all-time leaderboard shows.
const LEADERS: usize = 10;

/// What every open event stream hears about.
#[derive(Clone)]
enum Update {
    /// A `brush` × `brush` square of `color` dragged through its top-left corner's `points`, as x
    /// then y for each.
    Stroke { points: Arc<[u16]>, color: u8, brush: u8 },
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

/// Every pixel's colour, and who painted it: the number `Ids` gives their account, or 0 for
/// nobody, as the logo is.
struct Board {
    pixels: Vec<u8>,
    owners: Vec<u32>,
}

impl Board {
    fn new() -> Self {
        Self { pixels: logo(), owners: vec![0; SIZE * SIZE] }
    }
}

/// A number for each account that has painted since this process booted, so a pixel can say whose
/// it is in four bytes. Number 0 is nobody.
struct Ids {
    numbers: HashMap<String, u32>,
    accounts: Vec<String>,
}

impl Ids {
    fn of(&mut self, account: &str) -> u32 {
        if let Some(&number) = self.numbers.get(account) {
            return number;
        }
        let number = self.accounts.len() as u32;
        self.accounts.push(account.to_owned());
        self.numbers.insert(account.to_owned(), number);
        number
    }
}

struct Canvas {
    board: Mutex<Board>,
    ids: Mutex<Ids>,
    /// The territories as the page reads them, from the last time they were found.
    territories: Mutex<serde_json::Value>,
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

static CANVAS: LazyLock<Canvas> = LazyLock::new(|| {
    laravel::task::spawn(survey());

    Canvas {
        board: Mutex::new(Board::new()),
        ids: Mutex::new(Ids { numbers: HashMap::new(), accounts: vec![String::new()] }),
        territories: Mutex::new(serde_json::Value::Null),
        updates: broadcast::channel(4096).0,
        seats: Mutex::new(HashMap::new()),
        painted: Mutex::new(HashMap::new()),
        painters: Mutex::new(HashMap::new()),
        pixels_placed: AtomicU64::new(0),
        resets: AtomicU64::new(0),
        requests: AtomicU64::new(0),
        started: Instant::now(),
    }
});

/// A fresh canvas: black, with the Laravel logo, drawn as `#`s in resources/logo.txt, in the middle.
pub(crate) fn logo() -> Vec<u8> {
    let mut pixels = vec![0; SIZE * SIZE];
    let rows: Vec<&str> = include_str!("../resources/logo.txt").lines().collect();
    let (top, left) = ((SIZE - rows.len() * LOGO_SCALE) / 2, (SIZE - rows[0].len() * LOGO_SCALE) / 2);

    for (y, row) in rows.iter().enumerate() {
        for (x, cell) in row.bytes().enumerate() {
            if cell == b'#' {
                for row in top + y * LOGO_SCALE..top + (y + 1) * LOGO_SCALE {
                    let left = left + x * LOGO_SCALE;
                    pixels[row * SIZE + left..row * SIZE + left + LOGO_SCALE].fill(LARAVEL_RED);
                }
            }
        }
    }

    pixels
}

/// The canvas as runs of one colour, row by row, separated by commas: each a digit and then how
/// many pixels it runs for. The digit, in base 32, is the colour, plus 16 where nobody painted it,
/// as in the logo, which is in no territory. A canvas that's mostly black is short.
fn runs(board: &Board) -> String {
    let digit = |i: usize| u32::from(board.pixels[i]) + if board.owners[i] == 0 && board.pixels[i] != 0 { 16 } else { 0 };
    let mut runs = String::new();
    let mut start = 0;
    for i in 1..=board.pixels.len() {
        if i == board.pixels.len() || digit(i) != digit(start) {
            if !runs.is_empty() {
                runs.push(',');
            }
            runs.push(char::from_digit(digit(start), 32).unwrap());
            runs.push_str(&(i - start).to_string());
            start = i;
        }
    }
    runs
}

/// The rows a `brush` covers as it's dragged in a straight line from one top-left corner to
/// another, stamped at every pixel along the way, as each row and its first and past-last column.
/// The page sweeps with the same arithmetic, so its copy of the canvas stays the server's.
fn sweep(from: (usize, usize), to: (usize, usize), brush: usize) -> Vec<(usize, usize, usize)> {
    let (dx, dy) = (to.0 as i32 - from.0 as i32, to.1 as i32 - from.1 as i32);
    let steps = dx.abs().max(dy.abs());
    let along = |d: i32, step: i32| if steps == 0 { 0 } else { (2 * d * step + steps).div_euclid(2 * steps) };

    let top = from.1.min(to.1);
    let bottom = (from.1.max(to.1) + brush).min(SIZE);
    let mut rows = vec![(usize::MAX, 0); bottom - top];
    for step in 0..=steps {
        let x = (from.0 as i32 + along(dx, step)) as usize;
        let y = (from.1 as i32 + along(dy, step)) as usize;
        for row in y..(y + brush).min(SIZE) {
            let span = &mut rows[row - top];
            span.0 = span.0.min(x);
            span.1 = span.1.max((x + brush).min(SIZE));
        }
    }

    rows.into_iter()
        .enumerate()
        .filter(|(_, (left, right))| left < right)
        .map(|(row, (left, right))| (top + row, left, right))
        .collect()
}

/// Finds the territories once a second while anyone has the page open, on the blocking pool so
/// the other exhibits' loops keep their beat, and keeps them as the page reads them.
async fn survey() {
    let mut every_second = tokio::time::interval(Duration::from_secs(1));
    every_second.set_missed_tick_behavior(MissedTickBehavior::Skip);

    loop {
        every_second.tick().await;
        if CANVAS.seats.lock().unwrap().is_empty() {
            continue;
        }

        let (pixels, owners) = {
            let board = CANVAS.board.lock().unwrap();
            (board.pixels.clone(), board.owners.clone())
        };
        let Ok((regions, top, took)) = laravel::task::spawn_blocking(move || {
            let started = Instant::now();
            let found = territory::territories(&pixels, &owners, SIZE, TERRITORIES);
            (found.regions, found.top, started.elapsed())
        })
        .await
        else {
            continue;
        };

        // Each territory's painter, under the name they last painted with...
        let accounts: Vec<String> = {
            let ids = CANVAS.ids.lock().unwrap();
            top.iter().map(|territory| ids.accounts.get(territory.owner as usize).cloned().unwrap_or_default()).collect()
        };
        let painters = CANVAS.painters.lock().unwrap();
        let top: Vec<_> = top
            .iter()
            .zip(&accounts)
            .map(|(territory, account)| {
                let name = painters.get(account).map_or("", |painter| painter.name.as_str());
                let first = territory.first as usize;
                json!([territory.color, territory.size, first % SIZE, first / SIZE, name])
            })
            .collect();
        drop(painters);

        *CANVAS.territories.lock().unwrap() = json!({
            "pixels": SIZE * SIZE,
            "regions": regions,
            "micros": took.as_micros() as u64,
            "top": top,
        });
    }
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
        "territories": CANVAS.territories.lock().unwrap().clone(),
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
            .description("One canvas of a million pixels everyone paints on at once. Every second the server maps every patch of one colour on it and ranks the biggest territories.")
            .canonical()
            .meta("og:url", laravel::url::to("/canvas"))
            .og_image(OgImage::new("/pixel-canvas.png?v=3").mime(ImageType::Png).size(2400, 1260).alt("A pixel crab, elephant, sun and hearts painted around the Laravel logo")),
    );
    CANVAS.requests.fetch_add(1, Ordering::Relaxed);
    let pixels = runs(&CANVAS.board.lock().unwrap());

    inertia::render(
        "Canvas",
        props! {
            "size" => SIZE,
            "maxName" => MAX_NAME,
            "maxBrush" => MAX_BRUSH,
            "maxReach" => MAX_REACH,
            "maxPoints" => MAX_POINTS,
            "php" => json!({ "jit": PHP_JIT, "noJit": PHP_NO_JIT }),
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
    /// Where the brush's top-left corner was dragged to from x, y, as x then y for each point.
    path: Option<Vec<u16>>,
    color: u8,
    brush: Option<u8>,
    name: String,
    /// The page's Crab Tag key, which says whose pixels these are.
    key: Option<String>,
}

pub async fn stroke(request: Request) -> laravel::Result<Json<serde_json::Value>> {
    CANVAS.requests.fetch_add(1, Ordering::Relaxed);
    rate_limit::attempt(&format!("strokes:{}", request.ip()), Limit::per_second(60)).await??;

    let Stroke { x, y, path, color, brush, name, key } = request.parse()?;
    let brush = brush.unwrap_or(1);
    let points: Vec<u16> = [x, y].into_iter().chain(path.unwrap_or_default()).collect();
    let name = clean_name(&name).or_abort(422)?;
    laravel::abort_if(points.len() % 2 != 0 || points.len() > 2 * (MAX_POINTS + 1), 422)?;
    laravel::abort_if(points.iter().any(|&at| usize::from(at) >= SIZE) || color > 15, 422)?;
    laravel::abort_unless((1..=MAX_BRUSH).contains(&brush), 422)?;
    let reaches = |step: &[u16]| step[0].abs_diff(step[2]) <= MAX_REACH && step[1].abs_diff(step[3]) <= MAX_REACH;
    laravel::abort_unless(points.windows(4).step_by(2).all(reaches), 422)?;

    // A page from before keys counts for its name, which no key can look like...
    let account = key.filter(|key| crate::game::usable_key(key)).unwrap_or_else(|| format!("name:{name}"));
    let owner = CANVAS.ids.lock().unwrap().of(&account);

    // The brush stops at the canvas's right and bottom edges, and a pixel it passes twice counts once...
    let corners: Vec<(usize, usize)> = points.chunks(2).map(|point| (point[0].into(), point[1].into())).collect();
    let mut rows: Vec<_> = if corners.len() == 1 {
        sweep(corners[0], corners[0], brush.into())
    } else {
        corners.windows(2).flat_map(|step| sweep(step[0], step[1], brush.into())).collect()
    };
    rows.sort_unstable();
    rows.dedup_by(|next, kept| {
        let joins = next.0 == kept.0 && next.1 <= kept.2;
        if joins {
            kept.2 = kept.2.max(next.2);
        }
        joins
    });
    {
        let mut board = CANVAS.board.lock().unwrap();
        for &(row, left, right) in &rows {
            board.pixels[row * SIZE + left..row * SIZE + right].fill(color);
            board.owners[row * SIZE + left..row * SIZE + right].fill(owner);
        }
    }

    let area = rows.iter().map(|(_, left, right)| (right - left) as u64).sum::<u64>();
    CANVAS.pixels_placed.fetch_add(area, Ordering::Relaxed);
    let mut painters = CANVAS.painters.lock().unwrap();
    let painter = painters.entry(account).or_insert_with(|| Painter { name: name.clone(), pixels: 0 });
    painter.name.clone_from(&name);
    painter.pixels += area;
    drop(painters);
    *CANVAS.painted.lock().unwrap().entry(name).or_default() += area;
    let _ = CANVAS.updates.send(Update::Stroke { points: points.into(), color, brush });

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
        *CANVAS.board.lock().unwrap() = Board::new();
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
                    Ok(Update::Stroke { points, color, brush }) => {
                        let points: Vec<String> = points.iter().map(u16::to_string).collect();
                        sse.send(Event::new("stroke", format!("{color},{brush},{}", points.join(",")))).await?;
                    }
                    // A reset, or a client too slow to keep up, gets the whole canvas again...
                    Ok(Update::Reset) | Err(broadcast::error::RecvError::Lagged(_)) => {
                        let pixels = runs(&CANVAS.board.lock().unwrap());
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
