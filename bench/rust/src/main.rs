//! The Rust side of the Rust-vs-PHP benchmark: the same three routes as `bench/php`.

use std::process::ExitCode;

use laravel::prelude::*;
use serde_json::json;

/// Counts the primes below `n` by trial division: the same loop as the PHP app's `/work`.
fn primes_below(n: u64) -> u64 {
    let mut count = 0;
    for i in 2..n {
        let mut prime = true;
        let mut d = 2;
        while d * d <= i {
            if i % d == 0 {
                prime = false;
                break;
            }
            d += 1;
        }
        count += prime as u64;
    }
    count
}

/// What the whole container uses, as its cgroup counts it.
fn memory() -> serde_json::Value {
    let read = |path: &str| std::fs::read_to_string(path).ok().and_then(|s| s.trim().parse::<u64>().ok());
    json!({ "current": read("/sys/fs/cgroup/memory.current"), "peak": read("/sys/fs/cgroup/memory.peak") })
}

fn routes(route: &mut Router) {
    route.get("/", async || Json(json!({ "framework": "rust", "hello": "world" })));
    route.get("/work", async || Json(json!({ "framework": "rust", "primes": primes_below(20_000) })));
    route.get("/memory", async || Json(json!({ "framework": "rust", "memory": memory() })));
}

fn main() -> ExitCode {
    Application::configure().with_routing(|routing, _| { routing.routes(routes); }).run()
}
