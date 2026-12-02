//! Chess, at /chess. You play the server, and while it thinks the page watches its search.
//!
//! The engine is the `chess` crate, and `chess/bench/chess.php` is the same engine in PHP, line for
//! line: to the same depth the two visit the same positions in the same order. So the page can say
//! what PHP would have found in the same time without running PHP. It takes the share of the
//! positions PHP gets through in the time Rust takes, and the deepest search that fits in them.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use chess::{BLACK, Event as Searching, Iteration, Limits, Move, Position, Status, mate_in, search};
use laravel::head::{self, Head, ImageType, OgImage};
use laravel::http::Request;
use laravel::http::sse::{Event, EventStream};
use laravel::inertia::{self, Page, props};
use laravel::rate_limit::{self, Limit};
use serde_json::{Value, json};
use tokio::sync::{Semaphore, mpsc};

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

/// The moves played and positions searched, which outlast this process.
pub fn kept() -> Value {
    glance()
}

pub fn restore(kept: &Value) {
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
