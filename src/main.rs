use std::process::ExitCode;

use laravel::http::{MiddlewareConfig, Request};
use laravel::inertia::{self, Page, Props, props};
use laravel::prelude::*;

struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, _request: &Request) -> laravel::Result<Props> {
        Ok(props! { "appName" => laravel::config().app.name.clone() })
    }
}

async fn welcome() -> Page {
    inertia::render("Welcome", props! { "greeting" => "Hello from Laravel for Rust" })
}

fn web(route: &mut Router) {
    route.get("/", welcome);
}

fn middleware(middleware: &mut MiddlewareConfig) {
    middleware.web(|web| {
        web.append(inertia::middleware(HandleInertiaRequests));
    });
}

fn main() -> ExitCode {
    Application::configure()
        .with_routing(|routing, _| {
            routing.web(web);
        })
        .with_middleware(|config, _| middleware(config))
        .run()
}
