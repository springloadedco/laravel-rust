use std::process::ExitCode;

use laravel::http::{MiddlewareConfig, Request};
use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

mod canvas;
mod game;

struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, _request: &Request) -> laravel::Result<Props> {
        Ok(props! { "appName" => laravel::config().app.name.clone() })
    }
}

fn web(route: &mut Router) {
    route.get("/", game::show);
    route.get("/canvas", canvas::show);
    route.get("/events", canvas::events);
}

fn api(route: &mut Router) {
    route.post("/strokes", canvas::stroke);
    route.post("/votes", canvas::vote);
}

/// The game's WebSocket runs outside the web group, which it doesn't need.
fn sockets(route: &mut Router) {
    route.get("/play", game::connect);
}

fn middleware(middleware: &mut MiddlewareConfig) {
    middleware.web(|web| {
        web.append(inertia::middleware(HandleInertiaRequests));
    });
}

fn main() -> ExitCode {
    Application::configure()
        .with_routing(|routing, _| {
            routing.web(web).api(api).routes(sockets);
        })
        .with_middleware(|config, _| middleware(config))
        .run()
}
