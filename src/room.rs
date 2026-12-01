//! A room to walk around in and say hi. Two people who say hi to each other within
//! HI_WINDOW have met, and whoever has met the most people leads.
//!
//! One task owns the whole room and runs it TICKS_PER_SECOND times a second. Connections never
//! touch the room: they send it commands over a channel, and it sends each of them its own
//! view of the room over another.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use futures_util::{SinkExt as _, StreamExt as _};
use laravel::http::Request;
use laravel::inertia::{self, Page, props};
use laravel::OrAbort as _;
use laravel::rate_limit::{self, Limit};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc;

use crate::canvas::{clean_name, memory};

const WIDTH: f32 = 2000.0;
const HEIGHT: f32 = 1250.0;
/// How far a step goes in a second, in room units.
const SPEED: f32 = 280.0;
/// How close someone must be to hear you say hi.
const HI_RADIUS: f32 = 150.0;
/// How long someone has to say hi back.
const HI_WINDOW: Duration = Duration::from_secs(10);
/// How long a "hi!" bubble shows.
const WAVE: Duration = Duration::from_millis(1500);
const TICKS_PER_SECOND: u32 = 60;
/// Players get the room every this many ticks, 20 times a second.
const TICKS_PER_FRAME: u32 = 3;
/// How far from you, across and down, you see other people: a little past the edges of the
/// smallest view the page shows.
const VIEW: (f32, f32) = (700.0, 460.0);
/// The most people one frame shows, nearest first, so a crowd doesn't flood anyone's connection.
const MAX_VISIBLE: usize = 120;
/// How many of the latest introductions the page lists.
const RECENT: usize = 6;
/// The most messages one connection may send a second. Extra ones are ignored.
const MAX_INPUTS_PER_SECOND: u32 = 40;

enum Command {
    Join { id: u32, name: String, outbox: mpsc::Sender<Message> },
    Leave { id: u32 },
    /// Walk this way, with x and y each from -1 to 1, until told otherwise.
    Walk { id: u32, x: f32, y: f32 },
    /// Walk to this spot, then stop.
    GoTo { id: u32, x: f32, y: f32 },
    Hi { id: u32 },
}

struct Player {
    name: String,
    /// The name, compared without regard to case, which scores and introductions use.
    key: String,
    x: f32,
    y: f32,
    heading: (f32, f32),
    destination: Option<(f32, f32)>,
    waving_until: Instant,
    /// When this player last said hi to each person, by id.
    greeted: HashMap<u32, Instant>,
    outbox: mpsc::Sender<Message>,
}

/// What the room page shows before its socket connects, refreshed every second.
static SUMMARY: LazyLock<Mutex<serde_json::Value>> = LazyLock::new(|| Mutex::new(json!({})));

/// The room's command channel. The first use starts the room.
static ROOM: LazyLock<mpsc::UnboundedSender<Command>> = LazyLock::new(|| {
    let (commands, inbox) = mpsc::unbounded_channel();
    tokio::spawn(run(inbox));
    commands
});

static NEXT_ID: AtomicU32 = AtomicU32::new(1);

fn send(outbox: &mpsc::Sender<Message>, message: &serde_json::Value) -> bool {
    // A player too slow to keep up skips this message rather than holding up the room...
    outbox.try_send(Message::Text(message.to_string().into())).is_ok()
}

async fn run(mut inbox: mpsc::UnboundedReceiver<Command>) {
    let mut players: HashMap<u32, Player> = HashMap::new();
    // Who has met whom, as pairs of keys in order, and how many people each key has met.
    let mut met: HashSet<(String, String)> = HashSet::new();
    let mut scores: HashMap<String, (String, u32)> = HashMap::new();
    // The latest introductions, newest first, which each second's summary lists.
    let mut recent: VecDeque<(String, String)> = VecDeque::new();

    let mut ticker = tokio::time::interval(Duration::from_secs(1) / TICKS_PER_SECOND);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let dt = 1.0 / TICKS_PER_SECOND as f32;
    let mut tick: u64 = 0;
    let mut busy = Duration::ZERO;
    let mut slowest = Duration::ZERO;
    let mut sent: u64 = 0;
    let mut second = Instant::now();

    loop {
        ticker.tick().await;
        let started = Instant::now();
        tick += 1;

        while let Ok(command) = inbox.try_recv() {
            match command {
                Command::Join { id, name, outbox } => {
                    let key = name.to_lowercase();
                    let (x, y) = spawn_point(id);
                    send(&outbox, &json!({
                        "t": "welcome",
                        "id": id,
                        "room": { "width": WIDTH, "height": HEIGHT },
                        "hiRadius": HI_RADIUS,
                        "people": players.iter().map(|(id, p)| (id.to_string(), p.name.clone())).collect::<HashMap<_, _>>(),
                    }));
                    let joined = json!({ "t": "join", "id": id, "name": name });
                    for player in players.values() {
                        send(&player.outbox, &joined);
                    }
                    scores.entry(key.clone()).or_insert_with(|| (name.clone(), 0));
                    players.insert(id, Player {
                        name,
                        key,
                        x,
                        y,
                        heading: (0.0, 0.0),
                        destination: None,
                        waving_until: started,
                        greeted: HashMap::new(),
                        outbox,
                    });
                }
                Command::Leave { id } => {
                    players.remove(&id);
                    let left = json!({ "t": "leave", "id": id });
                    for player in players.values() {
                        send(&player.outbox, &left);
                    }
                }
                Command::Walk { id, x, y } => {
                    if let Some(player) = players.get_mut(&id) {
                        player.heading = unit(x, y);
                        player.destination = None;
                    }
                }
                Command::GoTo { id, x, y } => {
                    if let Some(player) = players.get_mut(&id) {
                        player.destination = Some((x.clamp(0.0, WIDTH), y.clamp(0.0, HEIGHT)));
                        player.heading = (0.0, 0.0);
                    }
                }
                Command::Hi { id } => say_hi(id, started, &mut players, &mut met, &mut scores, &mut recent),
            }
        }

        for player in players.values_mut() {
            step(player, dt);
        }

        if tick % u64::from(TICKS_PER_FRAME) == 0 {
            sent += send_frames(&players, started);
        }

        let elapsed = started.elapsed();
        busy += elapsed;
        slowest = slowest.max(elapsed);

        if second.elapsed() >= Duration::from_secs(1) {
            let summary = summarize(&players, &scores, &recent, met.len(), busy, slowest, sent, second.elapsed());
            for player in players.values() {
                send(&player.outbox, &summary);
            }
            *SUMMARY.lock().unwrap() = summary;
            (busy, slowest, sent, second) = (Duration::ZERO, Duration::ZERO, 0, Instant::now());
        }
    }
}

/// Spread new arrivals around the middle of the room, by id, so they don't stack.
fn spawn_point(id: u32) -> (f32, f32) {
    let angle = id as f32 * 2.399_963; // The golden angle.
    let distance = 120.0 + (id % 7) as f32 * 30.0;
    (WIDTH / 2.0 + angle.cos() * distance, HEIGHT / 2.0 + angle.sin() * distance)
}

fn unit(x: f32, y: f32) -> (f32, f32) {
    let length = x.hypot(y);
    if !length.is_finite() || length < 0.01 {
        (0.0, 0.0)
    } else {
        (x / length, y / length)
    }
}

fn step(player: &mut Player, dt: f32) {
    let reach = SPEED * dt;
    let heading = match player.destination {
        Some((x, y)) => {
            let (dx, dy) = (x - player.x, y - player.y);
            if dx.hypot(dy) <= reach {
                (player.x, player.y, player.destination) = (x, y, None);
                return;
            }
            unit(dx, dy)
        }
        None => player.heading,
    };
    player.x = (player.x + heading.0 * reach).clamp(0.0, WIDTH);
    player.y = (player.y + heading.1 * reach).clamp(0.0, HEIGHT);
}

/// `id` says hi to everyone within HI_RADIUS. Anyone who said hi to them within HI_WINDOW has
/// now met them.
fn say_hi(
    id: u32,
    now: Instant,
    players: &mut HashMap<u32, Player>,
    met: &mut HashSet<(String, String)>,
    scores: &mut HashMap<String, (String, u32)>,
    recent: &mut VecDeque<(String, String)>,
) {
    let Some(me) = players.get(&id) else { return };
    let (x, y, my_key, my_name) = (me.x, me.y, me.key.clone(), me.name.clone());
    let nearby: Vec<u32> = players
        .iter()
        .filter(|(other, p)| **other != id && (p.x - x).hypot(p.y - y) <= HI_RADIUS)
        .map(|(other, _)| *other)
        .collect();

    let me = players.get_mut(&id).unwrap();
    me.waving_until = now + WAVE;
    me.greeted.retain(|_, at| now.duration_since(*at) < HI_WINDOW);
    for other in &nearby {
        me.greeted.insert(*other, now);
    }

    for other in nearby {
        let them = players.get_mut(&other).unwrap();
        let answered = them.greeted.get(&id).is_some_and(|at| now.duration_since(*at) < HI_WINDOW);
        if !answered {
            send(&them.outbox, &json!({ "t": "hi", "from": id, "name": my_name }));
            continue;
        }
        them.greeted.remove(&id);
        let (their_key, their_name) = (them.key.clone(), them.name.clone());
        if their_key == my_key {
            continue;
        }

        let pair = if my_key < their_key { (my_key.clone(), their_key.clone()) } else { (their_key.clone(), my_key.clone()) };
        let first_time = met.insert(pair);
        if first_time {
            scores.entry(my_key.clone()).or_insert_with(|| (my_name.clone(), 0)).1 += 1;
            scores.entry(their_key.clone()).or_insert_with(|| (their_name.clone(), 0)).1 += 1;
        }

        send(&players[&id].outbox, &json!({ "t": "met", "name": their_name, "new": first_time }));
        send(&players[&other].outbox, &json!({ "t": "met", "name": my_name, "new": first_time }));
        if first_time {
            recent.push_front((my_name.clone(), their_name));
            recent.truncate(RECENT);
        }
        players.get_mut(&id).unwrap().greeted.remove(&other);
    }
}

/// Sends each player the people nearest them, as [id, x, y, waving], and returns how many it sent.
fn send_frames(players: &HashMap<u32, Player>, now: Instant) -> u64 {
    let everyone: Vec<(u32, f32, f32, bool)> = players
        .iter()
        .map(|(id, p)| (*id, p.x, p.y, p.waving_until > now))
        .collect();

    let mut sent = 0;
    let mut visible = Vec::with_capacity(everyone.len());
    let mut frame = String::with_capacity(64 + MAX_VISIBLE * 24);
    for player in players.values() {
        visible.clear();
        visible.extend(everyone.iter().filter(|(_, x, y, _)| {
            (x - player.x).abs() <= VIEW.0 && (y - player.y).abs() <= VIEW.1
        }));
        if visible.len() > MAX_VISIBLE {
            let distance = |&&(_, x, y, _): &&(u32, f32, f32, bool)| (x - player.x).powi(2) + (y - player.y).powi(2);
            visible.select_nth_unstable_by(MAX_VISIBLE, |a, b| distance(a).total_cmp(&distance(b)));
            visible.truncate(MAX_VISIBLE);
        }

        frame.clear();
        frame.push_str(r#"{"t":"f","p":["#);
        for (index, (id, x, y, waving)) in visible.iter().enumerate() {
            if index > 0 {
                frame.push(',');
            }
            let _ = write!(frame, "[{id},{},{},{}]", x.round(), y.round(), u8::from(*waving));
        }
        frame.push_str("]}");
        if player.outbox.try_send(Message::Text(frame.as_str().into())).is_ok() {
            sent += 1;
        }
    }

    sent
}

fn summarize(
    players: &HashMap<u32, Player>,
    scores: &HashMap<String, (String, u32)>,
    recent: &VecDeque<(String, String)>,
    introductions: usize,
    busy: Duration,
    slowest: Duration,
    sent: u64,
    over: Duration,
) -> serde_json::Value {
    let mut leaders: Vec<&(String, u32)> = scores.values().filter(|(_, count)| *count > 0).collect();
    leaders.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let leaders: Vec<_> = leaders.into_iter().take(10).map(|(name, count)| json!([name, count])).collect();

    json!({
        "t": "stats",
        "here": players.len(),
        "leaders": leaders,
        "introductions": introductions,
        "recent": recent.iter().map(|(a, b)| json!([a, b])).collect::<Vec<_>>(),
        "tickMicros": (busy.as_micros() as u64) / u64::from(TICKS_PER_SECOND),
        "slowestTickMicros": slowest.as_micros() as u64,
        "messagesPerSecond": (sent as f64 / over.as_secs_f64()).round() as u64,
        "memory": memory(),
    })
}

pub async fn show() -> Page {
    // Start the room, if this is the first visit...
    LazyLock::force(&ROOM);
    let summary = SUMMARY.lock().unwrap().clone();

    inertia::render("Room", props! { "summary" => summary })
}

#[laravel::query]
struct Joining {
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Input {
    Walk { x: f32, y: f32 },
    Go { x: f32, y: f32 },
    Hi,
}

pub async fn connect(ws: WebSocketUpgrade, request: Request) -> laravel::Result<Response> {
    let name = request.query::<Joining>().await?.name.as_deref().and_then(clean_name);
    let name = name.or_abort(422)?;
    rate_limit::attempt(&format!("joins:{}", request.ip()), Limit::per_minute(30)).await??;

    Ok(ws.on_upgrade(move |socket| play(socket, name)))
}

async fn play(socket: WebSocket, name: String) {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let (outbox, mut outgoing) = mpsc::channel::<Message>(64);
    if ROOM.send(Command::Join { id, name, outbox }).is_err() {
        return;
    }

    let (mut sink, mut incoming) = socket.split();
    let writer = tokio::spawn(async move {
        while let Some(message) = outgoing.recv().await {
            if sink.send(message).await.is_err() {
                break;
            }
        }
    });

    let mut window = Instant::now();
    let mut inputs = 0;
    while let Some(Ok(message)) = incoming.next().await {
        let Message::Text(text) = message else { continue };

        if window.elapsed() >= Duration::from_secs(1) {
            (window, inputs) = (Instant::now(), 0);
        }
        inputs += 1;
        if inputs > MAX_INPUTS_PER_SECOND {
            continue;
        }

        let command = match serde_json::from_str::<Input>(&text) {
            Ok(Input::Walk { x, y }) => Command::Walk { id, x, y },
            Ok(Input::Go { x, y }) if x.is_finite() && y.is_finite() => Command::GoTo { id, x, y },
            Ok(Input::Hi) => Command::Hi { id },
            _ => continue,
        };
        let _ = ROOM.send(command);
    }

    let _ = ROOM.send(Command::Leave { id });
    writer.abort();
}
