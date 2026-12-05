//! Wake race, at /wake.
//!
//! Two more apps live on Laravel Cloud beside this one, each on its own Flex 512 MB box in the same
//! region, and both are asleep unless someone has just raced them: the same three routes in Laravel
//! Rust and in Laravel PHP (`bench/`). PHP runs twice, once on PHP-FPM, Cloud's default, and once
//! on Octane. Cloud puts a box to sleep a minute after its last request, and stops charging for its
//! compute while it sleeps.
//!
//! A race asks every box for its front page at the same moment, from this server, and times each
//! until its whole reply is back. Then it asks each again while it's awake, so the page can show
//! how much of the wait was waking. Only this server races them, so it knows they're asleep once
//! enough time has passed since its last request. Anyone else's request would wake one early, so a
//! box that answered in about its awake time is shown as awake and the race isn't counted.
//!
//! Every visitor gets one race an hour for free. After that a race needs a Cloudflare Turnstile
//! token, checked with Siteverify, when `TURNSTILE_SITE_KEY` and `TURNSTILE_SECRET_KEY` are set;
//! without them a visitor waits for the hour to pass.

use std::collections::VecDeque;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use laravel::head::{self, Head, ImageType, OgImage};
use laravel::http::sse::{Event, EventStream};
use laravel::http::{Request, StatusCode, client};
use laravel::inertia::{self, Page, props};
use laravel::rate_limit::{self, Limit};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

/// The boxes, in the order the page shows them.
const BOXES: [(&str, &str); 3] = [
    ("rust", "https://bench-rust-production-wmgdtl.laravel.cloud/"),
    ("php", "https://bench-php-production-51z08x.laravel.cloud/"),
    ("octane", "https://bench-php-octane-aearyb.laravel.cloud/"),
];
/// How long after this server's last request every box is asleep. Cloud puts them to sleep a
/// minute after it, and takes a little while longer to do it.
const ASLEEP_AFTER: Duration = Duration::from_secs(150);
/// How long a box gets to wake and answer.
const PATIENCE: Duration = Duration::from_secs(20);
/// How many times a box is asked once it's awake. The quickest counts.
const AWAKE_ASKS: usize = 3;
/// A box counts as having woken when it took at least this much longer asleep than awake.
const WOKE_BY: u64 = 60_000;
/// How many races the page lists, and how many of each box's wakes are kept, which is every one
/// for a long while: the page charts them all.
const RECENT: usize = 10;
const KEPT: usize = 20_000;
/// The races a visitor gets without proving they're a person.
const FREE: Limit = Limit::per_hour(1);
const SITEVERIFY: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";

/// One box's part in a race. Times are microseconds, until its whole reply was back.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lap {
    name: String,
    /// How long it took asleep, or null when it didn't answer.
    asleep: Option<u64>,
    /// The quickest of the times it took awake, or null when it didn't answer.
    awake: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Race {
    number: u64,
    /// When it started, in milliseconds since 1970.
    at: u64,
    laps: Vec<Lap>,
    /// Whether every box was asleep and answered, so the race counts toward the medians.
    counted: bool,
}

struct Track {
    races: u64,
    /// When this server last asked a box anything, in milliseconds since 1970.
    touched_at: u64,
    /// The race being run, with the laps finished so far.
    running: Option<Race>,
    recent: VecDeque<Race>,
    /// Each box's asleep and awake times from counted races, newest last.
    times: Vec<(String, VecDeque<(u64, u64)>)>,
}

impl Track {
    const fn new() -> Self {
        Self { races: 0, touched_at: 0, running: None, recent: VecDeque::new(), times: Vec::new() }
    }

    /// A box's asleep and awake times.
    fn times(&mut self, name: &str) -> &mut VecDeque<(u64, u64)> {
        let index = match self.times.iter().position(|(kept, _)| kept == name) {
            Some(index) => index,
            None => {
                self.times.push((name.into(), VecDeque::new()));
                self.times.len() - 1
            }
        };
        &mut self.times[index].1
    }
}

static TRACK: Mutex<Track> = Mutex::new(Track::new());

/// What every open page shows, sent again whenever it changes. It starts from an empty track, so
/// it's never made while the track is locked.
static STATE: LazyLock<watch::Sender<Value>> = LazyLock::new(|| watch::channel(state(&Track::new())).0);

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_millis() as u64)
}

fn median(mut values: Vec<u64>) -> Option<u64> {
    values.sort_unstable();
    values.get(values.len() / 2).copied()
}

fn state(track: &Track) -> Value {
    let medians: Vec<Value> = BOXES
        .iter()
        .map(|(name, _)| {
            let times = track.times.iter().find(|(kept, _)| kept == name).map(|(_, times)| times.iter().copied().collect::<Vec<_>>()).unwrap_or_default();
            json!({
                "name": name,
                "asleep": median(times.iter().map(|(asleep, _)| *asleep).collect()),
                "awake": median(times.iter().map(|(_, awake)| *awake).collect()),
                "wakes": times.len(),
            })
        })
        .collect();

    // Each box's wakes in milliseconds, oldest first, for the charts...
    let samples: serde_json::Map<String, Value> = track
        .times
        .iter()
        .map(|(name, times)| (name.clone(), json!(times.iter().map(|(asleep, _)| asleep / 1000).collect::<Vec<_>>())))
        .collect();

    json!({
        "races": track.races,
        "samples": samples,
        "asleepAt": track.touched_at + ASLEEP_AFTER.as_millis() as u64,
        "running": track.running,
        "recent": track.recent,
        "medians": medians,
    })
}

fn publish(track: &Track) {
    STATE.send_replace(state(track));
}

fn turnstile() -> Option<(String, String)> {
    let key = |name| std::env::var(name).ok().filter(|value: &String| !value.is_empty());
    key("TURNSTILE_SITE_KEY").zip(key("TURNSTILE_SECRET_KEY"))
}

fn free_key(request: &Request) -> String {
    format!("wake-free:{}", request.ip())
}

pub async fn show(request: Request) -> laravel::Result<Page> {
    head::merge(
        Head::new()
            .exact_title("Wake race · Laravel Rust")
            .og_title("Wake race")
            .description("Three sleeping Laravel apps on Laravel Cloud, one in Rust and two in PHP, each on a $6 box. Wake them all at once and see which answers first.")
            .canonical()
            .meta("og:url", laravel::url::to("/wake"))
            .og_image(OgImage::new("/wake-race.png?v=1").mime(ImageType::Png).size(2400, 1260).alt("Wake race: Laravel Rust and Laravel PHP woken from sleep at the same moment on Laravel Cloud")),
    );

    let free = rate_limit::check(&free_key(&request), FREE).await?.is_ok();
    let site_key = turnstile().map(|(site_key, _)| site_key);

    Ok(inertia::render("Wake", props! { "state" => STATE.borrow().clone(), "now" => now(), "free" => free, "siteKey" => site_key }))
}

#[laravel::input]
struct Starting {
    /// A Turnstile token, for a visitor who has had their free race.
    token: Option<String>,
}

/// Whether Cloudflare says the token came from a person on this site.
async fn is_human(secret: &str, token: &str, request: &Request) -> bool {
    let asking = client::post(SITEVERIFY)
        .form(json!({ "secret": secret, "response": token, "remoteip": request.ip().to_string() }))
        .timeout(Duration::from_secs(10));
    let Ok(reply) = asking.await else { return false };

    reply.json::<Value>().is_ok_and(|said| said["success"] == true)
}

/// Starts a race, when every box is asleep and none is running: 409 when they aren't, 428 when the
/// visitor has had their free race and must pass Turnstile, and 429 when there's no Turnstile to pass.
pub async fn race(request: Request) -> laravel::Result<StatusCode> {
    rate_limit::attempt(&format!("wake:{}", request.ip()), Limit::per_minute(6)).await??;
    let Starting { token } = request.parse()?;

    if !is_ready() {
        return Ok(StatusCode::CONFLICT);
    }
    let free_key = free_key(&request);
    if rate_limit::check(&free_key, FREE).await?.is_err() {
        let Some((_, secret)) = turnstile() else { return Ok(StatusCode::TOO_MANY_REQUESTS) };
        let Some(token) = token.filter(|token| !token.is_empty()) else { return Ok(StatusCode::PRECONDITION_REQUIRED) };
        if !is_human(&secret, &token, &request).await {
            return Ok(StatusCode::PRECONDITION_REQUIRED);
        }
    }

    let race = {
        let mut track = TRACK.lock().unwrap();
        if !ready(&track) {
            return Ok(StatusCode::CONFLICT);
        }
        track.races += 1;
        track.touched_at = now();
        let race = Race { number: track.races, at: now(), laps: Vec::new(), counted: false };
        track.running = Some(race.clone());
        publish(&track);
        race
    };

    laravel::task::spawn(run(race));
    rate_limit::hit(&free_key, FREE).await?;

    Ok(StatusCode::ACCEPTED)
}

fn ready(track: &Track) -> bool {
    track.running.is_none() && now() >= track.touched_at + ASLEEP_AFTER.as_millis() as u64
}

fn is_ready() -> bool {
    ready(&TRACK.lock().unwrap())
}

/// How long one request took until its whole reply was back, or none when it failed.
async fn time(url: &str) -> Option<u64> {
    let started = Instant::now();
    let reply = client::get(url).timeout(PATIENCE).await.ok()?;

    reply.successful().then(|| started.elapsed().as_micros() as u64)
}

async fn run(mut race: Race) {
    // Every box at the same moment, and each lap on the page as soon as it's in...
    let laps = BOXES.map(|(name, url)| async move {
        let asleep = time(url).await;
        let mut track = TRACK.lock().unwrap();
        if let Some(running) = track.running.as_mut() {
            running.laps.push(Lap { name: name.into(), asleep, awake: None });
        }
        publish(&track);
        asleep
    });
    let asleep = futures_util::future::join_all(laps).await;

    race.laps = Vec::with_capacity(BOXES.len());
    for ((name, url), asleep) in BOXES.iter().zip(asleep) {
        let mut awake = None;
        for _ in 0..AWAKE_ASKS {
            if let Some(took) = time(url).await {
                awake = Some(awake.map_or(took, |quickest: u64| quickest.min(took)));
            }
        }
        race.laps.push(Lap { name: (*name).into(), asleep, awake });
    }
    race.counted = race.laps.iter().all(|lap| matches!((lap.asleep, lap.awake), (Some(asleep), Some(awake)) if asleep >= awake + WOKE_BY));

    let mut track = TRACK.lock().unwrap();
    track.touched_at = now();
    track.running = None;
    remember(&mut track, race);
    publish(&track);
}

fn remember(track: &mut Track, race: Race) {
    if race.counted {
        for lap in &race.laps {
            let (Some(asleep), Some(awake)) = (lap.asleep, lap.awake) else { continue };
            let times = track.times(&lap.name);
            if times.len() == KEPT {
                times.pop_front();
            }
            times.push_back((asleep, awake));
        }
    }

    if track.recent.len() == RECENT {
        track.recent.pop_back();
    }
    track.recent.push_front(race);
}

/// The state, now and whenever it changes, on a request that stays open.
pub async fn events() -> EventStream {
    EventStream::channel(async move |sse| {
        let mut states = STATE.subscribe();

        loop {
            let state = states.borrow_and_update().to_string();
            sse.send(Event::new("state", state)).await?;

            if states.changed().await.is_err() {
                return Ok(());
            }
        }
    })
    .without_end_event()
}

/// How many races have been run, and the latest counted one, for the gallery.
pub fn glance() -> Value {
    let track = TRACK.lock().unwrap();
    let latest = track.recent.iter().find(|race| race.counted).cloned();

    json!({ "races": track.races, "latest": latest })
}

/// What outlasts this process: every race's number, when the boxes were last asked anything, the
/// races the page lists, and the times the medians cover.
pub fn kept() -> Value {
    let track = TRACK.lock().unwrap();
    let times: serde_json::Map<String, Value> = track.times.iter().map(|(name, times)| (name.clone(), json!(times))).collect();

    json!({ "races": track.races, "touchedAt": track.touched_at, "recent": track.recent, "times": times })
}

/// Adds what an earlier process kept to what this one has done since it booted.
pub fn restore(kept: &Value) {
    let mut track = TRACK.lock().unwrap();
    track.races += kept["races"].as_u64().unwrap_or(0);
    track.touched_at = track.touched_at.max(kept["touchedAt"].as_u64().unwrap_or(0));

    // What was kept is older than anything this process has done...
    for race in Vec::<Race>::deserialize(&kept["recent"]).unwrap_or_default() {
        if track.recent.len() < RECENT {
            track.recent.push_back(race);
        }
    }
    for (name, _) in BOXES {
        let earlier = VecDeque::<(u64, u64)>::deserialize(&kept["times"][name]).unwrap_or_default();
        let times = track.times(name);
        for time in earlier.into_iter().rev() {
            if times.len() < KEPT {
                times.push_front(time);
            }
        }
    }

    publish(&track);
}
