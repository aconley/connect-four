//! The engine side of the Connect 4 protocol: reads commands, wraps any
//! [`Player`], and writes replies. See the
//! [`c4_protocol`] crate documentation for the protocol itself.
//!
//! The loop is generic over its input and output so that it can be tested
//! without a process; the `c4-engine` binary connects it to stdin and stdout.

use std::io::{self, BufRead, Write};

use c4_players::{Game, Player, PlayerError, SearchLimits};
use c4_protocol::{Command, PROTOCOL_VERSION, Reply};

/// Serves the protocol until the end of `input`, answering each command with one
/// line on `output`, which is flushed after every reply.
///
/// Blank lines are ignored without a reply. A `choose` needs a successful
/// `new-game` before it, and does not play the move it chooses. If the player
/// resigns, `choose` answers `resign`. If the player fails, or misbehaves by
/// choosing an illegal move or saying that the game is over while it goes on,
/// the reply is `error` with the reason.
///
/// Errors returned are I/O errors on `input` or `output`; mistakes by the
/// controller get `error` replies instead.
pub fn run<P: Player + ?Sized>(
    player: &mut P,
    mut input: impl BufRead,
    mut output: impl Write,
) -> io::Result<()> {
    // Whether the player has got ready for a game.
    let mut ready = false;
    // Read bytes, not `lines()`, so that invalid UTF-8 is a protocol error to
    // answer rather than an I/O error that ends the engine.
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let reply = match serde_json::from_slice(&line) {
            Ok(Command::Hello { version }) if version == PROTOCOL_VERSION => {
                Reply::Hello { version }
            }
            Ok(Command::Hello { version }) => error(format!(
                "unsupported version {version}; this engine speaks {PROTOCOL_VERSION}"
            )),
            Ok(Command::NewGame {}) => {
                let result = player.new_game();
                ready = result.is_ok();
                match result {
                    Ok(()) => Reply::Ready {},
                    Err(failure) => error(failure.to_string()),
                }
            }
            Ok(Command::Choose { .. }) if !ready => error("`choose` needs a `new-game` first"),
            Ok(Command::Choose { moves, limits }) => match Game::from_moves(moves) {
                Ok(game) => choose(player, &game, &limits),
                Err(illegal) => error(illegal.to_string()),
            },
            Err(invalid) => error(format!("bad command: {invalid}")),
        };
        serde_json::to_writer(&mut output, &reply)?;
        writeln!(output)?;
        output.flush()?;
    }
}

/// Lets the player choose a move in `game` and checks what it chose.
fn choose<P: Player + ?Sized>(player: &mut P, game: &Game, limits: &SearchLimits) -> Reply {
    if game.is_over() {
        return error("the game is over");
    }
    match player.choose_move(game, limits) {
        Ok(chosen) if game.position().is_legal(chosen.column) => Reply::Move(chosen),
        Err(PlayerError::Resigned) => Reply::Resign {},
        // The rest are player bugs or breakdowns.
        Ok(chosen) => error(format!("chose illegal move {}", chosen.column)),
        Err(PlayerError::Failed(reason)) => error(reason),
        Err(PlayerError::GameOver) => error("said that the game is over, but it is not"),
    }
}

/// An `error` reply, with `message` on one line.
fn error(message: impl Into<String>) -> Reply {
    Reply::Error {
        message: message.into().replace(['\r', '\n'], " "),
    }
}

#[cfg(test)]
mod tests {
    use c4_core::Column;
    use c4_players::{ChosenMove, GreedyPlayer};

    use super::*;

    const HELLO: &str = r#"{"command":"hello","version":1}"#;
    const NEW_GAME: &str = r#"{"command":"new-game"}"#;
    const READY: &str = r#"{"reply":"ready"}"#;

    /// Runs `lines` through an engine with `player` and returns its output
    /// lines.
    fn session(player: &mut dyn Player, lines: &[&str]) -> Vec<String> {
        let script = lines.join("\n");
        let mut output = Vec::new();
        run(player, script.as_bytes(), &mut output).unwrap();
        String::from_utf8(output)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn error_line(message: &str) -> String {
        format!(r#"{{"reply":"error","message":"{message}"}}"#)
    }

    #[test]
    fn a_scripted_session() {
        let replies = session(
            &mut GreedyPlayer::new(0),
            &[
                HELLO,
                NEW_GAME,
                "",
                "   ",
                r#"{"command":"choose","moves":[]}"#,
                r#"{"command":"choose","moves":["1","2","1","2","1","2"]}"#,
                r#"{"command":"choose","moves":["1","2","1","2","1","2","1"]}"#,
                r#"{"command":"choose","moves":["1","1","1","1","1","1","1"]}"#,
                r#"{"command":"hello","version":2}"#,
            ],
        );
        assert_eq!(
            replies,
            [
                r#"{"reply":"hello","version":1}"#.to_owned(),
                READY.to_owned(),
                r#"{"reply":"move","column":"4"}"#.to_owned(),
                r#"{"reply":"move","column":"1"}"#.to_owned(),
                error_line("the game is over"),
                error_line("illegal move: 1"),
                error_line("unsupported version 2; this engine speaks 1"),
            ]
        );
    }

    #[test]
    fn bad_lines_are_answered_and_the_session_goes_on() {
        let mut output = Vec::new();
        let script = b"\xff\nfrobnicate\r\n{\"command\":\"new-game\"}\r\n";
        run(&mut GreedyPlayer::new(0), &script[..], &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        let replies: Vec<&str> = output.lines().collect();
        assert_eq!(replies.len(), 3, "{output}");
        for reply in &replies[..2] {
            assert!(
                reply.starts_with(r#"{"reply":"error","message":"bad command: "#),
                "{reply}"
            );
        }
        assert_eq!(replies[2], READY);
    }

    /// A player that misbehaves in a chosen way: its first
    /// `new_game_failures` calls to `new_game` fail, and `choose_move`
    /// always returns `choice`.
    struct MisbehavingPlayer {
        new_game_failures: usize,
        choice: Result<Column, PlayerError>,
    }

    impl Player for MisbehavingPlayer {
        fn name(&self) -> &str {
            "misbehaving"
        }

        fn new_game(&mut self) -> Result<(), PlayerError> {
            if self.new_game_failures == 0 {
                return Ok(());
            }
            self.new_game_failures -= 1;
            Err(PlayerError::Failed("no table".into()))
        }

        fn choose_move(
            &mut self,
            _game: &Game,
            _limits: &SearchLimits,
        ) -> Result<ChosenMove, PlayerError> {
            self.choice.clone().map(ChosenMove::without_evaluation)
        }
    }

    /// What a player that always chooses `choice` answers to `choose` in the
    /// game after `moves`.
    fn answer(choice: Result<Column, PlayerError>, moves: &str) -> String {
        let mut player = MisbehavingPlayer {
            new_game_failures: 0,
            choice,
        };
        let choose = format!(r#"{{"command":"choose","moves":[{moves}]}}"#);
        session(&mut player, &[NEW_GAME, &choose]).remove(1)
    }

    #[test]
    fn a_resigning_player_answers_resign() {
        assert_eq!(
            answer(Err(PlayerError::Resigned), ""),
            r#"{"reply":"resign"}"#
        );
    }

    #[test]
    fn a_failing_player_gets_an_error_on_one_line() {
        let failed = PlayerError::Failed("out of\nmemory".into());
        assert_eq!(answer(Err(failed), ""), error_line("out of memory"));
    }

    #[test]
    fn an_illegal_choice_is_a_player_failure() {
        let one = "1".parse().unwrap();
        assert_eq!(
            answer(Ok(one), r#""1","1","1","1","1","1""#),
            error_line("chose illegal move 1")
        );
    }

    #[test]
    fn saying_that_the_game_is_over_while_it_goes_on_is_a_player_failure() {
        assert_eq!(
            answer(Err(PlayerError::GameOver), ""),
            error_line("said that the game is over, but it is not")
        );
    }

    #[test]
    fn choose_needs_a_successful_new_game() {
        let mut player = MisbehavingPlayer {
            new_game_failures: 1,
            choice: Ok("1".parse().unwrap()),
        };
        let choose = r#"{"command":"choose","moves":[]}"#;
        let replies = session(&mut player, &[choose, NEW_GAME, choose, NEW_GAME, choose]);
        let needs_new_game = error_line("`choose` needs a `new-game` first");
        assert_eq!(
            replies,
            [
                needs_new_game.clone(),
                error_line("the player failed: no table"),
                needs_new_game,
                READY.to_owned(),
                r#"{"reply":"move","column":"1"}"#.to_owned(),
            ]
        );
    }
}
