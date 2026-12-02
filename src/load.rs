//! How much this process is serving, measured in it: the requests it answers each second, the
//! requests and sockets it holds open, and the CPU time it spends. The gallery shows these next
//! to the compute Laravel Cloud gives it (`cloud.rs`).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::body::Body;
use futures_util::StreamExt;
use laravel::http::{Next, Request, Response, header, middleware};
use serde_json::{Value, json};

/// How many seconds the averages cover.
const WINDOW: usize = 60;
/// Linux counts CPU time in /proc in hundredths of a second.
const TICKS_PER_SECOND: f64 = 100.0;

static ANSWERED: AtomicU64 = AtomicU64::new(0);
/// What earlier processes answered, kept apart so this one's seconds count only its own.
static ANSWERED_BEFORE: AtomicU64 = AtomicU64::new(0);
static OPEN: AtomicU64 = AtomicU64::new(0);
static MOST_OPEN: AtomicU64 = AtomicU64::new(0);

/// The requests answered and the CPU ticks spent in each of the last WINDOW seconds, and the most
/// requests answered in any one second, which outlasts this process.
struct Seconds {
    recent: VecDeque<(u64, u64)>,
    busiest: u64,
}

static SECONDS: Mutex<Seconds> = Mutex::new(Seconds { recent: VecDeque::new(), busiest: 0 });

/// A request or socket this process is holding open, until it's dropped.
pub struct Open;

impl Open {
    pub fn begin() -> Self {
        let open = OPEN.fetch_add(1, Ordering::Relaxed) + 1;
        MOST_OPEN.fetch_max(open, Ordering::Relaxed);
        Self
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        OPEN.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Counts every request, and holds it open until its handler returns or, for an event stream,
/// until the stream ends.
#[middleware]
pub async fn count(request: Request, next: Next) -> laravel::Result<Response> {
    ANSWERED.fetch_add(1, Ordering::Relaxed);
    let open = Open::begin();
    let mut response = next.run(request).await;

    let streams = response.headers().get(header::CONTENT_TYPE).is_some_and(|kind| kind.as_bytes().starts_with(b"text/event-stream"));
    if streams {
        let body = std::mem::take(response.body_mut()).into_data_stream();
        *response.body_mut() = Body::from_stream(body.map(move |chunk| {
            let _held = &open;
            chunk
        }));
    }

    Ok(response)
}

/// Call when the application has booted. Notes what each second answered and spent.
pub fn begin() {
    laravel::task::spawn(async {
        let mut every_second = tokio::time::interval(Duration::from_secs(1));
        let (mut answered, mut ticks) = (ANSWERED.load(Ordering::Relaxed), cpu_ticks());

        loop {
            every_second.tick().await;
            let (now_answered, now_ticks) = (ANSWERED.load(Ordering::Relaxed), cpu_ticks());
            let second = (now_answered - answered, now_ticks.saturating_sub(ticks));
            (answered, ticks) = (now_answered, now_ticks);

            let mut seconds = SECONDS.lock().unwrap();
            seconds.busiest = seconds.busiest.max(second.0);
            if seconds.recent.len() == WINDOW {
                seconds.recent.pop_front();
            }
            seconds.recent.push_back(second);
        }
    });
}

/// CPU time this process and the servers it has started and reaped have spent, in ticks.
fn cpu_ticks() -> u64 {
    let Ok(stat) = std::fs::read_to_string("/proc/self/stat") else {
        return 0;
    };
    // After the name in parentheses: state is field 3, and utime, stime, cutime, cstime 14 to 17.
    let Some((_, fields)) = stat.rsplit_once(") ") else {
        return 0;
    };

    fields.split_whitespace().skip(11).take(4).filter_map(|field| field.parse::<u64>().ok()).sum()
}

pub fn glance() -> Value {
    let seconds = SECONDS.lock().unwrap();
    let counted = seconds.recent.len().max(1) as f64;
    let (requests, ticks) = seconds.recent.iter().fold((0, 0), |(requests, ticks), second| (requests + second.0, ticks + second.1));

    json!({
        "answered": answered(),
        "perSecond": requests as f64 / counted,
        "busiest": seconds.busiest,
        "open": OPEN.load(Ordering::Relaxed),
        "mostOpen": MOST_OPEN.load(Ordering::Relaxed),
        // CPUs busy on average over the window: 0.25 is a quarter of one CPU.
        "cpu": ticks as f64 / TICKS_PER_SECOND / counted,
    })
}

fn answered() -> u64 {
    ANSWERED_BEFORE.load(Ordering::Relaxed) + ANSWERED.load(Ordering::Relaxed)
}

/// The requests answered, the busiest second and the most held open, which outlast this process.
pub fn kept() -> Value {
    json!({ "answered": answered(), "busiest": SECONDS.lock().unwrap().busiest, "mostOpen": MOST_OPEN.load(Ordering::Relaxed) })
}

pub fn restore(kept: &Value) {
    ANSWERED_BEFORE.fetch_add(kept["answered"].as_u64().unwrap_or(0), Ordering::Relaxed);
    MOST_OPEN.fetch_max(kept["mostOpen"].as_u64().unwrap_or(0), Ordering::Relaxed);
    let mut seconds = SECONDS.lock().unwrap();
    seconds.busiest = seconds.busiest.max(kept["busiest"].as_u64().unwrap_or(0));
}
