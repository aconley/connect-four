//! `c4-server`: plays Connect 4 games with a browser.
//!
//! It serves the page built from `ui/`, which opens a WebSocket at `/ws` and
//! exchanges the JSON messages specified in [`message`]. Each connection has
//! its own game, which ends when it closes.
//!
//! # Security
//!
//! The browser is not trusted, since a page from any website may try to talk to
//! a server on this machine:
//!
//! - The server listens on the loopback address only, so other machines cannot
//!   reach it, and [`connection`] refuses pages from other sites.
//! - Every message is parsed into a type that can hold nothing but squares,
//!   small numbers and names ([`message::ClientMessage`]).
//! - Only the command line can say which program to run as an engine. The
//!   browser sends a name, which must equal the name of one of those engines
//!   and never becomes part of a command. No shell is involved.
//! - The page may only load what this server serves
//!   ([`CONTENT_SECURITY_POLICY`]).

mod analysis;
mod connection;
mod engine;
mod message;
mod session;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderValue, header};
use axum::routing::get;
use c4_built_in::BuiltInPlayer;
use c4_players::SearchLimits;
use clap::Parser;
use tokio::net::TcpListener;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::engine::EngineOption;
use crate::session::Settings;

/// Tells the browser to load scripts, styles and images from this server only,
/// to connect to nothing else, and not to show the page inside another one.
/// Even if someone managed to put markup in the page, it could not bring a
/// script of its own.
const CONTENT_SECURITY_POLICY: HeaderValue = HeaderValue::from_static(
    "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; \
     connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
);

/// Plays Connect 4 games with a browser, on this machine only.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// The port to listen on; 0 picks a free one.
    #[arg(long, default_value_t = 8080)]
    port: u16,

    /// The directory of the built page. The browser can read every file in it.
    #[arg(long, value_name = "DIR", default_value = "ui/dist")]
    ui: PathBuf,

    /// Offer another engine besides the built-in ones (repeatable).
    ///
    /// SPEC is as in c4-referee: a built-in engine with a fixed seed, such as
    /// `medium:7`, or `cmd:<command line>` for a program that speaks the engine
    /// protocol.
    #[arg(long = "engine", value_name = "NAME=SPEC", value_parser = parse_engine)]
    engines: Vec<EngineOption>,

    /// Time limit per engine move, in milliseconds.
    ///
    /// The first move of `perfect` can take longer: it solves the game when one
    /// starts, which takes about ten seconds for Connect 4 and happens
    /// once while the server runs.
    #[arg(long, value_name = "MS", default_value_t = 1000)]
    movetime: u64,

    /// The least time for an engine move that does not follow a human's, in
    /// milliseconds.
    ///
    /// This lets you follow the game when two engines play each other, or when
    /// you can only pass.
    #[arg(long, value_name = "MS", default_value_t = 500)]
    pace: u64,
}

fn parse_engine(text: &str) -> Result<EngineOption, String> {
    match text.split_once('=') {
        Some((name, spec)) if !name.is_empty() => Ok(EngineOption {
            name: name.to_owned(),
            spec: spec.to_owned(),
        }),
        _ => Err("expected NAME=SPEC".to_owned()),
    }
}

/// The built-in engines followed by `extra`. Fails if two share a name or one
/// cannot start, so that a mistake shows up now and not in the middle of a
/// game.
fn all_engines(extra: Vec<EngineOption>) -> Result<Vec<EngineOption>, String> {
    // The page offers the first one as the opponent at the start.
    let mut engines: Vec<_> = BuiltInPlayer::all()
        .iter()
        .map(|player| EngineOption {
            name: player.name().to_owned(),
            spec: player.name().to_owned(),
        })
        .collect();
    for engine in extra {
        if engines.iter().any(|other| other.name == engine.name) {
            return Err(format!("two engines are named {:?}", engine.name));
        }
        engine
            .build()
            .map_err(|e| format!("engine {:?}: {e}", engine.name))?;
        engines.push(engine);
    }
    Ok(engines)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("c4-server: {message}");
            ExitCode::from(2)
        }
    }
}

async fn run(cli: Cli) -> Result<(), String> {
    let settings = Settings {
        engines: all_engines(cli.engines)?,
        limits: SearchLimits {
            move_time: Some(Duration::from_millis(cli.movetime)),
            depth: None,
        },
        pace: Duration::from_millis(cli.pace),
    };
    if !cli.ui.join("index.html").is_file() {
        eprintln!(
            "c4-server: there is no page in {}, so only the WebSocket will work; \
             build the page with `npm ci && npm run build` in ui/, or give its place with --ui",
            cli.ui.display()
        );
    }
    let app = Router::new()
        .route("/ws", get(connection::connect))
        .fallback_service(ServeDir::new(cli.ui))
        .layer(SetResponseHeaderLayer::overriding(
            header::CONTENT_SECURITY_POLICY,
            CONTENT_SECURITY_POLICY,
        ))
        // Do not guess that a file is a script when its type says otherwise.
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .with_state(Arc::new(settings));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, cli.port))
        .await
        .map_err(|e| format!("cannot listen on port {}: {e}", cli.port))?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    println!("Listening on http://{address}");
    axum::serve(listener, app).await.map_err(|e| e.to_string())
}
