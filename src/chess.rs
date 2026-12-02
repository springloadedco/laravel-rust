//! Chess, at /chess. You play the server, and while it thinks the page watches its search.
//!
//! The engine is the `chess` crate, and `chess/bench/chess.php` is the same engine in PHP, line for
//! line: to the same depth the two visit the same positions in the same order. So the page can say
//! what PHP would have found in the same time without running PHP. It takes the share of the
//! positions PHP gets through in the time Rust takes, and the deepest search that fits in them.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use chess::{BLACK, WHITE, Event as Searching, Iteration, Limits, Move, Position, Status, mate_in, search};
use laravel::head::{self, Head, ImageType, OgImage};
use laravel::http::Request;
use laravel::http::sse::{Event, EventStream};
use laravel::inertia::{self, Page, props};
use laravel::rate_limit::{self, Limit};
use serde_json::{Value, json};
use tokio::sync::{Semaphore, SemaphorePermit, broadcast, mpsc};

/// How long the server thinks about each move.
const THINK: Duration = Duration::from_millis(1000);
/// How many positions PHP searches for each one Rust does, measured with `cargo run -p chess
/// --release --example bench` and `php -d opcache.enable_cli=1 -d opcache.jit=tracing
/// chess/bench/chess.php` on the same 4-core machine: 4.3 million a second against 470 thousand,
/// with PHP 8.4's JIT on. Both searched the same 1,409,306 positions.
const PHP_SHARE: f64 = 0.11;
/// Those two measurements, for the page to quote.
const RUST_RATE: u64 = 4_300_000;
const PHP_RATE: u64 = 470_000;
/// The longest game the server will replay, in half-moves.
const MAX_PLIES: usize = 600;
/// How often the page hears how many positions the search has visited.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

struct Board {
    /// One search at a time, so it never takes more than one core from the games.
    thinking: Semaphore,
    waiting: AtomicU64,
    moves: AtomicU64,
    positions: AtomicU64,
}

static BOARD: LazyLock<Board> =
    LazyLock::new(|| Board { thinking: Semaphore::new(1), waiting: AtomicU64::new(0), moves: AtomicU64::new(0), positions: AtomicU64::new(0) });

/// How many moves the server has played, and how many positions it searched for them, for the gallery.
pub fn glance() -> Value {
    json!({ "moves": BOARD.moves.load(Ordering::Relaxed), "positions": BOARD.positions.load(Ordering::Relaxed) })
}

/// The moves played and positions searched, and the match's score, which outlast this process.
pub fn kept() -> Value {
    json!({ "moves": BOARD.moves.load(Ordering::Relaxed), "positions": BOARD.positions.load(Ordering::Relaxed), "match": tally() })
}

pub fn restore(kept: &Value) {
    MATCH.rust.fetch_add(kept["match"]["rust"].as_u64().unwrap_or(0), Ordering::Relaxed);
    MATCH.php.fetch_add(kept["match"]["php"].as_u64().unwrap_or(0), Ordering::Relaxed);
    MATCH.draws.fetch_add(kept["match"]["draws"].as_u64().unwrap_or(0), Ordering::Relaxed);
    BOARD.moves.fetch_add(kept["moves"].as_u64().unwrap_or(0), Ordering::Relaxed);
    BOARD.positions.fetch_add(kept["positions"].as_u64().unwrap_or(0), Ordering::Relaxed);
}

pub async fn show() -> Page {
    head::merge(
        Head::new()
            .exact_title("Chess · Laravel Rust")
            .og_title("Chess: play the server, watch it think")
            .description("Play chess against Laravel Rust and watch it search millions of positions a move, beside how far the same engine in PHP gets in the same second.")
            .canonical()
            .meta("og:url", laravel::url::to("/chess"))
            .og_image(OgImage::new("/chess.png?v=1").mime(ImageType::Png).size(2400, 1260).alt("Chess on Laravel Rust: a board after 1.e4 d5, and how many positions Rust and PHP searched for that reply in the same second")),
    );

    let mut start = Position::start();
    inertia::render(
        "Chess",
        props! {
            "placement" => start.placement(),
            "legal" => legal(&mut start),
            "thinkMillis" => THINK.as_millis() as u64,
            "rustRate" => RUST_RATE,
            "phpRate" => PHP_RATE,
            "phpShare" => PHP_SHARE,
        },
    )
}

fn legal(position: &mut Position) -> Vec<String> {
    position.legal_moves().into_iter().map(Move::uci).collect()
}

fn status(position: &mut Position) -> &'static str {
    match position.status() {
        Status::Playing if position.in_check() => "check",
        Status::Playing => "playing",
        Status::Checkmate => "checkmate",
        Status::Stalemate => "stalemate",
        Status::Repetition => "repetition",
        Status::FiftyMoves => "fifty-moves",
        Status::InsufficientMaterial => "insufficient-material",
    }
}

/// Moves written the way people write them, played out from `position` and taken back again.
fn written(position: &mut Position, line: &[Move]) -> Vec<String> {
    let mut text = Vec::with_capacity(line.len());
    for &mv in line {
        text.push(position.san(mv));
        position.make(mv);
    }
    for _ in line {
        position.unmake();
    }
    text
}

/// A score from white's side, in pawns, and the mate it promises, if any.
fn score(score: i32, side: i8) -> Value {
    let white = if side == BLACK { -score } else { score };
    json!({ "pawns": f64::from(white) / 100.0, "mate": mate_in(white) })
}

#[laravel::query]
struct Thinking {
    /// The game so far, as UCI moves separated by spaces.
    moves: Option<String>,
}

/// Stops the search when the page stops listening, since nothing can abort a blocking closure.
struct StopOnDrop(Arc<AtomicBool>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Counts a page as waiting for its turn to search until it gets it or leaves.
struct Waiting;

impl Waiting {
    fn begin() -> Self {
        BOARD.waiting.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        BOARD.waiting.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Replay the game, then find the server's move, telling the page about the search as it goes.
pub async fn think(request: Request) -> laravel::Result<EventStream> {
    rate_limit::attempt(&format!("chess:{}", request.ip()), Limit::per_second(2)).await??;

    let moves = request.query::<Thinking>().await?.moves.unwrap_or_default();
    let moves: Vec<&str> = moves.split_whitespace().collect();
    laravel::abort_unless(moves.len() <= MAX_PLIES, 422)?;

    let mut position = Position::start();
    let mut last = None;
    for text in &moves {
        let mv = position.parse_uci(text);
        laravel::abort_unless(mv.is_some(), 422)?;
        let mv = mv.unwrap();
        last = Some(position.san(mv));
        position.make(mv);
    }

    Ok(EventStream::channel(async move |sse| {
        let now = status(&mut position);
        sse.send(Event::new("position", json!({ "placement": position.placement(), "san": last, "status": now }).to_string())).await?;
        if !matches!(now, "playing" | "check") {
            return Ok(());
        }

        let permit = match BOARD.thinking.try_acquire() {
            Ok(permit) => permit,
            Err(_) => {
                let _waiting = Waiting::begin();
                sse.send(Event::new("queued", json!({ "ahead": BOARD.waiting.load(Ordering::Relaxed) }).to_string())).await?;
                BOARD.thinking.acquire().await.expect("the semaphore is never closed")
            }
        };

        let stop = Arc::new(AtomicBool::new(false));
        let _stop_on_drop = StopOnDrop(stop.clone());
        let (progress, mut heard) = mpsc::unbounded_channel::<Value>();
        let side = position.side;

        let searching = laravel::task::spawn_blocking({
            let stop = stop.clone();
            let mut position = position.clone();
            move || {
                let started = Instant::now();
                let mut told = started;
                let limits = Limits { depth: 63, time: Some(THINK), stop: Some(&stop) };
                let mut copy = position.clone();
                let outcome = search(&mut position, &limits, &mut |event| match event {
                    Searching::Nodes(nodes) if told.elapsed() >= PROGRESS_EVERY => {
                        told = Instant::now();
                        let _ = progress.send(json!({ "event": "nodes", "nodes": nodes, "millis": started.elapsed().as_millis() as u64 }));
                    }
                    Searching::Nodes(_) => {}
                    Searching::Iteration(iteration) => {
                        let _ = progress.send(json!({
                            "event": "depth",
                            "depth": iteration.depth,
                            "nodes": iteration.nodes,
                            "millis": iteration.elapsed.as_millis() as u64,
                            "score": score(iteration.score, side),
                            "line": written(&mut copy, &iteration.line),
                        }));
                    }
                });
                (outcome, copy)
            }
        });

        // Everything the search says, until it ends and drops its half of the channel...
        while let Some(said) = heard.recv().await {
            let name = said["event"].as_str().unwrap_or("nodes").to_string();
            sse.send(Event::new(name, said.to_string())).await?;
        }
        let (outcome, mut copy) = searching.await.map_err(|error| laravel::Error::msg(error.to_string()))?;
        drop(permit);

        BOARD.moves.fetch_add(1, Ordering::Relaxed);
        BOARD.positions.fetch_add(outcome.nodes, Ordering::Relaxed);

        let php = php(&mut copy, &outcome.iterations, outcome.nodes, outcome.elapsed);
        let san = position.san(outcome.best);
        position.make(outcome.best);
        let after = status(&mut position);

        sse.send(Event::new(
            "move",
            json!({
                "uci": outcome.best.uci(),
                "san": san,
                "placement": position.placement(),
                "legal": legal(&mut position),
                "status": after,
                "nodes": outcome.nodes,
                "millis": outcome.elapsed.as_millis() as u64,
                "depth": outcome.last.as_ref().map(|last| last.depth),
                "php": php,
            })
            .to_string(),
        ))
        .await?;

        Ok(())
    }))
}

/// What the same engine in PHP would have found in the same time: the deepest search that fits in
/// PHP's share of the positions Rust visited. Because both visit the same positions in the same
/// order, that's the depth PHP's own search would have finished, and the move it would have played.
/// When the whole search would have fit in PHP's second too, as a quick mate does, PHP finishes it.
fn php(position: &mut Position, iterations: &[Iteration], nodes: u64, elapsed: Duration) -> Value {
    let php_elapsed = elapsed.div_f64(PHP_SHARE);
    let (budget, millis) = if php_elapsed <= THINK { (nodes, php_elapsed) } else { ((nodes as f64 * PHP_SHARE) as u64, THINK) };
    let reached = iterations.iter().take_while(|iteration| iteration.nodes <= budget).last();

    json!({
        "nodes": budget,
        "millis": millis.as_millis() as u64,
        "depth": reached.map(|iteration| iteration.depth),
        "san": reached.and_then(|iteration| iteration.line.first()).map(|&mv| position.san(mv)),
    })
}

// The match: Rust against PHP, while nobody is playing. One game for every open page, played only
// while a page is watching, and paused whenever someone asks the server for a move, so it never
// takes the core from a person.

/// The positions each match starts from, so the games differ, with Rust taking white and black in
/// turn. An odd count, so every opening comes round with Rust on both sides.
const OPENINGS: [(&str, &str); 9] = [
    ("Italian Game", "e2e4 e7e5 g1f3 b8c6 f1c4"),
    ("Sicilian Defence", "e2e4 c7c5"),
    ("Queen's Gambit", "d2d4 d7d5 c2c4"),
    ("French Defence", "e2e4 e7e6 d2d4 d7d5"),
    ("Ruy Lopez", "e2e4 e7e5 g1f3 b8c6 f1b5"),
    ("King's Indian Defence", "d2d4 g8f6 c2c4 g7g6"),
    ("Caro-Kann Defence", "e2e4 c7c6 d2d4 d7d5"),
    ("English Opening", "c2c4 e7e5"),
    ("Scandinavian Defence", "e2e4 d7d5"),
];
/// How long a move stays on the board before the next search starts.
const BETWEEN_MOVES: Duration = Duration::from_millis(1200);
/// How long a finished game stays on the board before the next one.
const BETWEEN_GAMES: Duration = Duration::from_secs(8);
/// A match this long is called a draw, in half-moves.
const MATCH_PLIES: usize = 300;

struct Match {
    /// The match as JSON, every time it changes.
    feed: broadcast::Sender<Arc<str>>,
    /// The latest of those, for a page that's just arrived.
    latest: Mutex<Arc<str>>,
    rust: AtomicU64,
    php: AtomicU64,
    draws: AtomicU64,
}

static MATCH: LazyLock<Match> = LazyLock::new(|| {
    laravel::task::spawn(referee());

    Match { feed: broadcast::channel(64).0, latest: Mutex::new(Arc::from("null")), rust: AtomicU64::new(0), php: AtomicU64::new(0), draws: AtomicU64::new(0) }
});

/// The match's score, which outlasts this process.
fn tally() -> Value {
    json!({ "rust": MATCH.rust.load(Ordering::Relaxed), "php": MATCH.php.load(Ordering::Relaxed), "draws": MATCH.draws.load(Ordering::Relaxed) })
}

/// One side's search, as the page shows it.
#[derive(Default, Clone, serde::Serialize)]
struct Seen {
    nodes: u64,
    millis: u64,
    depth: Option<u32>,
    score: Option<Value>,
    line: Vec<String>,
    /// The move it played, once it has.
    san: Option<String>,
}

/// One game of the match, as the referee plays it.
struct Game {
    number: u64,
    opening: &'static str,
    rust: i8,
    position: Position,
    sans: Vec<String>,
    last: Option<String>,
    /// Who is searching: "rust" or "php".
    turn: Option<&'static str>,
    paused: bool,
    seen: [Seen; 2],
    result: Option<&'static str>,
}

impl Game {
    fn new(number: u64) -> Self {
        let (opening, moves) = OPENINGS[(number as usize) % OPENINGS.len()];
        let mut game = Self {
            number,
            opening,
            rust: if number % 2 == 0 { WHITE } else { BLACK },
            position: Position::start(),
            sans: Vec::new(),
            last: None,
            turn: None,
            paused: false,
            seen: [Seen::default(), Seen::default()],
            result: None,
        };
        for text in moves.split_whitespace() {
            let mv = game.position.parse_uci(text).expect("the openings are legal");
            game.sans.push(game.position.san(mv));
            game.last = Some(mv.uci());
            game.position.make(mv);
        }
        game
    }

    fn is_rusts_turn(&self) -> bool {
        self.position.side == self.rust
    }

    /// Tell every page, and keep it for the next one to arrive.
    fn tell(&mut self) {
        let now = status(&mut self.position);
        let text: Arc<str> = Arc::from(
            json!({
                "number": self.number,
                "opening": self.opening,
                "rust": if self.rust == BLACK { "b" } else { "w" },
                "placement": self.position.placement(),
                "sans": self.sans,
                "last": self.last,
                "status": now,
                "turn": self.turn,
                "paused": self.paused,
                "seen": { "rust": self.seen[0], "php": self.seen[1] },
                "result": self.result,
                "tally": tally(),
            })
            .to_string(),
        );
        let mut latest = MATCH.latest.lock().unwrap();
        *latest = text.clone();
        let _ = MATCH.feed.send(text);
    }
}

/// Play the match, one move at a time, while anyone watches.
async fn referee() {
    let mut game = Game::new(MATCH.rust.load(Ordering::Relaxed) + MATCH.php.load(Ordering::Relaxed) + MATCH.draws.load(Ordering::Relaxed));
    game.tell();
    loop {
        if MATCH.feed.receiver_count() == 0 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        }

        if game.result.is_some() {
            tokio::time::sleep(BETWEEN_GAMES).await;
            game = Game::new(game.number + 1);
            game.tell();
            continue;
        }

        tokio::time::sleep(BETWEEN_MOVES).await;
        let Ok(permit) = BOARD.thinking.try_acquire() else {
            if !game.paused {
                game.paused = true;
                game.tell();
            }
            continue;
        };
        game.paused = false;
        if !play(&mut game, permit).await {
            game.turn = None;
            game.paused = true;
            game.tell();
        }
    }
}

/// Search and play one move of the match, or give up when someone needs the core or nobody's
/// watching any more. PHP's move is the same engine stopped after PHP's share of the second, which
/// is how many positions PHP 8.4 gets through in it, played out over the whole second.
async fn play(game: &mut Game, permit: SemaphorePermit<'static>) -> bool {
    let is_rust = game.is_rusts_turn();
    let lane = usize::from(!is_rust);
    let (time, pace) = if is_rust { (THINK, 1.0) } else { (THINK.mul_f64(PHP_SHARE), PHP_SHARE) };
    game.turn = Some(if is_rust { "rust" } else { "php" });
    game.seen[lane] = Seen::default();
    game.tell();

    let side = game.position.side;
    let (progress, mut heard) = mpsc::unbounded_channel::<(Duration, Seen)>();
    let searching = laravel::task::spawn_blocking({
        let mut position = game.position.clone();
        move || {
            let stop = AtomicBool::new(false);
            let started = Instant::now();
            let mut told = started;
            let mut copy = position.clone();
            let mut seen = Seen::default();
            let limits = Limits { depth: 63, time: Some(time), stop: Some(&stop) };
            let outcome = search(&mut position, &limits, &mut |event| match event {
                Searching::Nodes(nodes) => {
                    if BOARD.waiting.load(Ordering::Relaxed) > 0 || MATCH.feed.receiver_count() == 0 {
                        stop.store(true, Ordering::Relaxed);
                    }
                    if told.elapsed() >= PROGRESS_EVERY.mul_f64(pace) {
                        told = Instant::now();
                        seen.nodes = nodes;
                        let _ = progress.send((started.elapsed(), seen.clone()));
                    }
                }
                Searching::Iteration(iteration) => {
                    seen.nodes = iteration.nodes;
                    seen.depth = Some(iteration.depth);
                    seen.score = Some(score(iteration.score, side));
                    seen.line = written(&mut copy, &iteration.line);
                    let _ = progress.send((iteration.elapsed, seen.clone()));
                }
            });
            drop(permit);
            (stop.load(Ordering::Relaxed), outcome)
        }
    });

    // Rust's search is shown as it happens. PHP's is over in a tenth of the time, then played back
    // at PHP's speed.
    let shown = Instant::now();
    while let Some((elapsed, mut seen)) = heard.recv().await {
        let at = elapsed.div_f64(pace);
        tokio::time::sleep(at.saturating_sub(shown.elapsed())).await;
        seen.millis = at.as_millis() as u64;
        game.seen[lane] = seen;
        game.tell();
    }
    let Ok((stopped, outcome)) = searching.await else { return false };
    if stopped {
        return false;
    }

    let san = game.position.san(outcome.best);
    let seen = &mut game.seen[lane];
    seen.nodes = outcome.nodes;
    seen.millis = outcome.elapsed.div_f64(pace).as_millis() as u64;
    seen.san = Some(san.clone());
    game.position.make(outcome.best);
    game.sans.push(san);
    game.last = Some(outcome.best.uci());
    game.turn = None;

    let now = status(&mut game.position);
    if now == "checkmate" {
        let rust_won = game.position.side != game.rust;
        game.result = Some(if rust_won { "rust" } else { "php" });
        if rust_won { &MATCH.rust } else { &MATCH.php }.fetch_add(1, Ordering::Relaxed);
    } else if !matches!(now, "playing" | "check") || game.sans.len() >= MATCH_PLIES {
        game.result = Some("draw");
        MATCH.draws.fetch_add(1, Ordering::Relaxed);
    }
    game.tell();
    true
}

/// The match as it stands, then every change to it, for as long as the page watches.
pub async fn watch() -> EventStream {
    EventStream::channel(async move |sse| {
        loop {
            let (now, mut feed) = {
                let latest = MATCH.latest.lock().unwrap();
                (latest.clone(), MATCH.feed.subscribe())
            };
            if &*now != "null" {
                sse.send(Event::new("match", &*now)).await?;
            }
            loop {
                match feed.recv().await {
                    Ok(text) => sse.send(Event::new("match", &*text)).await?,
                    Err(broadcast::error::RecvError::Lagged(_)) => break,
                    Err(broadcast::error::RecvError::Closed) => return Ok(()),
                }
            }
        }
    })
    .without_end_event()
}
