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
//! - Every message is parsed into a type that can hold nothing but columns,
//!   names, switches and a limited number of playouts ([`message::ClientMessage`]).
//! - Each connection has at most one analysis running, and an earlier one is
//!   cancelled.
//! - Only the command line can say which program to run as an engine. The
//!   browser sends a name, which must equal the name of one of those engines
//!   and never becomes part of a command. No shell is involved.
//!   Apart from those, the server only runs the Python of `trainer/`, once when it
//!   starts, always with the same arguments ([`trained_net::find_onnx_runtime`]).
//! - The page may only load what this server serves
//!   ([`CONTENT_SECURITY_POLICY`]).

mod analysis;
mod connection;
mod engine;
mod message;
mod session;
mod trained_net;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, ensure};
use axum::Router;
use axum::http::{HeaderValue, header};
use axum::routing::get;
use c4_built_in::BuiltInPlayer;
use c4_players::SearchLimits;
use c4_solver::Solver;
use clap::Parser;
use tokio::net::TcpListener;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::engine::{Engine, EngineOption};
use crate::session::Settings;
use crate::trained_net::TrainedNet;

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
    /// `greedy:7`, or `cmd:<command line>` for a program that speaks the engine
    /// protocol.
    #[arg(long = "engine", value_name = "NAME=SPEC", value_parser = parse_engine)]
    engines: Vec<EngineOption>,

    /// The trained neural net to offer, an ONNX file, instead of `nets/more-games.onnx`.
    #[arg(long, value_name = "FILE")]
    net: Option<PathBuf>,

    /// The library of Microsoft's ONNX Runtime, which runs the net.
    ///
    /// Without this, it is the one among the Python packages of `trainer/`. If there is none,
    /// the page offers only the other engines.
    #[arg(long, value_name = "FILE")]
    onnx_runtime: Option<PathBuf>,

    /// Time limit per engine move, in milliseconds. The neural net has a number of playouts
    /// instead.
    #[arg(long, value_name = "MS", default_value_t = 1000)]
    movetime: u64,

    /// The least time for an engine move that follows an engine's, in
    /// milliseconds.
    ///
    /// This lets you follow the game when two engines play each other.
    #[arg(long, value_name = "MS", default_value_t = 500)]
    pace: u64,
}

fn parse_engine(text: &str) -> anyhow::Result<EngineOption> {
    let (name, spec) = text
        .split_once('=')
        .filter(|(name, _)| !name.is_empty())
        .context("expected NAME=SPEC")?;
    Ok(EngineOption {
        name: name.to_owned(),
        description: "Added with --engine when the server was started.".to_owned(),
        engine: Engine::Spec(spec.to_owned()),
    })
}

/// The built-in engines, followed by the levels of `net` and by `extra`. Fails
/// if two share a name or one cannot start, so that a mistake shows up now and
/// not in the middle of a game.
fn all_engines(
    net: Option<&TrainedNet>,
    extra: Vec<EngineOption>,
) -> anyhow::Result<Vec<EngineOption>> {
    // The page offers the first one as the opponent at the start.
    let mut engines: Vec<_> = BuiltInPlayer::all()
        .iter()
        .map(|player| EngineOption {
            name: player.name().to_owned(),
            description: player.description(),
            engine: Engine::Spec(player.name().to_owned()),
        })
        .collect();
    engines.extend(net.into_iter().flat_map(TrainedNet::levels));
    for option in extra {
        ensure!(
            engines.iter().all(|other| other.name != option.name),
            "two engines are named {:?}",
            option.name
        );
        option
            .engine
            .build()
            .with_context(|| format!("engine {:?}", option.name))?;
        engines.push(option);
    }
    Ok(engines)
}

/// Loads the neural net in `file`, or the one in the repository. Without the library that runs
/// it, which is among the Python packages of `trainer/`, there is no net, and a note says so.
/// It is an error if the command line named a net or a library that cannot be used.
fn load_net_if_runtime_found(
    file: Option<PathBuf>,
    onnx_runtime: Option<PathBuf>,
) -> anyhow::Result<Option<TrainedNet>> {
    let library = match onnx_runtime.map_or_else(trained_net::find_onnx_runtime, Ok) {
        Ok(library) => library,
        // Whoever names a net wants to play against it.
        Err(error) if file.is_some() => return Err(error),
        Err(error) => {
            eprintln!("c4-server: the neural net is not among the engines: {error:#}");
            return Ok(None);
        }
    };
    let file = file.unwrap_or_else(|| PathBuf::from("nets/more-games.onnx"));
    Ok(Some(TrainedNet::load(file, &library)?))
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    match run(Cli::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("c4-server: {error:#}");
            ExitCode::from(2)
        }
    }
}

async fn run(cli: Cli) -> anyhow::Result<()> {
    let net = load_net_if_runtime_found(cli.net, cli.onnx_runtime)?;
    let settings = Settings {
        engines: all_engines(net.as_ref(), cli.engines)?,
        net,
        limits: SearchLimits {
            move_time: Some(Duration::from_millis(cli.movetime)),
            depth: None,
        },
        pace: Duration::from_millis(cli.pace),
        solver: Solver::shared(),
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
        .with_context(|| format!("cannot listen on port {}", cli.port))?;
    let address = listener.local_addr()?;
    println!("Listening on http://{address}");
    axum::serve(listener, app).await?;
    Ok(())
}
