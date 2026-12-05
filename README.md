# Laravel Rust

Exhibits built on [Laravel Rust](https://crates.io/crates/laravel-rust) 0.1.1 with Inertia + React, by [Springloaded](https://springloaded.co). Each shows something Laravel Rust makes cheap, built in or the default. One process runs all of them.

- **A server just for you** (`/server`): every visit boots a whole new copy of the app, which answers that one request and exits.
- **Sand** (`/sand`): one world of falling sand that everyone pours into. The server and the page step it with the same Rust.
- **Crab Tag** (`/tag`): a few players hatch as crabs, a crab that touches an artisan turns them into a crab, and the round ends when nobody is left to pinch or after 90 seconds.
- **Crate League** (`/league`): car soccer, three a side, PHP against Rust. Bots drive every seat nobody has taken, and a new match opens whenever the others are full.
- **Pixel canvas** (`/canvas`): a canvas everyone paints on, over server-sent events.
- **Chess** (`/chess`): play the server, and watch it search beside the same engine in PHP.
- **Cratecraft** (`/cratecraft`): one world of blocks everyone builds in, with sand and water that fall and flow through it. The server and the page step all million cells with the same Rust.
- **Wake race** (`/wake`): three sleeping Laravel apps on Laravel Cloud, one in Rust and two in PHP, woken at the same moment by anyone who presses the button.

The gallery at `/` (`src/home.rs`, `resources/js/pages/Home.tsx`) shows a live number from each, on a request that stays open. The running totals, such as servers booted, strokes poured, requests answered, everyone's pixels on the canvas and both games' scores, outlast deploys: `src/snapshot.rs` reads them at boot from the Laravel Cloud Object Storage bucket attached as the `snapshots` disk, and writes them every 30 seconds and as the process stops. Without that disk they start from zero. Links between the pages are Inertia visits, so moving between exhibits doesn't reload the document.

```sh
cp .env.example .env
cargo run -- key:generate
npm install && npm run build   # or `npm run dev` for hot reload
cargo run -- serve
```

The pages wear Springloaded's brand, `@springloadedco/brand`: its palette, Satoshi, and light and dark that follow the system unless the toggle at the foot of the gallery picks one. Blocks are flat and square in the brand's colours, and each exhibit keeps the colour of its block in the gallery. The games follow light and dark too: their canvases paint with colours that `resources/css/game.css` and `league.css` set from the brand's palette, read through `resources/js/exhibits/palette.ts`. The package comes from Springloaded's private registry, and this repository is public, so its key isn't committed: `npm install` needs `BRAND_NPM_KEY` set, in your shell and in the Laravel Cloud build.

Fathom counts visits on rust.laravel.cloud only, Inertia visits included, and the events in `track()` calls (`resources/js/exhibits/fathom.ts`): opening an exhibit from the gallery, booting another server, pouring sand, voting to flip gravity, painting, joining and finishing a game, the appearance toggle, and links out to springloaded.co and the code.

## A server just for you

The handler starts this same binary again with the framework's `process` module, on a spare loopback port, sends it the visitor's request with the framework's HTTP client, stops it, and returns its reply. The page the visitor reads was rendered by a server that no longer exists. That server reports when its `main` began, when its routes were registered, and when the request reached it. The server that started it reports the rest, and every life goes out on an event stream to everyone on the page.

- All of it: `src/servers.rs`
- The page: `resources/js/pages/Server.tsx`, `resources/js/server/components`

Measured with a release build on a 2-core sandbox, over 30 visits one after another: a new server was listening 5.9 ms after it was asked for, its reply was back at 7.6 ms, and it was gone at 9.1 ms (medians). Each held 20 MB at most. At most 6 run at once, and a visit past that waits its turn: 24 visits at the same moment all got their server, the last within 150 ms.

## Sand

The rules live in their own crate, `sand`, which uses whole numbers only and takes its randomness from the tick number, so a step comes out the same on every machine. The server steps one world of 82,944 cells (384 by 216, the shape of a widescreen) 60 times a second. A page gets the whole world once, on a request that stays open, and after that only strokes and the ticks they were painted on. It steps its own copy with the same crate, built as a 25 KB WebAssembly module, and once a second compares a hash of its world with the server's. A page that falls out of step loads the world again.

- The rules and their tests: `sand/src/lib.rs`. What the page calls: `sand/src/wasm.rs`
- The world, its event stream, and the strokes: `src/sand.rs`
- The page: `resources/js/pages/Sand.tsx`. Its copy of the world: `resources/js/sand/world.ts`
- The brush, and the mark it leaves under a finger until the stroke comes back from the server: `resources/js/sand/brush.ts`, `resources/js/sand/ghost.ts`

Brushes are small, at most 7 cells across, and each address may cover about 1,500 cells a second, so a few people pouring at once share the world rather than bury it. A new world has dunes with water between them and the Laravel logo, which nothing paints over. The floor drains while the world is nearly full, and every 90 seconds gravity turns over and the walls people drew turn to sand. The countdown is also a vote: once two thirds of the pages open vote for it, the server turns gravity over on its next beat and says so in that beat, so every page turns it on the same tick. A world's bytes carry which way gravity points and when it last turned.

Two clients that implement the protocol apart from the page's code, one of them joining late, matched the server's hash 196 times out of 196 over 100 seconds, across a turn of gravity and 3,134 requests to paint.

The WebAssembly module is committed at `resources/js/sand/sim.wasm`, and `npm run build:sim` rebuilds it along with Crate League's and Cratecraft's.

## Crate League

The rules live in their own crate, `sim`, which does no I/O and never allocates. The server links it and steps every match with it. The page loads the same crate as a 37 KB WebAssembly module and runs the match itself, from each snapshot forward through the inputs the server hasn't seen yet. So your car answers on the next frame, the ball you hit moves at once, and the server still decides everything.

Leave (Esc on a keyboard) hands your seat to a bot at once and takes you back to the card that picks a team, which links back to the gallery. Beside both teams' wins and goals, the league table ranks everyone by the goals, assists and wins they've ever had. Like Crab Tag's points, they belong to the key the browser keeps, show under the name it last played with, and are kept with the running totals.

- The rules and their tests: `sim/src/lib.rs`. What the page calls: `sim/src/wasm.rs`
- The matches, the WebSocket, and the snapshot format: `src/league/mod.rs`. The bots: `src/league/bots.rs`
- The page: `resources/js/pages/League.tsx`, `resources/js/league/components`
- The page's copy of the match and its socket: `resources/js/league/league.ts`
- Drawing and controls: `resources/js/league/renderer.ts`, `resources/js/league/controls.ts`

The WebAssembly module is committed at `resources/js/league/sim.wasm`. After changing anything in `sim`, rebuild it, or the page and the server will disagree:

```sh
rustup target add wasm32-unknown-unknown
npm run build:sim
```

A snapshot is 228 bytes: the whole match. A player sends 5 bytes when what they are doing changes.

With a delay added to the socket, each snapshot moved the car this far from where the page was already showing it:

| Ping   | Median | 95th percentile |
| ------ | ------ | --------------- |
| 13 ms  | 0 px   | 1 px            |
| 79 ms  | 0 px   | 2 px            |
| 225 ms | 1 px   | 9 px            |

## Cratecraft

The rules live in their own crate, `craft`, which uses whole numbers only and takes its randomness from a cell's place and the tick. The world is 128 by 64 by 128 cells, 1,048,576 in all. The server steps it 30 times a second; a page gets the whole world once (about 10 KB, run-length encoded) and after that only the edits that landed on each beat, six bytes each. It steps its own copy with the same crate, built as a 25 KB WebAssembly module, compares a hash of every cell with the server's once a second, and draws the world by marching a ray through a 3D texture of the cells in a WebGL 2 shader.

A step only visits the 16-cell chunks where something changed in the last tick, and the chunks a change could reach. That is safe because a cell only moves when it has somewhere to go, and `skipping_quiet_chunks_changes_nothing` checks a world that skips against one that visits every chunk, tick by tick. Measured on one core of a 4-core sandbox with 20 people pouring and building: 0.95 ms a step on average, 1.85 ms at worst, so about 3% of a core at 30 Hz. A settled world costs 0.12 ms a step.

- The rules and their tests: `craft/src/lib.rs`. What the page calls: `craft/src/wasm.rs`. The benchmark: `cargo run -p craft-sim --release --example bench`
- The world, its event stream, edits, the edit log and rollbacks: `src/cratecraft.rs`
- The page: `resources/js/pages/Cratecraft.tsx`, `resources/js/craft`
- The same step in PHP, line for line: `craft/bench/craft.php`

The page compares Rust with PHP as Chess does. `craft/bench/craft.php` is the step written again in PHP, and it runs the same crowd as `cargo run -p craft-sim --release --example compare`; the two end on the same hash. On one core of the same machine a step took 1.33 ms in Rust, 10.7 ms in PHP 8.4 with its JIT on and 38.6 ms with it off (medians), against the 33 ms a step has at 30 a second. The page shows the server's own step beside that share of it for PHP.

New worlds have Springloaded's mark, from `resources/springloaded.txt`, standing on either side of the pool, which nobody can take away.

Each address may change about 10 cells a second, 30 at once, and no more sand and water can be placed once an eighth of the world is loose. Every edit goes in a log with a hash of its author's address (never the address). With `CRATECRAFT_TOKEN` set, a bearer of it can read who edited lately at `GET /api/cratecraft/log?minutes=60`, and take back a person's blocks, or everyone's since a time, or start the world afresh, with `POST /api/cratecraft/rollback` and `{"who": "48f3f66b"}`, `{"since": 1796175525}` or `{"reset": true}`. Without the variable both answer 404. The world and the last 20,000 edits are kept in the `snapshots` bucket beside the totals, as `cratecraft/world.bin` and `cratecraft/log.json`, written only when they changed.

## Wake race

Three more apps run on Laravel Cloud beside this one, each the only thing on a Flex box with 1 vCPU and 512 MiB in US East: `bench/rust`, a Laravel Rust app, and `bench/php`, a Laravel PHP app, deployed twice, on PHP-FPM and on Octane. They answer the same three routes with no database: `/` returns a little JSON, `/work` counts the primes below 20,000 with the same loop, and `/memory` reports what the whole container holds, from its cgroup. They hibernate a minute after their last request, so they cost nothing while nobody races them, and push-to-deploy is off for all three.

A race asks every box for `/` at the same moment, from this server, and times each until its whole reply is back; then it asks each three more times awake and keeps the quickest. Only this server asks them, so it knows they're asleep 150 seconds after its last request, and the button waits until then. A race where any box answered within 60 ms of its awake time, because something else had woken it, is listed but left out of the medians. The races, the times behind the medians and when the boxes were last asked are kept with the running totals.

Every counted race's wakes are kept, up to 20,000 a box, and the page charts them: a spread for each app as Laravel's benchmark draws one (the median, the 5th and 95th percentiles, the 1st to the 99th), and every wake in order with each app's running median. Each visitor gets one race an hour. After that a race needs a Cloudflare Turnstile token, which the server checks with Siteverify, when `TURNSTILE_SITE_KEY` and `TURNSTILE_SECRET_KEY` are set; without them the visitor waits out the hour. Each address may also ask six times a minute. The environment has Cloudflare's Browser Integrity Check on; Cloud's rate-limit and firewall rules need a dedicated edge network.

- The race: `src/wake.rs`. The page: `resources/js/pages/Wake.tsx`, `resources/js/wake/Charts.tsx`, `resources/css/wake.css`
- The apps: `bench/rust`, `bench/php`

Measured from an orb on the US west coast on 5 December 2026, 11 wakes each, all three woken at the same moment every 150 seconds (medians, 95th percentile in brackets). Rust answered first in all 11.

| App                  | Asleep         | Awake  | Waking added   |
| -------------------- | -------------- | ------ | -------------- |
| Laravel Rust         | 463 ms (560)   | 111 ms | 353 ms (449)   |
| Laravel PHP, FPM     | 638 ms (724)   | 137 ms | 500 ms (584)   |
| Laravel PHP, Octane  | 578 ms (695)   | 134 ms | 446 ms (557)   |

Under load, on copies of the same apps that never slept, from the same orb with `oha`, 30 seconds at each of 64, 256 and 1,024 connections. Requests a second count only 200s, at the best of the three; PHP-FPM answered most of its 1,024-connection runs with 503s.

| App                  | Idle memory | Busiest memory | `/` a second | `/work` a second |
| -------------------- | ----------- | -------------- | ------------ | ---------------- |
| Laravel Rust         | 17 MB       | 76 MB          | 6,907, still rising | 934       |
| Laravel PHP, FPM     | 47 MB       | 143 MB         | 208          | 122              |
| Laravel PHP, Octane  | 133 MB      | 225 MB         | 816          | 210              |

A Flex 512 MB box costs $0.0089 an hour awake in US East, $6 a month if it never sleeps.

These are whole HTTPS requests, so they're longer than the wake times in Laravel's benchmark (154 ms for Laravel Rust, 712 ms for Laravel PHP), which come from Cloud's own telemetry and count only the platform restoring the app. Woken one at a time instead of together, after about 150 s asleep, the times came out the same. A stock `laravel new` app on PHP-FPM, and Octane with four workers on Flex 2 GB as the benchmark ran it, both woke more slowly than the bench PHP app here, which has no database and almost nothing to boot.

## Crab Tag

Leave (Esc on a keyboard) takes your player out of the round, a bot takes its place so the arena stays full, and you go back to the card to play again, which links back to the gallery. The points you already banked stay yours; a round you leave before it ends earns none.

- The rules, with no I/O, and their tests: `src/game/sim.rs`. The bots: `src/game/bots.rs`
- The game loop, the WebSocket, and the snapshot format: `src/game/mod.rs`
- The page and its HUD: `resources/js/pages/Game.tsx`, `resources/js/game/components`
- The client's socket, prediction, and interpolation: `resources/js/game/game.ts`
- Drawing and controls: `resources/js/game/renderer.ts`, `resources/js/game/controls.ts`

The page moves your own player right away and corrects toward the server's position a little with each snapshot, and it draws everyone else 85 ms in the past, between two snapshots. So a crab pinches an elephant when their drawings touch, on the server as on your screen: the server tests an ellipse 66 units across and 48 up and down, fitted to where the claws and ears touch, and it tests where your screen showed each artisan as well as where they are. The page says in its pings which moment of the server's clock it is drawing, and the server keeps 0.3 seconds of everyone's positions to look back through. A snapshot is 18 bytes plus 7 bytes for each player in view.

## Pixel canvas

Every viewer holds one request open, and each pixel goes out on all of them as it's placed: `src/canvas.rs`, `resources/js/pages/Canvas.tsx`.

Beside who's here now, the page ranks everyone by the pixels they've ever placed. Like Crab Tag's points, they belong to the key the browser keeps in localStorage and show under the name it last painted with, the same name Crab Tag and Crate League use. A reset doesn't touch them, and they're kept with the running totals.

## Chess

The rules and the engine live in their own crate, `chess`: a 0x88 board, alpha-beta with iterative deepening, a quiescence search and a transposition table, with move generation checked against the published perft counts. The server thinks for one second a move on the blocking pool (`task::spawn_blocking`), one search at a time, and streams the search to the page over server-sent events. A page that leaves stops its search.

`chess/bench/chess.php` is the same engine in PHP, line for line, so to the same depth the two visit exactly the same positions. The page doesn't run PHP: its PHP lane is PHP's share of the search Rust did, and the deepest search that fits in it. The share comes from running both on the same 4-core machine:

```sh
cargo run -p chess --release --example bench
php -d opcache.enable_cli=1 -d opcache.jit=tracing -d opcache.jit_buffer_size=128M -d memory_limit=1G chess/bench/chess.php
```

| Engine            | Positions | Time    | Positions a second |
| ----------------- | --------- | ------- | ------------------ |
| Rust (release)    | 1,409,306 | 0.30 s  | about 4.3 million  |
| PHP 8.4, JIT on   | 1,409,306 | 2.98 s  | about 470,000      |
| PHP 8.4, JIT off  | 1,409,306 | 8.66 s  | about 163,000      |

The node counts must match. If they don't, the two engines have drifted apart. With the server held to one core, Sand's beats stayed 33 ms apart (34.5 ms at worst) through three searches in a row.

- The engine and its tests: `chess/src/lib.rs`, `chess/src/search.rs`
- The search on the server: `src/chess.rs`
- The page: `resources/js/pages/Chess.tsx`

## How much one process handles

Measured with a release build on a 2-core sandbox, with the load generator on the same machine. Each game seats up to 600 people at once, and anyone past that watches.

| Game         | Players             | Time to step | CPU             | Memory |
| ------------ | ------------------- | ------------ | --------------- | ------ |
| Crate League | 600, in 100 matches | 0.6 ms       | 19% of one core | 115 MB |
| Crab Tag     | 600, in one arena   | 1.0 ms       | 28% of one core | 125 MB |
| Crab Tag     | 100                 | 0.1 ms       | 5% of one core  | 37 MB  |

A step has 16.7 ms before the next one is due.

## Laravel Cloud

- Build command: `npm ci && npm run build && cargo build --release`
- Start command: `hello serve`
- Environment: `APP_KEY` (from `hello key:generate`), `APP_ENV=production`, `APP_DEBUG=false`, and `APP_URL` set to the site's address
- Scaling: one replica, because the exhibits live in the process's memory. A deploy starts them over.
- The gallery says how long the deployment that put the running process live took, and how long cargo spent compiling in it (`src/cloud.rs`). It reads both from Cloud's API: the newest deployment that had begun when the process booted, and the `Finished … in` line of its build log. Set `LARAVEL_CLOUD_ENVIRONMENT_ID` and `LARAVEL_CLOUD_API_TOKEN`, a token with only the `application.view` and `environment.view` permissions, scoped to this app. Without them the gallery leaves it out.
- Its "Where it runs" block reads the App cluster's compute from the same API with the same token: the size and its vCPUs and memory, the replicas and whether they autoscale, and the region. Beside it is what the process measures itself (`src/load.rs`): requests a second and CPU over the last minute, from a global middleware and `/proc/self/stat`, the busiest second and the most live connections at once since boot, and the live connections now, which are event streams and WebSockets plus any request being answered. It compares those with the 373 requests in flight per vCPU that Cloud's autoscaler counts for Laravel Rust, a figure from Cloud's own load tests ([compute docs](https://cloud.laravel.com/docs/compute#event-loop-runtimes)), not one measured here.

Requires Rust 1.99+.
