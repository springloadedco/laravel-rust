# Live canvas · Laravel for Rust

A shared 128×128 pixel canvas built on [Laravel for Rust](https://crates.io/crates/laravel-rust) 0.1.1 with Inertia + React. Every visitor paints on one canvas, and each pixel streams to everyone over server-sent events.

```sh
cp .env.example .env
cargo run -- key:generate
npm install && npm run build   # or `npm run dev` for hot reload
cargo run -- serve
```

- Routes, the canvas state, the event stream, and the pixel API: `src/main.rs`
- Root view: `resources/views/app.html`
- The page: `resources/js/pages/Canvas.tsx`

The canvas lives in the process's memory, so it resets on deploy and needs exactly one instance.

## Laravel Cloud

- Build command: `npm ci && npm run build && cargo build --release`
- Start command: `hello serve`
- Environment: `APP_KEY` (from `hello key:generate`), `APP_ENV=production`, `APP_DEBUG=false`
- Scaling: one replica, since viewers share in-memory state.

Requires Rust 1.99+.
