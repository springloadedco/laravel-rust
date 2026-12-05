use std::process::ExitCode;

use laravel::head::{Head, HeadConfig, Icon, ImageType, OgType, TwitterCard};
use laravel::http::{MiddlewareConfig, Request};
use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

mod canvas;
mod chess;
mod cloud;
mod cratecraft;
mod game;
mod home;
mod league;
mod load;
mod sand;
mod servers;
mod snapshot;
mod wake;

struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, _request: &Request) -> laravel::Result<Props> {
        Ok(props! { "appName" => laravel::config().app.name.clone() })
    }
}

fn web(route: &mut Router) {
    route.get("/", home::show);
    route.get("/here", home::here);
    route.get("/tag", game::show);
    route.get("/league", league::show);
    route.get("/canvas", canvas::show);
    route.get("/events", canvas::events);
    route.get("/sand", sand::show);
    route.get("/sand/events", sand::events);
    route.get("/cratecraft", cratecraft::show);
    route.get("/cratecraft/events", cratecraft::events);
    route.get("/chess", chess::show);
    route.get("/chess/think", chess::think);
    route.get("/chess/match", chess::watch);
    route.get("/server", servers::show);
    route.get("/server/life", servers::life);
    route.get("/server/feed", servers::feed);
    route.get("/wake", wake::show);
    route.get("/wake/events", wake::events);
}

fn api(route: &mut Router) {
    route.post("/strokes", canvas::stroke);
    route.post("/votes", canvas::vote);
    route.post("/sand/strokes", sand::paint);
    route.post("/sand/votes", sand::vote);
    route.post("/cratecraft/edits", cratecraft::edit);
    route.get("/cratecraft/log", cratecraft::log);
    route.post("/cratecraft/rollback", cratecraft::rollback);
    route.post("/wake/races", wake::race);
}

/// The games' WebSockets run outside the web group, which they don't need.
fn sockets(route: &mut Router) {
    route.get("/play", game::connect);
    route.get("/league/play", league::connect);
}

fn middleware(middleware: &mut MiddlewareConfig) {
    middleware.prepend(load::count);
    middleware.web(|web| {
        web.append(inertia::middleware(HandleInertiaRequests));
    });
}

/// What every page shares when it's linked on X, LinkedIn or Slack. Each page adds its own title,
/// description and card image (public/*.png, 2400 × 1260 so they stay sharp on high-density screens).
fn head(head: &mut HeadConfig) {
    head.defaults(
        Head::new()
            .og_site_name("Laravel Rust · Springloaded")
            .og_type(OgType::Website)
            .og_locale("en_US")
            .twitter_card(TwitterCard::SummaryLargeImage)
            .icon(Icon::new("/favicon.svg").mime(ImageType::Svg))
            .icon(Icon::new("/favicon.ico").sizes("48x48"))
            .apple_touch_icon(Icon::new("/apple-touch-icon.png").sizes("180x180")),
    );
}

fn main() -> ExitCode {
    servers::begin();

    Application::configure()
        .with_routing(|routing, _| {
            routing.web(web).api(api).routes(sockets);
            servers::routed();
        })
        .with_middleware(|config, _| middleware(config))
        .with_head(|config, _| head(config))
        .with_ticks(|ticks, _| {
            ticks.every(snapshot::WRITE_EVERY, snapshot::keep).name("snapshot").immediately().run_on_shutdown();
        })
        .booted(|_| async {
            home::begin();
            cloud::begin();
            cratecraft::begin();
            load::begin();
            servers::warm();
        })
        .run()
}
