//! The WebSocket endpoint: one game per connection.

use std::future;
use std::sync::Arc;

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use c4_players::RulesPreset;
use clap::ValueEnum;

use crate::analysis::Analyst;
use crate::message::{ClientMessage, ServerMessage, Variant};
use crate::session::{Session, Settings};

/// The longest message accepted, in bytes. A real one is far shorter, and a
/// longer one closes the connection before it is all read into memory.
const MAX_MESSAGE_SIZE: usize = 4096;

/// Opens a WebSocket for the page that this server serves.
///
/// Other machines cannot get this far: `main` listens on the loopback address,
/// which only programs on this machine can reach. But the browser is such a
/// program, and it lets any website you visit open a WebSocket to `localhost`,
/// so this also refuses pages that came from anywhere else.
pub async fn connect(
    State(settings): State<Arc<Settings>>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    if !is_local_page(&headers) {
        let message = "pages from other sites may not connect";
        return (StatusCode::FORBIDDEN, message).into_response();
    }
    let upgrade = upgrade
        .max_message_size(MAX_MESSAGE_SIZE)
        .max_frame_size(MAX_MESSAGE_SIZE);
    upgrade.on_upgrade(async move |socket| {
        // An error means the browser went away, which ends the game.
        let _ = serve(socket, &settings).await;
    })
}

/// Whether the page asking to connect was served by this machine. A browser
/// always names the page's site in `Origin`; a request without one comes from
/// another local program, such as a test. Any port will do, because the UI
/// development server uses its own.
fn is_local_page(headers: &HeaderMap) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let origin = Uri::try_from(origin.as_bytes()).ok();
    let host = origin.as_ref().and_then(Uri::host);
    matches!(host, Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// Plays games with one browser until it disconnects.
async fn serve(mut socket: WebSocket, settings: &Settings) -> Result<(), axum::Error> {
    let mut session: Option<Session> = None;
    let mut analyst = Analyst::default();
    send(&mut socket, &welcome(settings)).await?;
    loop {
        let result = tokio::select! {
            message = socket.recv() => match message.transpose()? {
                None => return Ok(()),
                Some(Message::Text(text)) => {
                    handle(&text, &mut session, &mut analyst, settings)
                }
                // Pings are answered by axum, and binary messages mean nothing.
                Some(_) => continue,
            },
            () = next_engine_move(&mut session) => Ok(()),
            () = analyst.solved() => Ok(()),
        };
        let reply = match (result, &session) {
            (Ok(()), Some(session)) => {
                let analysis = analyst.analyze(session.position());
                ServerMessage::State(Box::new(session.state(analysis)))
            }
            // Not reached, since everything that succeeds needs a game.
            (Ok(()), None) => continue,
            (Err(message), _) => ServerMessage::Error { message },
        };
        send(&mut socket, &reply).await?;
    }
}

/// Waits for an engine to move. Waits forever if there is no game or no engine is
/// to move.
async fn next_engine_move(session: &mut Option<Session>) {
    match session {
        Some(session) => session.engine_moved().await,
        None => future::pending().await,
    }
}

/// Carries out one message.
fn handle(
    text: &str,
    session: &mut Option<Session>,
    analyst: &mut Analyst,
    settings: &Settings,
) -> Result<(), String> {
    let message = serde_json::from_str(text).map_err(|e| format!("bad message: {e}"))?;
    const NO_GAME: &str = "no game has been started";
    match message {
        ClientMessage::NewGame(setup) => {
            *session = Some(Session::new(setup, settings)?);
        }
        ClientMessage::Play { square } => {
            let session = session.as_mut().ok_or(NO_GAME)?;
            session.play(square)?;
        }
        ClientMessage::Undo {} => {
            let session = session.as_mut().ok_or(NO_GAME)?;
            session.undo()?;
        }
        ClientMessage::Analyze { on } => {
            session.as_ref().ok_or(NO_GAME)?;
            analyst.set_on(on);
        }
    }
    Ok(())
}

fn welcome(settings: &Settings) -> ServerMessage {
    ServerMessage::Welcome {
        engines: settings.engines.iter().map(|e| e.name.clone()).collect(),
        variants: RulesPreset::value_variants()
            .iter()
            .map(|preset| Variant {
                topology: preset.rules().topology,
                default_komi: preset.rules().komi,
            })
            .collect(),
    }
}

async fn send(socket: &mut WebSocket, message: &ServerMessage) -> Result<(), axum::Error> {
    let json = serde_json::to_string(message).expect("a message always serializes");
    socket.send(Message::Text(json.into())).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn allows(origin: &'static str) -> bool {
        is_local_page(&HeaderMap::from_iter([(
            header::ORIGIN,
            origin.parse().unwrap(),
        )]))
    }

    #[test]
    fn pages_from_this_machine_may_connect_from_any_port() {
        assert!(allows("http://localhost:5173"));
        assert!(allows("http://127.0.0.1:8080"));
        assert!(allows("http://[::1]:8080"));
    }

    #[test]
    fn a_request_without_an_origin_may_connect() {
        assert!(is_local_page(&HeaderMap::new()));
    }

    #[test]
    fn pages_from_other_sites_may_not_connect() {
        assert!(!allows("https://example.com"));
        assert!(!allows("http://localhost.example.com"));
        assert!(!allows("http://localhost@example.com"));
        assert!(!allows("null"));
    }
}
