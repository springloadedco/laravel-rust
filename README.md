# Crab Tag · Laravel for Rust

A multiplayer game of tag built on [Laravel for Rust](https://crates.io/crates/laravel-rust) 0.1.1 with Inertia + React, by [Springloaded](https://springloaded.co). A few players hatch as crabs, a crab that touches an artisan turns them into a crab, and the round ends when nobody is left to pinch or after 90 seconds. It works with a keyboard, a mouse, or a thumb.

One process runs the whole game. A single task steps the arena 60 times a second, and each player gets a binary snapshot of what is near them 30 times a second over a WebSocket. Bots named after Laravel packages keep at least 12 players in the arena.

```sh
cp .env.example .env
cargo run -- key:generate
npm install && npm run build   # or `npm run dev` for hot reload
cargo run -- serve
```

## Where things are

- Routes: `src/main.rs`
- The rules, with no I/O, and their tests: `src/game/sim.rs`
- The bots: `src/game/bots.rs`
- The game loop, the WebSocket, and the snapshot format: `src/game/mod.rs`
- The page and its HUD: `resources/js/pages/Game.tsx`, `resources/js/game/components`
- The client's socket, prediction, and interpolation: `resources/js/game/game.ts`
- Drawing and controls: `resources/js/game/renderer.ts`, `resources/js/game/controls.ts`

An earlier demo, a shared pixel canvas over server-sent events, is still at `/canvas` (`src/canvas.rs`, `resources/js/pages/Canvas.tsx`).

## How it stays smooth

The server decides everything: where players are, who got pinched, and the score. The page moves your own player right away and corrects toward the server's position a little with each snapshot, and it draws everyone else 85 ms in the past, between two snapshots.

A snapshot is 18 bytes plus 7 bytes for each player in view. A player sends only where they are steering and when they dash.

## How much one process handles

Measured with a release build on a 2-core sandbox, with the load generator on the same machine. Up to 600 people play at once, and anyone past that watches until a place opens.

| Players | Time to step the game | CPU    | Memory |
| ------- | --------------------- | ------ | ------ |
| 100     | 0.1 ms                | 5% of one core  | 37 MB  |
| 300     | 0.4 ms                | 13% of one core | not measured |
| 600     | 1.0 ms                | 28% of one core | 125 MB |

A step has 16.7 ms before the next one is due.

## Laravel Cloud

- Build command: `npm ci && npm run build && cargo build --release`
- Start command: `hello serve`
- Environment: `APP_KEY` (from `hello key:generate`), `APP_ENV=production`, `APP_DEBUG=false`, and `APP_URL` set to the site's address
- Scaling: one replica, because the game lives in the process's memory. A deploy starts a new game.

Requires Rust 1.99+.
