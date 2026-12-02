//! Crab Tag, at /. Crabs chase artisans, and everyone a crab pinches becomes a crab.
//!
//! One task owns the whole game and steps it TICKS_PER_SECOND times a second. Connections never
//! touch the game: each sends the task commands over a channel, and the task sends each one its
//! own view of the arena over another. [`sim`] holds the rules and [`bots`] the bots.

mod bots;
mod sim;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::extract::ws::{Message, Utf8Bytes, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use futures_util::{SinkExt as _, StreamExt as _};
use laravel::head::{self, Head, ImageType, OgImage};
use laravel::http::Request;
use laravel::inertia::{self, Page, props};
use laravel::rate_limit::{self, Limit};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use self::sim::{Arena, Event, Id, Phase, Summary, World};
use crate::canvas::{MAX_NAME, clean_name, memory};

/// Viewers get the arena every this many ticks, 30 times a second.
const TICKS_PER_SNAPSHOT: u32 = 2;
/// How far from its focus, across and down, a viewer sees: a little past the edges of the
/// largest view the page shows.
const VIEW: (f32, f32) = (1000.0, 820.0);
/// The most players one snapshot shows, nearest first, so a crowd doesn't flood a connection.
const MAX_VISIBLE: usize = 160;
/// How far from its focus a viewer hears about a pinch.
const EARSHOT: f32 = 1500.0;
/// How many messages may wait for a viewer. One that falls further behind is disconnected, and
/// its page connects again.
const OUTBOX: usize = 90;
/// The most messages one connection may send a second. Extra ones are ignored.
const MAX_INPUTS_PER_SECOND: u32 = 90;
/// A snapshot's first byte.
const SNAPSHOT: u8 = 1;
/// The x and y a snapshot gives when the other side has nobody.
const NOWHERE: u16 = u16::MAX;

enum Command {
    Open { viewer: u32, outbox: mpsc::Sender<Message> },
    Close { viewer: u32 },
    Join { viewer: u32, name: String, account: String },
    /// Takes the viewer's player out of the round, for a bot to fill, and leaves it watching.
    Leave { viewer: u32 },
    Steer { viewer: u32, x: f32, y: f32 },
    Dash { viewer: u32 },
    /// The moment of the game's clock, in seconds, that the viewer's screen shows everyone else at.
    Sees { viewer: u32, at: f64 },
}

/// One open connection, which watches until it joins and then plays.
struct Viewer {
    outbox: mpsc::Sender<Message>,
    player: Option<Id>,
    /// Whether a message didn't fit in the outbox.
    lagging: bool,
}

impl Viewer {
    /// Queues a message, and returns its size in bytes, or 0 when the viewer is too far behind.
    fn send(&mut self, message: Message) -> u64 {
        let bytes = match &message {
            Message::Text(text) => text.len(),
            Message::Binary(bytes) => bytes.len(),
            _ => 0,
        };
        if self.outbox.try_send(message).is_err() {
            self.lagging = true;
            return 0;
        }
        bytes as u64
    }
}

struct Server {
    world: World,
    viewers: HashMap<u32, Viewer>,
    /// The player that viewers who haven't joined watch.
    spotlight: Option<Id>,
    /// Messages and bytes sent since the last stats.
    sent: u64,
    bytes: u64,
}

/// What the page shows before its socket connects, refreshed every second.
static SUMMARY: LazyLock<Mutex<Value>> = LazyLock::new(|| Mutex::new(Value::Null));

/// Everyone's points, refreshed every second once the game has started, to outlast this process.
static KEPT: Mutex<Option<Value>> = Mutex::new(None);

/// The game's command channel. The first use starts the game.
static GAME: LazyLock<mpsc::UnboundedSender<Command>> = LazyLock::new(|| {
    let (commands, inbox) = mpsc::unbounded_channel();
    tokio::spawn(run(inbox));
    commands
});

static NEXT_VIEWER: AtomicU32 = AtomicU32::new(1);

async fn run(mut inbox: mpsc::UnboundedReceiver<Command>) {
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |since| since.as_nanos() as u64);
    let mut server =
        Server { world: World::new(seed), viewers: HashMap::new(), spotlight: None, sent: 0, bytes: 0 };
    let earlier = crate::snapshot::read("tag").await;
    let keeps = earlier.is_some();
    for (account, name, points) in earlier.and_then(|earlier| Vec::<(String, String, u32)>::deserialize(earlier).ok()).unwrap_or_default() {
        server.world.restore_score(account, name, points);
    }

    let mut ticker = tokio::time::interval(Duration::from_secs(1) / sim::TICKS_PER_SECOND);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let (mut busy, mut slowest, mut ticks) = (Duration::ZERO, Duration::ZERO, 0);
    let mut second = Instant::now();

    loop {
        ticker.tick().await;
        let started = Instant::now();

        while let Ok(command) = inbox.try_recv() {
            server.handle(command);
        }
        server.world.step();
        server.announce();
        if server.world.tick % TICKS_PER_SNAPSHOT == 0 {
            server.send_snapshots();
        }
        server.drop_lagging();

        let elapsed = started.elapsed();
        busy += elapsed;
        slowest = slowest.max(elapsed);
        ticks += 1;

        if second.elapsed() >= Duration::from_secs(1) {
            let stats = server.stats(busy / ticks, slowest, second.elapsed());
            server.broadcast(&stats);
            *SUMMARY.lock().unwrap() = stats;
            if keeps {
                *KEPT.lock().unwrap() = Some(json!(server.world.scores().collect::<Vec<_>>()));
            }
            (busy, slowest, ticks, second) = (Duration::ZERO, Duration::ZERO, 0, Instant::now());
            (server.sent, server.bytes) = (0, 0);
        }
    }
}

/// The game's clock as snapshots and messages send it, in milliseconds.
fn millis(seconds: f64) -> u32 {
    (seconds * 1000.0) as u32
}

/// A distance in the quarter units that snapshots use.
fn quarters(units: f32) -> u16 {
    (units * 4.0).round() as u16
}

fn arena_json(arena: &Arena) -> Value {
    json!({
        "width": arena.width,
        "height": arena.height,
        "pillars": arena.pillars.iter().map(|pillar| json!([pillar.x, pillar.y, pillar.r])).collect::<Vec<_>>(),
    })
}

impl Server {
    fn handle(&mut self, command: Command) {
        match command {
            Command::Open { viewer, outbox } => {
                let mut viewer_state = Viewer { outbox, player: None, lagging: false };
                viewer_state.send(Message::Text(self.hello().to_string().into()));
                self.viewers.insert(viewer, viewer_state);
            }
            Command::Close { viewer } => {
                if let Some(Viewer { player: Some(id), .. }) = self.viewers.remove(&viewer) {
                    self.world.leave(id);
                }
            }
            Command::Join { viewer, name, account } => {
                let Some(viewer) = self.viewers.get_mut(&viewer) else { return };
                if viewer.player.is_some() {
                    return;
                }
                let reply = match self.world.join(name, account) {
                    Some(id) => {
                        viewer.player = Some(id);
                        json!({ "t": "you", "id": id })
                    }
                    None => json!({ "t": "full" }),
                };
                viewer.send(Message::Text(reply.to_string().into()));
            }
            Command::Leave { viewer } => {
                if let Some(id) = self.viewers.get_mut(&viewer).and_then(|viewer| viewer.player.take()) {
                    self.world.leave(id);
                }
            }
            Command::Steer { viewer, x, y } => {
                if let Some(id) = self.player_of(viewer) {
                    self.world.steer(id, x, y);
                }
            }
            Command::Dash { viewer } => {
                if let Some(id) = self.player_of(viewer) {
                    self.world.dash(id);
                }
            }
            Command::Sees { viewer, at } => {
                if let Some(id) = self.player_of(viewer) {
                    self.world.sees(id, at);
                }
            }
        }
    }

    fn player_of(&self, viewer: u32) -> Option<Id> {
        self.viewers.get(&viewer)?.player
    }

    /// Everything a new viewer needs to draw the game and to predict its own player's moves.
    fn hello(&self) -> Value {
        let people: Vec<Value> = self
            .world
            .players()
            .map(|(id, player)| json!([id, player.name, player.is_bot()]))
            .collect();

        json!({
            "t": "hello",
            "arena": arena_json(&self.world.arena),
            "round": self.round(),
            "people": people,
            "rules": {
                "ticksPerSecond": sim::TICKS_PER_SECOND,
                "radius": sim::RADIUS,
                "artisanSpeed": sim::ARTISAN_SPEED,
                "crabSpeed": sim::CRAB_SPEED,
                "acceleration": sim::ACCELERATION,
                "dashBoost": sim::DASH_BOOST,
                "dashSeconds": sim::DASH_SECONDS,
                "artisanDashCooldown": sim::ARTISAN_DASH_COOLDOWN,
                "crabDashCooldown": sim::CRAB_DASH_COOLDOWN,
                "pinchReach": [sim::PINCH_REACH.0, sim::PINCH_REACH.1],
                "roundSeconds": sim::ROUND_SECONDS,
            },
        })
    }

    /// Whether a round is running, when its crabs hatch, and when it or the intermission ends.
    fn round(&self) -> Value {
        let (running, hatches, until) = match self.world.phase {
            Phase::Intermission { until } => (false, until, until),
            Phase::Running { started, until } => (true, started + f64::from(sim::HATCH_SECONDS), until),
        };

        json!({ "running": running, "hatches": millis(hatches), "until": millis(until) })
    }

    /// Tells viewers what happened in the last tick.
    fn announce(&mut self) {
        let events: Vec<Event> = self.world.drain_events().collect();

        for event in events {
            match event {
                Event::Joined(id) => {
                    let Some(player) = self.world.player(id) else { continue };
                    let joined = json!({ "t": "join", "id": id, "name": player.name, "bot": player.is_bot() });
                    self.broadcast(&joined);
                }
                Event::Left(id) => self.broadcast(&json!({ "t": "leave", "id": id })),
                Event::Pinched { by, who } => {
                    let Some(victim) = self.world.player(who) else { continue };
                    let (x, y) = (victim.x, victim.y);
                    self.tell_nearby(x, y, &json!({ "t": "pinch", "by": by, "who": who }));
                }
                Event::Hatched(id) => self.broadcast(&json!({ "t": "hatch", "id": id })),
                Event::RoundStarted => {
                    self.spotlight = None;
                    let started =
                        json!({ "t": "round", "arena": arena_json(&self.world.arena), "round": self.round() });
                    self.broadcast(&started);
                }
                Event::RoundEnded(summary) => self.announce_result(&summary),
            }
        }
    }

    fn announce_result(&mut self, summary: &Summary) {
        let name = |id: Id| self.world.player(id).map(|player| player.name.clone());
        let survivors: Vec<String> = summary.survivors.iter().filter_map(|id| name(*id)).take(6).collect();
        let pinchers: Vec<Value> = summary
            .pinchers
            .iter()
            .filter_map(|(id, pinches)| Some(json!([name(*id)?, pinches])))
            .collect();

        let ended = json!({
            "t": "end",
            "seconds": summary.seconds.round(),
            "survivors": survivors,
            "survivorCount": summary.survivors.len(),
            "pinchers": pinchers,
            "round": self.round(),
        });
        self.broadcast(&ended);

        for viewer in self.viewers.values_mut() {
            let Some(gain) = summary.gains.iter().find(|gain| Some(gain.id) == viewer.player) else { continue };
            let gained = json!({
                "t": "gain",
                "gained": gain.gained,
                "points": gain.points,
                "pinches": gain.pinches,
                "survived": gain.survived,
            });
            self.bytes += viewer.send(Message::Text(gained.to_string().into()));
            self.sent += 1;
        }
    }

    fn broadcast(&mut self, message: &Value) {
        let text: Utf8Bytes = message.to_string().into();
        for viewer in self.viewers.values_mut() {
            self.bytes += viewer.send(Message::Text(text.clone()));
            self.sent += 1;
        }
    }

    /// Sends a message to the viewers whose focus is within EARSHOT of a spot.
    fn tell_nearby(&mut self, x: f32, y: f32, message: &Value) {
        let text: Utf8Bytes = message.to_string().into();
        for viewer in self.viewers.values_mut() {
            let Some(focus) = viewer.player.or(self.spotlight).and_then(|id| self.world.player(id)) else { continue };
            if (focus.x - x).abs() <= EARSHOT && (focus.y - y).abs() <= EARSHOT {
                self.bytes += viewer.send(Message::Text(text.clone()));
                self.sent += 1;
            }
        }
    }

    /// Sends each viewer the players near its focus, which is its own player or the spotlight.
    ///
    /// A snapshot is binary, with numbers in little-endian order: a `SNAPSHOT` byte, the game's
    /// clock in milliseconds (u32), the focus's id (u16), tenths of a second until the viewer's
    /// player can dash (u8), how many crabs and artisans the whole arena has (u16 each), where the
    /// nearest player of the other side is (x and y, u16 each, or `NOWHERE`), and how many players
    /// follow (u16). Each player is its id (u16), its x and y (u16 each), and its flags (u8).
    /// Every x and y is in quarter units.
    fn send_snapshots(&mut self) {
        let now = self.world.now;
        let everyone: Vec<(Id, f32, f32, u8)> = self
            .world
            .players()
            .map(|(id, player)| (id, player.x, player.y, player.flags(now)))
            .collect();
        let (crabs, artisans) = self.world.sides();

        // The spotlight follows a crab, where the chase is...
        let lit = self.spotlight.and_then(|id| self.world.player(id));
        if lit.is_none_or(|player| !player.crab && crabs > 0) {
            let crab = self.world.players().find(|(_, player)| player.crab);
            self.spotlight = crab.or_else(|| self.world.players().next()).map(|(id, _)| id);
        }

        let mut visible: Vec<&(Id, f32, f32, u8)> = Vec::with_capacity(everyone.len());
        let mut frame: Vec<u8> = Vec::with_capacity(18 + MAX_VISIBLE * 7);

        for viewer in self.viewers.values_mut() {
            let focus = viewer.player.or(self.spotlight);
            let Some((focus, center)) = focus.and_then(|id| Some((id, self.world.player(id)?))) else { continue };

            visible.clear();
            visible.extend(everyone.iter().filter(|(_, x, y, _)| {
                (x - center.x).abs() <= VIEW.0 && (y - center.y).abs() <= VIEW.1
            }));
            let distance =
                |&&(_, x, y, _): &&(Id, f32, f32, u8)| (x - center.x).powi(2) + (y - center.y).powi(2);
            if visible.len() > MAX_VISIBLE {
                visible.select_nth_unstable_by(MAX_VISIBLE, |a, b| distance(a).total_cmp(&distance(b)));
                visible.truncate(MAX_VISIBLE);
            }

            let dash = if viewer.player.is_some() { center.dash_ready_in(now) } else { 0.0 };

            // A crab hears where the nearest artisan is, and an artisan where the nearest crab is...
            let other_side = |&&(_, _, _, flags): &&(Id, f32, f32, u8)| (flags & 1 == 1) != center.crab;
            let nearest = everyone
                .iter()
                .filter(other_side)
                .min_by(|a, b| distance(a).total_cmp(&distance(b)))
                .filter(|_| viewer.player.is_some());
            let (near_x, near_y) = nearest.map_or((NOWHERE, NOWHERE), |(_, x, y, _)| (quarters(*x), quarters(*y)));

            frame.clear();
            frame.push(SNAPSHOT);
            frame.extend_from_slice(&millis(now).to_le_bytes());
            frame.extend_from_slice(&focus.to_le_bytes());
            frame.push((dash * 10.0).ceil().min(255.0) as u8);
            frame.extend_from_slice(&(crabs as u16).to_le_bytes());
            frame.extend_from_slice(&(artisans as u16).to_le_bytes());
            frame.extend_from_slice(&near_x.to_le_bytes());
            frame.extend_from_slice(&near_y.to_le_bytes());
            frame.extend_from_slice(&(visible.len() as u16).to_le_bytes());
            for (id, x, y, flags) in &visible {
                frame.extend_from_slice(&id.to_le_bytes());
                frame.extend_from_slice(&quarters(*x).to_le_bytes());
                frame.extend_from_slice(&quarters(*y).to_le_bytes());
                frame.push(*flags);
            }

            self.bytes += viewer.send(Message::Binary(frame.clone().into()));
            self.sent += 1;
        }
    }

    /// Disconnects each viewer that fell too far behind. Its page connects again and starts over
    /// from a new hello, so it never draws from messages with gaps.
    fn drop_lagging(&mut self) {
        let lagging: Vec<u32> = self
            .viewers
            .iter()
            .filter(|(_, viewer)| viewer.lagging)
            .map(|(id, _)| *id)
            .collect();

        for viewer in lagging {
            self.handle(Command::Close { viewer });
        }
    }

    fn stats(&self, tick: Duration, slowest: Duration, over: Duration) -> Value {
        let people = self.viewers.values().filter(|viewer| viewer.player.is_some()).count();
        let (crabs, artisans) = self.world.sides();
        let leaders: Vec<Value> = self
            .world
            .leaders(10)
            .into_iter()
            .map(|(name, points)| json!([name, points]))
            .collect();

        json!({
            "t": "stats",
            "people": people,
            "bots": self.world.population() - people,
            "watching": self.viewers.len() - people,
            "crabs": crabs,
            "artisans": artisans,
            "leaders": leaders,
            "tickMicros": tick.as_micros() as u64,
            "slowestTickMicros": slowest.as_micros() as u64,
            "messagesPerSecond": (self.sent as f64 / over.as_secs_f64()).round() as u64,
            "bytesPerSecond": (self.bytes as f64 / over.as_secs_f64()).round() as u64,
            "memory": memory(),
        })
    }
}

/// How many people are playing, for the gallery. Nothing is running until the first visit.
pub fn glance() -> Value {
    let summary = SUMMARY.lock().unwrap();

    json!({ "people": summary.get("people"), "bots": summary.get("bots") })
}

/// Everyone's points, or `None` before the game has started or when it started without the earlier ones.
pub fn kept() -> Option<Value> {
    KEPT.lock().unwrap().clone()
}

pub async fn show() -> Page {
    // Start the game, if this is the first visit...
    LazyLock::force(&GAME);
    let summary = SUMMARY.lock().unwrap().clone();

    head::merge(
        Head::new()
            .exact_title("Crab Tag · Laravel Rust")
            .og_title("Crab Tag: don't get pinched")
            .description("Multiplayer tag in your browser, no sign-up. Crabs chase elephants, and one Laravel Rust process moves everyone 60 times a second.")
            .canonical()
            .meta("og:url", laravel::url::to("/tag"))
            .og_image(OgImage::new("/crab-tag.png?v=3").mime(ImageType::Png).size(2400, 1260).alt("Crabs chasing elephants around the Crab Tag arena")),
    );

    inertia::render("Game", props! { "maxName" => MAX_NAME, "summary" => summary })
}

pub async fn connect(ws: WebSocketUpgrade, request: Request) -> laravel::Result<Response> {
    rate_limit::attempt(&format!("sockets:{}", request.ip()), Limit::per_minute(60)).await??;

    Ok(ws.on_upgrade(|socket| async move {
        let _open = crate::load::Open::begin();
        play(socket).await
    }))
}

/// What a page sends.
#[derive(Debug, PartialEq)]
enum Input {
    Join { name: String, key: Option<String> },
    Leave,
    Steer { x: f32, y: f32 },
    Dash,
    /// `seen` is the moment of the game's clock, in milliseconds, that the page shows other players at.
    Ping { at: f64, seen: Option<f64> },
}

/// Every field any input has. Serde would read `Input` as a tagged enum, but the framework turns on
/// serde_json's `arbitrary_precision`, and with it a tagged enum cannot read a fraction such as 0.5.
#[derive(Deserialize)]
struct Fields {
    t: String,
    name: Option<String>,
    key: Option<String>,
    x: Option<f32>,
    y: Option<f32>,
    at: Option<f64>,
    seen: Option<f64>,
}

impl Input {
    fn parse(text: &str) -> Option<Self> {
        let fields: Fields = serde_json::from_str(text).ok()?;

        Some(match fields.t.as_str() {
            "join" => Self::Join { name: fields.name?, key: fields.key },
            "leave" => Self::Leave,
            "steer" => Self::Steer { x: fields.x?, y: fields.y? },
            "dash" => Self::Dash,
            "ping" => Self::Ping { at: fields.at?, seen: fields.seen },
            _ => return None,
        })
    }
}

/// The account a page's key names. A page without a usable key gets an account of its own.
pub(crate) fn account(key: Option<String>) -> String {
    key.filter(|key| usable_key(key)).unwrap_or_else(|| laravel::str::random(32))
}

/// Whether a page's key can name an account: 16 to 64 letters, digits and dashes.
pub(crate) fn usable_key(key: &str) -> bool {
    (16..=64).contains(&key.len()) && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

async fn play(socket: WebSocket) {
    let viewer = NEXT_VIEWER.fetch_add(1, Ordering::Relaxed);
    let (outbox, mut outgoing) = mpsc::channel::<Message>(OUTBOX);
    if GAME.send(Command::Open { viewer, outbox: outbox.clone() }).is_err() {
        return;
    }

    let (mut sink, mut incoming) = socket.split();
    // The writer ends once the game drops this viewer, which closes the socket...
    let mut writer = tokio::spawn(async move {
        while let Some(message) = outgoing.recv().await {
            if sink.send(message).await.is_err() {
                return;
            }
        }
        let _ = sink.close().await;
    });

    let mut window = Instant::now();
    let mut inputs = 0;
    loop {
        let message = tokio::select! {
            _ = &mut writer => break,
            message = incoming.next() => message,
        };
        let Some(Ok(message)) = message else { break };
        let Message::Text(text) = message else { continue };

        if window.elapsed() >= Duration::from_secs(1) {
            (window, inputs) = (Instant::now(), 0);
        }
        inputs += 1;
        if inputs > MAX_INPUTS_PER_SECOND {
            continue;
        }

        let command = match Input::parse(&text) {
            Some(Input::Join { name, key }) => {
                let Some(name) = clean_name(&name) else { continue };
                Command::Join { viewer, name, account: account(key) }
            }
            Some(Input::Leave) => Command::Leave { viewer },
            Some(Input::Steer { x, y }) => Command::Steer { viewer, x, y },
            Some(Input::Dash) => Command::Dash { viewer },
            Some(Input::Ping { at, seen }) => {
                let _ = outbox.try_send(Message::Text(json!({ "t": "pong", "at": at }).to_string().into()));
                let Some(seen) = seen else { continue };
                Command::Sees { viewer, at: seen / 1000.0 }
            }
            None => continue,
        };
        if GAME.send(command).is_err() {
            break;
        }
    }

    // The game holds the other sender, so drop this one for the writer to end...
    drop(outbox);
    let _ = GAME.send(Command::Close { viewer });
    writer.abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_inputs_with_fractions() {
        assert_eq!(Input::parse(r#"{"t":"steer","x":0.89,"y":-0.45}"#), Some(Input::Steer { x: 0.89, y: -0.45 }));
        assert_eq!(Input::parse(r#"{"t":"ping","at":1234.5}"#), Some(Input::Ping { at: 1234.5, seen: None }));
        assert_eq!(
            Input::parse(r#"{"t":"ping","at":1234.5,"seen":98765.5}"#),
            Some(Input::Ping { at: 1234.5, seen: Some(98765.5) })
        );
        assert_eq!(Input::parse(r#"{"t":"dash"}"#), Some(Input::Dash));
        assert_eq!(Input::parse(r#"{"t":"leave"}"#), Some(Input::Leave));
        assert_eq!(Input::parse(r#"{"t":"steer","x":1}"#), None);
    }
}
