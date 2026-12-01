use std::process::ExitCode;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use laravel::http::sse::{Event, EventStream};
use laravel::http::{Json, MiddlewareConfig, Request};
use laravel::inertia::{self, Page, Props, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::json;
use tokio::sync::broadcast;

/// The canvas is SIZE × SIZE pixels, each one hex digit indexing into the 16-color palette.
const SIZE: usize = 128;

/// One placed pixel, broadcast to every open event stream as "x,y,color".
type Placed = (u16, u16, u8);

struct Canvas {
    pixels: Mutex<Vec<u8>>,
    placed: broadcast::Sender<Placed>,
    viewers: AtomicUsize,
    pixels_placed: AtomicU64,
    requests: AtomicU64,
    started: Instant,
}

/// Palette index of Laravel red, #FF2D20.
const LARAVEL_RED: u8 = 8;

/// A fresh canvas: black, with the Laravel logo, drawn as `#`s in resources/logo.txt, in the middle.
fn logo() -> Vec<u8> {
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

static CANVAS: LazyLock<Canvas> = LazyLock::new(|| Canvas {
    pixels: Mutex::new(logo()),
    placed: broadcast::channel(4096).0,
    viewers: AtomicUsize::new(0),
    pixels_placed: AtomicU64::new(0),
    requests: AtomicU64::new(0),
    started: Instant::now(),
});

fn hex(pixels: &[u8]) -> String {
    pixels.iter().map(|&c| char::from_digit(c.into(), 16).unwrap()).collect()
}

/// Resident memory of this process in bytes, from /proc on Linux.
fn memory() -> u64 {
    std::fs::read_to_string("/proc/self/statm")
        .ok()
        .and_then(|statm| statm.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map_or(0, |pages| pages * 4096)
}

fn stats() -> serde_json::Value {
    json!({
        "viewers": CANVAS.viewers.load(Ordering::Relaxed),
        "pixelsPlaced": CANVAS.pixels_placed.load(Ordering::Relaxed),
        "requests": CANVAS.requests.load(Ordering::Relaxed),
        "memory": memory(),
        "uptime": CANVAS.started.elapsed().as_secs(),
    })
}

struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, _request: &Request) -> laravel::Result<Props> {
        Ok(props! { "appName" => laravel::config().app.name.clone() })
    }
}

async fn canvas() -> Page {
    let started = Instant::now();
    CANVAS.requests.fetch_add(1, Ordering::Relaxed);
    let pixels = hex(&CANVAS.pixels.lock().unwrap());

    inertia::render(
        "Canvas",
        props! {
            "size" => SIZE,
            "pixels" => pixels,
            "stats" => stats(),
            "renderMicros" => started.elapsed().as_micros() as u64,
        },
    )
}

#[laravel::input]
struct Pixel {
    x: u16,
    y: u16,
    color: u8,
}

async fn place(request: Request) -> laravel::Result<Json<serde_json::Value>> {
    CANVAS.requests.fetch_add(1, Ordering::Relaxed);
    rate_limit::attempt(&format!("pixels:{}", request.ip()), Limit::per_second(60)).await??;

    let Pixel { x, y, color } = request.parse()?;
    laravel::abort_if(usize::from(x) >= SIZE || usize::from(y) >= SIZE || color > 15, 422)?;

    CANVAS.pixels.lock().unwrap()[usize::from(y) * SIZE + usize::from(x)] = color;
    CANVAS.pixels_placed.fetch_add(1, Ordering::Relaxed);
    let _ = CANVAS.placed.send((x, y, color));

    Ok(Json(json!({ "ok": true })))
}

/// Counts a viewer for as long as their event stream stays open.
struct Viewer;

impl Viewer {
    fn join() -> Self {
        CANVAS.viewers.fetch_add(1, Ordering::Relaxed);
        Viewer
    }
}

impl Drop for Viewer {
    fn drop(&mut self) {
        CANVAS.viewers.fetch_sub(1, Ordering::Relaxed);
    }
}

async fn events() -> EventStream {
    CANVAS.requests.fetch_add(1, Ordering::Relaxed);

    EventStream::channel(async |sse| {
        let _viewer = Viewer::join();
        let mut placed = CANVAS.placed.subscribe();
        let mut ticker = tokio::time::interval(Duration::from_secs(1));

        loop {
            tokio::select! {
                pixel = placed.recv() => match pixel {
                    Ok((x, y, color)) => sse.send(Event::new("pixel", format!("{x},{y},{color}"))).await?,
                    // A client too slow to keep up gets the whole canvas again instead...
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let pixels = hex(&CANVAS.pixels.lock().unwrap());
                        sse.send(Event::new("canvas", pixels)).await?;
                    }
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                },
                _ = ticker.tick() => sse.send(Event::new("stats", Json(stats()))).await?,
            }
        }
    })
    .without_end_event()
}

fn web(route: &mut Router) {
    route.get("/", canvas);
    route.get("/events", events);
}

fn api(route: &mut Router) {
    route.post("/pixels", place);
}

fn middleware(middleware: &mut MiddlewareConfig) {
    middleware.web(|web| {
        web.append(inertia::middleware(HandleInertiaRequests));
    });
}

fn main() -> ExitCode {
    Application::configure()
        .with_routing(|routing, _| {
            routing.web(web).api(api);
        })
        .with_middleware(|config, _| middleware(config))
        .run()
}
