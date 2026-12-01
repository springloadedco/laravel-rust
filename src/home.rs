//! The gallery, at /. One card per exhibit, each with a number that is true right now.
//!
//! Every open copy of the page holds one request to /here that never finishes, with the
//! framework's event streams. One task reads the exhibits once a second, and every stream sends
//! what it read.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use laravel::head::{self, Head, ImageType, OgImage};
use laravel::http::sse::{Event, EventStream};
use laravel::inertia::{self, Page, props};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::{canvas, cloud, game, league, load, sand, servers};

static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);
/// How many copies of the gallery are open.
static HERE: AtomicU64 = AtomicU64::new(0);

/// The latest reading, as the text every stream sends.
static READINGS: LazyLock<watch::Receiver<Arc<str>>> = LazyLock::new(|| {
    let (latest, readings) = watch::channel(reading().to_string().into());

    tokio::spawn(async move {
        let second = Duration::from_secs(1);
        let mut every_second = tokio::time::interval_at(tokio::time::Instant::now() + second, second);

        loop {
            every_second.tick().await;
            if latest.send(reading().to_string().into()).is_err() {
                return;
            }
        }
    });

    readings
});

fn reading() -> Value {
    json!({
        "here": HERE.load(Ordering::Relaxed),
        "memory": canvas::memory(),
        "uptime": STARTED.elapsed().as_secs(),
        "servers": servers::glance(),
        "sand": sand::glance(),
        "tag": game::glance(),
        "league": league::glance(),
        "canvas": canvas::glance(),
        "deploy": cloud::deployment(),
        "compute": cloud::compute(),
        "load": load::glance(),
    })
}

/// Call when the application has booted, so the uptime counts from then.
pub fn begin() {
    LazyLock::force(&STARTED);
}

pub async fn show() -> Page {
    head::merge(
        Head::new()
            .exact_title("Laravel for Rust, live · Springloaded")
            .og_title("Laravel for Rust, live")
            .description("Five live exhibits of Laravel doing in Rust what it can't do in PHP: a server for every visit, a shared sand world, two multiplayer games and a pixel canvas. One small process runs them all.")
            .canonical()
            .meta("og:url", laravel::url::to("/"))
            .og_image(OgImage::new("/gallery.png?v=3").mime(ImageType::Png).size(2400, 1260).alt("Laravel for Rust, live: five exhibits by Springloaded, with Crab Tag, Crate League, Sand and the pixel canvas")),
    );

    inertia::render("Home", props! { "reading" => reading() })
}

/// One fewer copy of the gallery is open when its stream ends.
struct Visit;

impl Visit {
    fn begin() -> Self {
        HERE.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Visit {
    fn drop(&mut self) {
        HERE.fetch_sub(1, Ordering::Relaxed);
    }
}

pub async fn here() -> EventStream {
    EventStream::channel(async move |sse| {
        let _visit = Visit::begin();
        let mut readings = READINGS.clone();

        loop {
            let reading = readings.borrow_and_update().to_string();
            sse.send(Event::new("reading", reading)).await?;

            if readings.changed().await.is_err() {
                return Ok(());
            }
        }
    })
    .without_end_event()
}
