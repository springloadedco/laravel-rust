//! The Rust half of the comparison on /chess: `cargo run -p chess --release --example bench`,
//! beside `php chess/bench/chess.php`. Both search the same positions to the same depths, and
//! their node counts must match, or the engines have drifted apart.

use chess::{Limits, Position, search};

fn main() {
    let positions = [
        ("start", "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", 6),
        ("middlegame", "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1", 5),
        ("endgame", "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", 8),
    ];
    let (mut total_nodes, mut total_seconds) = (0u64, 0f64);

    for (name, fen, depth) in positions {
        let mut position = Position::from_fen(fen).unwrap();
        let outcome = search(&mut position, &Limits { depth, time: None, stop: None }, &mut |_| {});
        let seconds = outcome.elapsed.as_secs_f64();
        let score = outcome.last.map_or(0, |last| last.score);
        total_nodes += outcome.nodes;
        total_seconds += seconds;
        println!(
            "{name:<11} depth {depth}  best {:<5} score {score:>6}  nodes {:>9}  {seconds:>7.3} s  {:>10.0} nodes/s",
            outcome.best.uci(),
            outcome.nodes,
            outcome.nodes as f64 / seconds
        );
    }
    println!("total       nodes {total_nodes}  {total_seconds:.3} s  {:.0} nodes/s", total_nodes as f64 / total_seconds);
}
