//! Crate League, at /league. Car soccer, three a side: PHP against Rust.
//!
//! One task owns every match and steps each one 60 times a second with the rules in the
//! `league-sim` crate. A page gets a snapshot of its match 30 times a second, and runs the same
//! rules, built as WebAssembly, to stay ahead of them. Bots drive every seat nobody has taken.

mod bots;

use std::cmp::Ordering as Order;
use std::collections::{BTreeMap, HashMap, HashSet};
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
use league_sim::{Events, Input, SEATS, TICKS_PER_SECOND, WIRE_SIZE, World, event, team_of};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use self::bots::{Mind, Rng};
use crate::canvas::{MAX_NAME, clean_name, memory};
use crate::game::account;

/// A page gets a snapshot of its match every this many ticks.
const TICKS_PER_SNAPSHOT: u32 = 2;
/// How many messages may wait for a slow connection before it is dropped.
const OUTBOX: usize = 90;
const MAX_MESSAGES_PER_SECOND: u32 = 120;
/// How many people may play at once. Anyone past that watches.
const MAX_PEOPLE: usize = 600;
/// The first byte of a snapshot.
const SNAPSHOT: u8 = 1;
/// The seat number that tells a page it is only watching.
const WATCHING: u8 = u8::MAX;
/// The age of an input that is too old to count from, or that never came.
const NO_INPUT: u8 = u8::MAX;

enum Command {
    Open { viewer: u32, outbox: mpsc::Sender<Message> },
    Close { viewer: u32 },
    Join { viewer: u32, name: String, account: String, team: Option<usize> },
    /// Gives the viewer's seat back to a bot, and leaves it watching.
    Leave { viewer: u32 },
    Drive { viewer: u32, sequence: u16, input: Input },
}

/// One open connection, which watches a match until it joins one.
struct Viewer {
    outbox: mpsc::Sender<Message>,
    room: u32,
    seat: Option<usize>,
    /// The number the page gave its newest input, and how many ticks the match has run since.
    /// With both, the page knows which of its inputs a snapshot already includes. An age of
    /// NO_INPUT means there is no recent input to count from.
    sequence: u16,
    age: u8,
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

struct Seat {
    name: String,
    /// The viewer driving, and the account its goals count for. A bot has neither.
    driver: Option<u32>,
    account: Option<String>,
    mind: Mind,
    /// Goals and assists in this match.
    goals: u16,
    assists: u16,
}

/// One match and who is in it.
struct Room {
    world: World,
    seats: [Seat; SEATS],
}

impl Room {
    fn new(rng: &mut Rng) -> Self {
        let seats = bots::lineup(rng)
            .map(|name| Seat { name, driver: None, account: None, mind: Mind::new(rng), goals: 0, assists: 0 });

        Self { world: World::new(), seats }
    }

    fn people(&self) -> usize {
        self.seats.iter().filter(|seat| seat.driver.is_some()).count()
    }

    /// A seat on a team that a bot is keeping warm.
    fn open_seat(&self, team: usize) -> Option<usize> {
        (0..SEATS).find(|seat| team_of(*seat) == team && self.seats[*seat].driver.is_none())
    }

    fn people_on(&self, team: usize) -> usize {
        (0..SEATS).filter(|seat| team_of(*seat) == team && self.seats[*seat].driver.is_some()).count()
    }

    /// Each seat's name, whether a bot drives it, and its goals and assists.
    fn lineup(&self) -> Value {
        self.seats
            .iter()
            .map(|seat| json!([seat.name, seat.driver.is_none(), seat.goals, seat.assists]))
            .collect()
    }
}

/// What someone has done across every match they played.
#[derive(Default, Serialize, Deserialize)]
struct Account {
    name: String,
    goals: u32,
    assists: u32,
    wins: u32,
}

/// Every goal and every match each team has won, which outlast this process.
#[derive(Default, Serialize, Deserialize)]
struct Tally {
    goals: [u64; 2],
    wins: [u64; 2],
    matches: u64,
}

struct Server {
    rooms: BTreeMap<u32, Room>,
    next_room: u32,
    viewers: HashMap<u32, Viewer>,
    accounts: HashMap<String, Account>,
    tally: Tally,
    rng: Rng,
    /// Messages and bytes sent since the last stats.
    sent: u64,
    bytes: u64,
}

/// What the page shows before its socket connects, refreshed every second.
static SUMMARY: LazyLock<Mutex<Value>> = LazyLock::new(|| Mutex::new(Value::Null));

/// Everyone's goals and wins and the teams' tally, refreshed every second once the league has
/// started, to outlast this process.
static KEPT: Mutex<Option<Value>> = Mutex::new(None);

/// The league's command channel. The first use starts the league.
static LEAGUE: LazyLock<mpsc::UnboundedSender<Command>> = LazyLock::new(|| {
    let (commands, inbox) = mpsc::unbounded_channel();
    tokio::spawn(run(inbox));
    commands
});

static NEXT_VIEWER: AtomicU32 = AtomicU32::new(1);

async fn run(mut inbox: mpsc::UnboundedReceiver<Command>) {
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |since| since.as_nanos() as u64);
    let mut server = Server::new(seed);
    let earlier = crate::snapshot::read("league").await;
    let keeps = earlier.is_some();
    let earlier = earlier.unwrap_or_default();
    server.accounts = HashMap::deserialize(&earlier["accounts"]).unwrap_or_default();
    server.tally = Tally::deserialize(&earlier["tally"]).unwrap_or_default();

    let mut ticker = tokio::time::interval(Duration::from_secs(1) / TICKS_PER_SECOND);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let (mut busy, mut slowest, mut ticks) = (Duration::ZERO, Duration::ZERO, 0u32);
    let mut second = Instant::now();

    loop {
        ticker.tick().await;
        let started = Instant::now();

        while let Ok(command) = inbox.try_recv() {
            server.handle(command);
        }
        server.step();
        ticks += 1;
        if ticks % TICKS_PER_SNAPSHOT == 0 {
            server.send_snapshots();
        }
        server.drop_lagging();

        let elapsed = started.elapsed();
        busy += elapsed;
        slowest = slowest.max(elapsed);

        if second.elapsed() >= Duration::from_secs(1) {
            server.close_empty_rooms();
            let stats = server.stats(busy / ticks, slowest, second.elapsed());
            server.broadcast(&stats);
            *SUMMARY.lock().unwrap() = stats;
            if keeps {
                *KEPT.lock().unwrap() = Some(json!({ "accounts": server.accounts, "tally": server.tally }));
            }
            (busy, slowest, ticks, second) = (Duration::ZERO, Duration::ZERO, 0, Instant::now());
            (server.sent, server.bytes) = (0, 0);
        }
    }
}

impl Server {
    fn new(seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        // There is always a match on, so a new page has one to watch.
        let rooms = BTreeMap::from([(1, Room::new(&mut rng))]);

        Self {
            rooms,
            next_room: 2,
            viewers: HashMap::new(),
            accounts: HashMap::new(),
            tally: Tally::default(),
            rng,
            sent: 0,
            bytes: 0,
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Open { viewer, outbox } => {
                // A new page watches the match with the most people in it...
                let room = self.rooms.iter().max_by_key(|(id, room)| (room.people(), u32::MAX - **id)).map(|(id, _)| *id);
                let Some(room) = room else { return };
                self.viewers.insert(viewer, Viewer { outbox, room, seat: None, sequence: 0, age: NO_INPUT, lagging: false });
                self.greet(viewer);
            }
            Command::Close { viewer } => {
                let Some(Viewer { room, seat: Some(seat), .. }) = self.viewers.remove(&viewer) else { return };
                self.hand_to_bot(room, seat);
            }
            Command::Join { viewer, name, account, team } => self.join(viewer, name, account, team),
            Command::Leave { viewer: id } => {
                let Some(viewer) = self.viewers.get_mut(&id) else { return };
                let Some(seat) = viewer.seat.take() else { return };
                let room = viewer.room;
                (viewer.sequence, viewer.age) = (0, NO_INPUT);
                self.hand_to_bot(room, seat);
                self.greet(id);
            }
            Command::Drive { viewer, sequence, input } => {
                let Some(viewer) = self.viewers.get_mut(&viewer) else { return };
                let Some((seat, room)) = viewer.seat.zip(self.rooms.get_mut(&viewer.room)) else { return };
                room.world.cars[seat].input = input;
                (viewer.sequence, viewer.age) = (sequence, 0);
            }
        }
    }

    /// Seats a viewer on the team it asked for, in the fullest match with room, or in a new match.
    fn join(&mut self, id: u32, name: String, account: String, team: Option<usize>) {
        if self.viewers.get(&id).is_none_or(|viewer| viewer.seat.is_some()) {
            return;
        }

        let found = self.find_seat(team).or_else(|| {
            let people = self.viewers.values().filter(|viewer| viewer.seat.is_some()).count();
            if people >= MAX_PEOPLE {
                return None;
            }
            let room = self.next_room;
            self.next_room += 1;
            self.rooms.insert(room, Room::new(&mut self.rng));
            Some((room, team.unwrap_or_else(|| self.rng.below(2))))
        });
        let Some((room_id, seat)) = found else {
            let viewer = self.viewers.get_mut(&id).expect("checked above");
            self.bytes += viewer.send(Message::Text(json!({ "t": "full" }).to_string().into()));
            self.sent += 1;
            return;
        };

        let room = self.rooms.get_mut(&room_id).expect("found or just made");
        let chair = &mut room.seats[seat];
        (chair.name, chair.driver, chair.account) = (name.clone(), Some(id), Some(account.clone()));
        (chair.goals, chair.assists) = (0, 0);
        room.world.cars[seat].input = Input::default();
        self.accounts.entry(account).or_default().name = name;

        let viewer = self.viewers.get_mut(&id).expect("checked above");
        (viewer.room, viewer.seat, viewer.sequence, viewer.age) = (room_id, Some(seat), 0, NO_INPUT);
        self.greet(id);
        self.announce_seat(room_id, seat, Some(id));
    }

    /// The fullest match with a bot's seat on a team, and that seat. Without a team, it is a seat
    /// on whichever team has fewer people.
    fn find_seat(&mut self, team: Option<usize>) -> Option<(u32, usize)> {
        let coin = self.rng.below(2);
        self.rooms
            .iter()
            .filter_map(|(id, room)| {
                let seat = match team {
                    Some(team) => room.open_seat(team)?,
                    None => {
                        let smaller = match room.people_on(0).cmp(&room.people_on(1)) {
                            Order::Less => 0,
                            Order::Greater => 1,
                            Order::Equal => coin,
                        };
                        room.open_seat(smaller).or_else(|| room.open_seat(1 - smaller))?
                    }
                };
                Some((room.people(), *id, seat))
            })
            .max_by_key(|(people, id, _)| (*people, u32::MAX - *id))
            .map(|(_, id, seat)| (id, seat))
    }

    /// Gives a seat back to a bot when its driver leaves.
    fn hand_to_bot(&mut self, room_id: u32, seat: usize) {
        let Some(room) = self.rooms.get_mut(&room_id) else { return };
        let taken: Vec<&str> = room.seats.iter().map(|seat| seat.name.as_str()).collect();
        let name = bots::substitute(team_of(seat), &taken, &mut self.rng);

        let chair = &mut room.seats[seat];
        (chair.name, chair.driver, chair.account) = (name, None, None);
        chair.mind = Mind::new(&mut self.rng);
        room.world.cars[seat].input = Input::default();
        self.announce_seat(room_id, seat, None);
    }

    /// Tells a match's viewers who is in a seat now, except the viewer who just got a greeting.
    fn announce_seat(&mut self, room_id: u32, seat: usize, except: Option<u32>) {
        let Some(room) = self.rooms.get(&room_id) else { return };
        let chair = &room.seats[seat];
        let message = json!({ "t": "seat", "seat": seat, "name": chair.name, "bot": chair.driver.is_none() });

        let text: Utf8Bytes = message.to_string().into();
        for (id, viewer) in &mut self.viewers {
            if viewer.room == room_id && Some(*id) != except {
                self.bytes += viewer.send(Message::Text(text.clone()));
                self.sent += 1;
            }
        }
    }

    /// Tells a viewer which match it is in, who is in it, and which seat is its own.
    fn greet(&mut self, id: u32) {
        let Some(viewer) = self.viewers.get_mut(&id) else { return };
        let Some(room) = self.rooms.get(&viewer.room) else { return };
        let hello = json!({ "t": "hello", "room": viewer.room, "you": viewer.seat, "seats": room.lineup() });

        self.bytes += viewer.send(Message::Text(hello.to_string().into()));
        self.sent += 1;
    }

    /// Advances every match a tick, with the bots driving the seats nobody has taken.
    fn step(&mut self) {
        let mut news: Vec<(u32, Events)> = Vec::new();

        for (id, room) in &mut self.rooms {
            for (seat, chair) in room.seats.iter_mut().enumerate() {
                if chair.driver.is_none()
                    && let Some(input) = chair.mind.drive(&room.world, seat, &mut self.rng)
                {
                    room.world.cars[seat].input = input;
                }
            }
            let events = room.world.step();
            if events.has(event::GOAL | event::GOAL << 1 | event::OVER | event::NEW_MATCH) {
                news.push((*id, events));
            }
        }
        for viewer in self.viewers.values_mut() {
            viewer.age = viewer.age.saturating_add(1);
        }

        for (room, events) in news {
            self.announce(room, events);
        }
    }

    /// Counts a match's goals and its result, and tells its viewers.
    fn announce(&mut self, room_id: u32, events: Events) {
        let Some(room) = self.rooms.get_mut(&room_id) else { return };
        let mut messages: Vec<Value> = Vec::new();

        for team in 0..2 {
            if !events.has(event::GOAL << team) {
                continue;
            }
            self.tally.goals[team] += 1;
            for (seat, scored) in [(events.scorer, true), (events.assist, false)] {
                let Some(seat) = seat else { continue };
                let chair = &mut room.seats[seat];
                let mut nobody = Account::default();
                let account = chair.account.as_ref().and_then(|account| self.accounts.get_mut(account)).unwrap_or(&mut nobody);
                if scored {
                    chair.goals += 1;
                    account.goals += 1;
                } else {
                    chair.assists += 1;
                    account.assists += 1;
                }
            }
            messages.push(json!({
                "t": "goal",
                "team": team,
                "scorer": events.scorer,
                "assist": events.assist,
                "score": room.world.score,
                "speed": room.world.ball.velocity.length().round(),
            }));
        }

        if events.has(event::OVER) {
            let [first, second] = room.world.score;
            let winner = match first.cmp(&second) {
                Order::Greater => Some(0),
                Order::Less => Some(1),
                Order::Equal => None,
            };
            self.tally.matches += 1;
            if let Some(team) = winner {
                self.tally.wins[team] += 1;
                let winners = room.seats.iter().enumerate().filter(|(seat, _)| team_of(*seat) == team);
                for account in winners.filter_map(|(_, chair)| chair.account.as_ref()) {
                    if let Some(account) = self.accounts.get_mut(account) {
                        account.wins += 1;
                    }
                }
            }
            messages.push(json!({ "t": "over", "score": room.world.score, "winner": winner, "seats": room.lineup() }));
        }

        if events.has(event::NEW_MATCH) {
            for chair in &mut room.seats {
                (chair.goals, chair.assists) = (0, 0);
            }
            messages.push(json!({ "t": "match", "seats": room.lineup() }));
        }

        for message in messages {
            let text: Utf8Bytes = message.to_string().into();
            for viewer in self.viewers.values_mut().filter(|viewer| viewer.room == room_id) {
                self.bytes += viewer.send(Message::Text(text.clone()));
                self.sent += 1;
            }
        }
    }

    fn broadcast(&mut self, message: &Value) {
        let text: Utf8Bytes = message.to_string().into();
        for viewer in self.viewers.values_mut() {
            self.bytes += viewer.send(Message::Text(text.clone()));
            self.sent += 1;
        }
    }

    /// Sends each viewer its whole match.
    ///
    /// A snapshot is binary: a `SNAPSHOT` byte, the number of the viewer's newest input the
    /// server has (u16, little-endian), how many ticks the match has run since that input
    /// arrived (u8, or `NO_INPUT`), the viewer's seat or `WATCHING` (u8), and then the match as
    /// `World::to_bytes` writes it. The page hands those last bytes to the same Rust code.
    fn send_snapshots(&mut self) {
        let worlds: HashMap<u32, [u8; WIRE_SIZE]> = self.rooms.iter().map(|(id, room)| (*id, room.world.to_bytes())).collect();
        let mut frame: Vec<u8> = Vec::with_capacity(5 + WIRE_SIZE);

        for viewer in self.viewers.values_mut() {
            let Some(world) = worlds.get(&viewer.room) else { continue };

            frame.clear();
            frame.push(SNAPSHOT);
            frame.extend_from_slice(&viewer.sequence.to_le_bytes());
            frame.push(viewer.age);
            frame.push(viewer.seat.map_or(WATCHING, |seat| seat as u8));
            frame.extend_from_slice(world);

            self.bytes += viewer.send(Message::Binary(frame.clone().into()));
            self.sent += 1;
        }
    }

    /// Disconnects each viewer that fell too far behind. Its page connects again and starts over.
    fn drop_lagging(&mut self) {
        let lagging: Vec<u32> = self.viewers.iter().filter(|(_, viewer)| viewer.lagging).map(|(id, _)| *id).collect();

        for viewer in lagging {
            self.handle(Command::Close { viewer });
        }
    }

    /// Ends the matches nobody is playing or watching, but always leaves one on.
    fn close_empty_rooms(&mut self) {
        let watched: HashSet<u32> = self.viewers.values().map(|viewer| viewer.room).collect();
        let first = self.rooms.keys().next().copied();

        self.rooms.retain(|id, _| watched.contains(id) || Some(*id) == first);
    }

    fn stats(&self, tick: Duration, slowest: Duration, over: Duration) -> Value {
        let people = self.viewers.values().filter(|viewer| viewer.seat.is_some()).count();

        let mut scorers: Vec<&Account> =
            self.accounts.values().filter(|account| account.goals + account.assists + account.wins > 0).collect();
        scorers.sort_by_key(|account| std::cmp::Reverse((account.goals, account.assists, account.wins)));
        let leaders: Vec<Value> = scorers
            .iter()
            .take(10)
            .map(|account| json!([account.name, account.goals, account.assists, account.wins]))
            .collect();

        json!({
            "t": "stats",
            "people": people,
            "bots": self.rooms.len() * SEATS - people,
            "watching": self.viewers.len() - people,
            "matches": self.rooms.len(),
            "goals": self.tally.goals,
            "wins": self.tally.wins,
            "played": self.tally.matches,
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

    json!({ "people": summary.get("people"), "matches": summary.get("matches") })
}

/// Everyone's goals and wins and the teams' tally, or `None` before the league has started or
/// when it started without the earlier ones.
pub fn kept() -> Option<Value> {
    KEPT.lock().unwrap().clone()
}

pub async fn show() -> Page {
    // Start the league, if this is the first visit...
    LazyLock::force(&LEAGUE);
    let summary = SUMMARY.lock().unwrap().clone();

    head::merge(
        Head::new()
            .exact_title("Crate League · Laravel Rust")
            .og_title("Crate League: car soccer, PHP vs Rust")
            .description("Three-a-side car soccer in your browser. Pick PHP or Rust. The rules run on the server and, as WebAssembly, on your device.")
            .canonical()
            .meta("og:url", laravel::url::to("/league"))
            .og_image(OgImage::new("/crate-league.png?v=3").mime(ImageType::Png).size(2400, 1260).alt("Kickoff in Crate League, with PHP's half of the pitch in gray and Rust's in blossom")),
    );

    inertia::render("League", props! { "maxName" => MAX_NAME, "summary" => summary })
}

pub async fn connect(ws: WebSocketUpgrade, request: Request) -> laravel::Result<Response> {
    rate_limit::attempt(&format!("league-sockets:{}", request.ip()), Limit::per_minute(60)).await??;

    Ok(ws.on_upgrade(|socket| async move {
        let _open = crate::load::Open::begin();
        play(socket).await
    }))
}

/// What a page sends as text. Its driving comes as binary: the input's number (u16,
/// little-endian), then the input as `Input::to_bytes` writes it.
///
/// A struct with every field, because the framework turns on serde_json's `arbitrary_precision`,
/// and with it a tagged enum cannot read a fraction such as 0.5.
#[derive(Deserialize)]
struct Fields {
    t: String,
    name: Option<String>,
    key: Option<String>,
    team: Option<u8>,
    at: Option<f64>,
}

async fn play(socket: WebSocket) {
    let viewer = NEXT_VIEWER.fetch_add(1, Ordering::Relaxed);
    let (outbox, mut outgoing) = mpsc::channel::<Message>(OUTBOX);
    if LEAGUE.send(Command::Open { viewer, outbox: outbox.clone() }).is_err() {
        return;
    }

    let (mut sink, mut incoming) = socket.split();
    // The writer ends once the league drops this viewer, which closes the socket...
    let mut writer = tokio::spawn(async move {
        while let Some(message) = outgoing.recv().await {
            if sink.send(message).await.is_err() {
                return;
            }
        }
        let _ = sink.close().await;
    });

    let mut window = Instant::now();
    let mut messages = 0;
    loop {
        let message = tokio::select! {
            _ = &mut writer => break,
            message = incoming.next() => message,
        };
        let Some(Ok(message)) = message else { break };

        if window.elapsed() >= Duration::from_secs(1) {
            (window, messages) = (Instant::now(), 0);
        }
        messages += 1;
        if messages > MAX_MESSAGES_PER_SECOND {
            continue;
        }

        let command = match message {
            Message::Binary(bytes) => {
                let Ok([low, high, flags, a, b]) = <[u8; 5]>::try_from(bytes.as_ref()) else { continue };
                Command::Drive { viewer, sequence: u16::from_le_bytes([low, high]), input: Input::from_bytes([flags, a, b]) }
            }
            Message::Text(text) => {
                let Ok(fields) = serde_json::from_str::<Fields>(&text) else { continue };
                match (fields.t.as_str(), fields.name, fields.at) {
                    ("join", Some(name), _) => {
                        let Some(name) = clean_name(&name) else { continue };
                        let team = fields.team.map(usize::from).filter(|team| *team < 2);
                        Command::Join { viewer, name, account: account(fields.key), team }
                    }
                    ("leave", _, _) => Command::Leave { viewer },
                    ("ping", _, Some(at)) => {
                        let _ = outbox.try_send(Message::Text(json!({ "t": "pong", "at": at }).to_string().into()));
                        continue;
                    }
                    _ => continue,
                }
            }
            _ => continue,
        };
        if LEAGUE.send(command).is_err() {
            break;
        }
    }

    // The league holds the other sender, so drop this one for the writer to end...
    drop(outbox);
    let _ = LEAGUE.send(Command::Close { viewer });
    writer.abort();
}
