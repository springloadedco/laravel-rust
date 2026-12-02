//! A server just for you, at /server.
//!
//! Every visit starts this same binary again as a new process, with the framework's `process`
//! module, on a spare loopback port. That new server boots the whole application, answers the one
//! request, and is stopped. Its page says what it measured about itself. What it couldn't see,
//! such as how long it took to appear and when it was gone, comes from the server that started it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::body::Body;
use axum::http::{HeaderName, StatusCode, header};
use laravel::head::{self, Head, ImageType, OgImage};
use laravel::http::sse::{Event, EventStream};
use laravel::http::{Json, Request, Response, client};
use laravel::inertia::{self, props};
use laravel::process::Process;
use laravel::rate_limit::{self, Limit};
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Semaphore, broadcast};

/// How many servers may be alive at once. Each holds about 20 MB, and a visit past the limit
/// waits its turn.
const SLOTS: usize = 6;
/// More ports than slots, so a port rests before the next server listens on it.
const PORTS: std::ops::Range<u16> = 41000..41032;
/// How long a visit waits for a slot, and how long a new server gets to answer.
const PATIENCE: Duration = Duration::from_secs(3);
/// How many lives the feed remembers.
const REMEMBERED: usize = 500;
/// How many lives a page gets when it opens the feed.
const RECENT: usize = 12;

/// What the visitor sent goes to the new server, and what it replies goes back, apart from the
/// headers that belong to one connection.
/// The session's cookies stay with this server, which sets them on the reply as it goes out.
const KEPT_FROM_NEW_SERVER: [HeaderName; 5] =
    [header::CONNECTION, header::CONTENT_LENGTH, header::TRANSFER_ENCODING, header::ACCEPT_ENCODING, header::COOKIE];
const KEPT_FROM_VISITOR: [HeaderName; 4] =
    [header::CONNECTION, header::CONTENT_LENGTH, header::TRANSFER_ENCODING, header::SET_COOKIE];

/// A server's whole life, as the server that started it saw it. Times are microseconds after the
/// visit got a slot.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Life {
    number: u64,
    pid: u32,
    /// When the visit got its slot, in milliseconds since 1970.
    born_at: u64,
    /// How long the visit waited for a free slot before any of this, in microseconds.
    queued: u64,
    /// The operating system had made the process.
    spawned: u64,
    /// The server said it was listening.
    listening: u64,
    /// Its whole reply had arrived.
    answered: u64,
    /// The process was gone.
    exited: u64,
    /// The most memory it held, in kilobytes, when the system reports it.
    peak_kilobytes: Option<u64>,
    /// How it ended: an exit code, or none when a signal ended it.
    exit_code: Option<i32>,
}

struct Nursery {
    slots: Semaphore,
    ports: Mutex<VecDeque<u16>>,
    born: AtomicU64,
    lives: Mutex<VecDeque<Life>>,
    /// The server with the shortest life since this one started.
    shortest: Mutex<Option<Life>>,
    feed: broadcast::Sender<Life>,
}

static NURSERY: LazyLock<Nursery> = LazyLock::new(|| Nursery {
    slots: Semaphore::new(SLOTS),
    ports: Mutex::new(PORTS.collect()),
    born: AtomicU64::new(0),
    lives: Mutex::new(VecDeque::with_capacity(REMEMBERED)),
    shortest: Mutex::new(None),
    feed: broadcast::channel(256).0,
});

/// What a server started for one visit knows about itself.
struct Born {
    number: u64,
    /// When its visit arrived, in microseconds since 1970.
    asked_at: u64,
    /// When `main` began, and when the routes were registered, in microseconds after the visit.
    started: u64,
    routed: OnceLock<u64>,
}

static BORN: OnceLock<Option<Born>> = OnceLock::new();

fn born() -> Option<&'static Born> {
    BORN.get().and_then(Option::as_ref)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_micros() as u64)
}

/// Call first in `main`. A server started for one visit notes when it began, and makes sure it
/// can't outlive the server that started it by more than a few seconds.
pub fn begin() {
    let began = now();
    let number = std::env::var("HELLO_SERVER_NUMBER").ok().and_then(|number| number.parse().ok());
    let asked_at = std::env::var("HELLO_ASKED_AT").ok().and_then(|at| at.parse::<u64>().ok());

    let born = number.zip(asked_at).map(|(number, asked_at)| Born {
        number,
        asked_at,
        started: began.saturating_sub(asked_at),
        routed: OnceLock::new(),
    });

    if born.is_some() {
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(10));
            std::process::exit(0);
        });
    }

    let _ = BORN.set(born);
}

/// Whether this process is a server started for one visit, which keeps nothing.
pub fn for_one_visit() -> bool {
    born().is_some()
}

/// Call when the routes are registered.
pub fn routed() {
    if let Some(born) = born() {
        let _ = born.routed.set(now().saturating_sub(born.asked_at));
    }
}

fn describe() {
    head::merge(
        Head::new()
            .exact_title("A server just for you · Laravel Rust")
            .og_title("A server just for you")
            .description("Every visit boots a whole new Laravel server. It renders your page, then exits. See how long yours lived.")
            .canonical()
            .meta("og:url", laravel::url::to("/server"))
            .og_image(OgImage::new("/a-server-just-for-you.png?v=3").mime(ImageType::Png).size(2400, 1260).alt("A certificate of birth and death: Server #1 lived 13.97 ms and served one person")),
    );
}

/// Call when the application has booted. The HTTP client takes about 190 ms to build, so the
/// server that starts the others builds it now, instead of during the first visit.
pub fn warm() {
    // With no command, the application serves...
    let serving = std::env::args().nth(1).is_none_or(|command| command == "serve");

    if serving && born().is_none() {
        laravel::task::spawn(async {
            let _ = client::get(format!("http://127.0.0.1:{}/", PORTS.start)).timeout(PATIENCE).await;
        });
    }
}

pub async fn show(request: Request) -> laravel::Result<Response> {
    // This is a server started for one visit, so this is the one request of its life...
    if let Some(born) = born() {
        let server = json!({
            "number": born.number,
            "pid": std::process::id(),
            "started": born.started,
            "routed": born.routed.get(),
            "asked": now().saturating_sub(born.asked_at),
        });

        describe();

        return Ok(Response::new(inertia::render("Server", props! { "server" => server, "failure" => Value::Null })));
    }

    rate_limit::attempt(&format!("servers:{}", request.ip()), Limit::per_minute(40)).await??;

    match serve(&request).await {
        Ok(response) => Ok(response),
        Err(failure) => {
            tracing::warn!("no server for this visit: {failure}");
            describe();

            Ok(Response::new(inertia::render("Server", props! { "server" => Value::Null, "failure" => failure })))
        }
    }
}

/// Start a server for this visit, pass it the request, stop it, and return its reply.
async fn serve(request: &Request) -> Result<Response, String> {
    let arrived = now();
    let Ok(Ok(_slot)) = tokio::time::timeout(PATIENCE, NURSERY.slots.acquire()).await else {
        return Err("Too many servers are being started right now. Try again in a moment.".into());
    };
    let asked_at = now();
    let since = move || now().saturating_sub(asked_at);
    let port = Port::take().ok_or("No port was free for a new server.")?;
    let number = NURSERY.born.fetch_add(1, Ordering::Relaxed) + 1;

    let program = std::env::current_exe().map_err(|error| format!("This server can't find its own program: {error}"))?;
    let mut server = Process::new([program.as_os_str(), "serve".as_ref()])
        .env("SERVER_HOST", "127.0.0.1")
        .env("SERVER_PORT", port.0.to_string())
        .env("HELLO_SERVER_NUMBER", number.to_string())
        .env("HELLO_ASKED_AT", asked_at.to_string())
        .timeout(PATIENCE)
        .start()
        .map_err(|error| format!("The system refused to start a new server: {error}"))?;
    let spawned = since();
    let pid = server.id().unwrap_or(0);

    let listens = server.wait_until(|output| output.text().contains("Server running"));
    if !matches!(tokio::time::timeout(PATIENCE, listens).await, Ok(true)) {
        return Err("The new server never said it was listening.".into());
    }
    let listening = since();

    let path = request.uri().path_and_query().map_or("/server", |path| path.as_str());
    let mut asking = client::get(format!("http://127.0.0.1:{}{path}", port.0)).timeout(PATIENCE);
    for (name, value) in request.headers() {
        if let (false, Ok(value)) = (KEPT_FROM_NEW_SERVER.contains(name), value.to_str()) {
            asking = asking.header(name.as_str(), value);
        }
    }
    let reply = asking.header("connection", "close").await.map_err(|error| format!("The new server didn't answer: {error}"))?;
    let answered = since();

    let peak_kilobytes = peak_kilobytes(pid);
    let ended = server.stop(1.seconds()).await.map_err(|error| format!("The new server wouldn't stop: {error}"))?;

    let life = Life {
        number,
        pid,
        born_at: asked_at / 1000,
        queued: asked_at - arrived,
        spawned,
        listening,
        answered,
        exited: since(),
        peak_kilobytes,
        exit_code: ended.exit_code(),
    };
    remember(life);

    let mut response = axum::http::Response::builder().status(StatusCode::from_u16(reply.status().as_u16()).unwrap_or(StatusCode::OK));
    for (name, value) in reply.headers() {
        if !KEPT_FROM_VISITOR.iter().any(|kept| kept.as_str() == name.as_str()) {
            response = response.header(name.as_str(), value.as_bytes());
        }
    }

    response.body(Body::from(reply.bytes().clone())).map(Response::new).map_err(|error| format!("The new server's reply couldn't be passed on: {error}"))
}

/// A loopback port that goes back in the queue when the server that used it is gone.
struct Port(u16);

impl Port {
    fn take() -> Option<Self> {
        NURSERY.ports.lock().unwrap().pop_front().map(Self)
    }
}

impl Drop for Port {
    fn drop(&mut self) {
        NURSERY.ports.lock().unwrap().push_back(self.0);
    }
}

/// The most memory a process has held, which Linux keeps in its status file.
fn peak_kilobytes(pid: u32) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let peak = status.lines().find_map(|line| line.strip_prefix("VmHWM:"))?;

    peak.trim().trim_end_matches("kB").trim().parse().ok()
}

fn remember(life: Life) {
    let mut lives = NURSERY.lives.lock().unwrap();
    if lives.len() == REMEMBERED {
        lives.pop_front();
    }
    lives.push_back(life.clone());
    drop(lives);

    let mut shortest = NURSERY.shortest.lock().unwrap();
    if shortest.as_ref().is_none_or(|shortest| life.exited < shortest.exited) {
        *shortest = Some(life.clone());
    }
    drop(shortest);

    let _ = NURSERY.feed.send(life);
}

/// How many servers have been started, and how long the latest lived, for the gallery.
pub fn glance() -> Value {
    let latest = NURSERY.lives.lock().unwrap().back().map(|life| life.exited);

    json!({ "born": NURSERY.born.load(Ordering::Relaxed), "latestLived": latest })
}

/// What outlasts this process: how many servers it has started, the shortest life, and the
/// lives a page sees first.
pub fn kept() -> Value {
    let lives = NURSERY.lives.lock().unwrap();
    let recent: Vec<&Life> = lives.iter().skip(lives.len().saturating_sub(RECENT)).collect();

    json!({ "born": NURSERY.born.load(Ordering::Relaxed), "shortest": *NURSERY.shortest.lock().unwrap(), "recent": recent })
}

/// Adds what an earlier process kept to what this one has started since it booted.
pub fn restore(kept: &Value) {
    NURSERY.born.fetch_add(kept["born"].as_u64().unwrap_or(0), Ordering::Relaxed);

    if let Ok(earlier) = Life::deserialize(&kept["shortest"]) {
        let mut shortest = NURSERY.shortest.lock().unwrap();
        if shortest.as_ref().is_none_or(|shortest| earlier.exited < shortest.exited) {
            *shortest = Some(earlier);
        }
    }

    let recent = Vec::<Life>::deserialize(&kept["recent"]).unwrap_or_default();
    let mut lives = NURSERY.lives.lock().unwrap();
    for life in recent.into_iter().rev() {
        if lives.len() < REMEMBERED {
            lives.push_front(life);
        }
    }
}

#[laravel::query]
struct Asking {
    number: u64,
    pid: u32,
}

/// The rest of one server's life, for the page it sent.
pub async fn life(request: Request) -> laravel::Result<Json<Option<Life>>> {
    let asking = request.query::<Asking>().await?;
    let life = NURSERY.lives.lock().unwrap().iter().rev().find(|life| life.number == asking.number && life.pid == asking.pid).cloned();

    Ok(Json(life))
}

/// Every server as it dies, after the last few that already have.
pub async fn feed() -> EventStream {
    EventStream::channel(async move |sse| {
        let mut feed = NURSERY.feed.subscribe();
        let recent: Vec<Life> = {
            let lives = NURSERY.lives.lock().unwrap();
            lives.iter().skip(lives.len().saturating_sub(RECENT)).cloned().collect()
        };
        sse.send(Event::new("recent", Json(recent))).await?;

        let mut sent = None;
        loop {
            // The lock is released before the stream waits to send...
            let shortest = NURSERY.shortest.lock().unwrap().clone();
            if let Some(shortest) = shortest.filter(|shortest| sent != Some(shortest.number)) {
                sent = Some(shortest.number);
                sse.send(Event::new("shortest", Json(shortest))).await?;
            }

            match feed.recv().await {
                Ok(life) => sse.send(Event::new("life", Json(life))).await?,
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return Ok(()),
            }
        }
    })
    .without_end_event()
}
