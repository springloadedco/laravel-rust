# laravel-rust-hello

A minimal [Laravel for Rust](https://crates.io/crates/laravel-rust) 0.1.1 app with Inertia + React.

```sh
cp .env.example .env
cargo run -- key:generate
npm install && npm run build   # or `npm run dev` for hot reload
cargo run -- serve
```

- Routes, Inertia middleware, and handlers: `src/main.rs`
- Root view: `resources/views/app.html`
- Pages: `resources/js/pages/*.tsx`

Requires Rust 1.99+.
