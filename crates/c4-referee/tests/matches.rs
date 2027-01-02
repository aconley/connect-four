//! End-to-end tests of single games, their records and subprocess players.

#[cfg(unix)]
use std::process::Command;
use std::time::Duration;

use c4_core::{Column, Side};
use c4_players::{ChosenMove, Game, Player, PlayerError, SearchLimits};
use c4_referee::{GameRecord, Termination, play_game, player_from_spec};
#[cfg(unix)]
use c4_referee::{TournamentSettings, run_tournament};
#[cfg(unix)]
use tempfile::TempDir;

const TIMEOUT: Duration = Duration::from_secs(10);

fn player(spec: &str, seed: u64) -> Box<dyn Player> {
    player_from_spec(spec, seed, TIMEOUT).unwrap()
}

fn column(name: &str) -> Column {
    name.parse().unwrap()
}

/// A player that misbehaves in a chosen way on every move.
enum BadPlayer {
    /// Plays column 1, however full it is.
    ColumnOne,
    /// Returns this error.
    Error(PlayerError),
}

impl Player for BadPlayer {
    fn name(&self) -> &str {
        "bad"
    }

    fn choose_move(
        &mut self,
        _game: &Game,
        _limits: &SearchLimits,
    ) -> Result<ChosenMove, PlayerError> {
        match self {
            Self::ColumnOne => Ok(ChosenMove::without_evaluation(column("1"))),
            Self::Error(error) => Err(error.clone()),
        }
    }
}

/// Plays `bad` against greedy from an opening that fills column 1, with `bad` on
/// `bad_side`.
fn play_against_greedy(mut bad: BadPlayer, bad_side: Side) -> GameRecord {
    let mut good = player("greedy", 0);
    let limits = SearchLimits::default();
    let mut opening = Game::from_moves(["1"; 6].map(column)).unwrap();
    if bad_side == Side::Second {
        opening.play(column("2")).unwrap();
    }
    match bad_side {
        Side::First => play_game(&mut bad, good.as_mut(), &opening, &limits),
        Side::Second => play_game(good.as_mut(), &mut bad, &opening, &limits),
    }
}

#[test]
fn an_illegal_move_loses_with_a_reason() {
    for bad_side in [Side::First, Side::Second] {
        let record = play_against_greedy(BadPlayer::ColumnOne, bad_side);
        assert_eq!(record.termination, Termination::IllegalMove);
        assert_eq!(record.winner, Some(bad_side.other()));
        assert_eq!(record.moves.len(), record.opening_moves);
        assert!(record.reason.unwrap().contains("illegal move 1"));
    }
}

#[test]
fn a_resignation_loses() {
    for bad_side in [Side::First, Side::Second] {
        let record = play_against_greedy(BadPlayer::Error(PlayerError::Resigned), bad_side);
        assert_eq!(record.termination, Termination::Resigned);
        assert_eq!(record.winner, Some(bad_side.other()));
    }
}

#[test]
fn a_failure_loses_with_the_players_reason() {
    let failed = BadPlayer::Error(PlayerError::Failed("out of memory".into()));
    let record = play_against_greedy(failed, Side::First);
    assert_eq!(record.termination, Termination::PlayerFailure);
    assert_eq!(record.winner, Some(Side::Second));
    assert_eq!(record.reason.as_deref(), Some("out of memory"));
}

#[test]
fn saying_that_the_game_is_over_while_it_goes_on_is_a_player_failure() {
    let record = play_against_greedy(BadPlayer::Error(PlayerError::GameOver), Side::Second);
    assert_eq!(record.termination, Termination::PlayerFailure);
    assert_eq!(record.winner, Some(Side::First));
    assert!(record.reason.unwrap().contains("but it is not"));
}

#[test]
fn a_record_is_written_with_its_documented_keys() {
    let record = GameRecord {
        first: "greedy:4".to_owned(),
        second: "random:5".to_owned(),
        limits: SearchLimits {
            move_time: Some(Duration::from_millis(250)),
            depth: None,
        },
        opening_moves: 1,
        moves: vec![column("4"), column("3")],
        winner: None,
        termination: Termination::Normal,
        reason: None,
    };
    assert_eq!(
        serde_json::to_string(&record).unwrap(),
        r#"{"first":"greedy:4","second":"random:5","limits":{"move_time_ms":250},"opening_moves":1,"moves":["4","3"],"winner":null,"termination":"normal"}"#
    );
    let failed = GameRecord {
        winner: Some(Side::Second),
        termination: Termination::IllegalMove,
        reason: Some("illegal move 1 at move 3".to_owned()),
        ..record
    };
    let text = serde_json::to_string(&failed).unwrap();
    assert!(
        text.ends_with(
            r#""winner":"second","termination":"illegal-move","reason":"illegal move 1 at move 3"}"#
        ),
        "{text}"
    );
}

#[cfg(unix)]
#[test]
fn an_engine_that_exits_at_once_cannot_be_started() {
    let error = player_from_spec("cmd:true", 0, TIMEOUT).err().unwrap();
    // Depending on timing, the write fails or the read hits the end.
    let error = error.to_string();
    assert!(
        error.contains("closed") || error.contains("cannot write"),
        "{error}"
    );
    let error = player_from_spec("cmd:/nonexistent/engine", 0, TIMEOUT)
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("cannot start"), "{error}");
}

/// Writes a shell script that acts as an engine to a new directory, which is deleted on
/// drop. Returns the directory and the player spec. The path has a space, to check that
/// quotes keep it together.
#[cfg(unix)]
fn script_engine(body: &str) -> (TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("my engine.sh");
    std::fs::write(&script, format!("#!/bin/sh\n{body}")).unwrap();
    let spec = format!("cmd:/bin/sh '{}'", script.display());
    (dir, spec)
}

#[cfg(unix)]
const SAY_HELLO: &str = "read line\necho '{\"reply\":\"hello\",\"version\":1}'\n";

#[cfg(unix)]
#[test]
fn an_engine_that_dies_mid_match_forfeits_without_hanging() {
    // Completes the handshake and then exits.
    let (_dir, spec) = script_engine(SAY_HELLO);
    let mut dying = player(&spec, 0);
    let mut greedy = player("greedy", 0);
    let limits = SearchLimits::default();
    let record = play_game(dying.as_mut(), greedy.as_mut(), &Game::new(), &limits);
    assert_eq!(record.termination, Termination::PlayerFailure);
    assert_eq!(record.winner, Some(Side::Second));
    assert!(record.moves.is_empty());
    // Once failed, it keeps failing with the same reason.
    let again = play_game(dying.as_mut(), greedy.as_mut(), &Game::new(), &limits);
    assert_eq!(again.termination, Termination::PlayerFailure);
    assert_eq!(again.reason, record.reason);
}

#[cfg(unix)]
#[test]
fn an_engine_that_answers_resign_resigns_and_stays_usable() {
    let body = format!(
        "{SAY_HELLO}while read line; do case \"$line\" in\n\
         *choose*) echo '{{\"reply\":\"resign\"}}' ;;\n\
         *) echo '{{\"reply\":\"ready\"}}' ;;\n\
         esac; done\n"
    );
    let (_dir, spec) = script_engine(&body);
    let mut players = [player(&spec, 0), player("greedy", 0)];
    let settings = TournamentSettings {
        games_per_pairing: 2,
        opening_moves: 0,
        seed: 0,
        limits: SearchLimits::default(),
    };
    let standings = run_tournament(&mut players, &settings, |record| {
        assert_eq!(record.termination, Termination::Resigned, "{record:?}");
    });
    assert_eq!(standings[0].tally.losses, 2);
}

/// Checks that `result` is a failure whose reason contains `expected`.
#[cfg(unix)]
fn assert_fails_with<T: std::fmt::Debug>(result: Result<T, PlayerError>, expected: &str) {
    assert!(
        matches!(&result, Err(PlayerError::Failed(reason)) if reason.contains(expected)),
        "{result:?}"
    );
}

#[cfg(unix)]
#[test]
fn an_engine_that_does_not_get_ready_in_time_fails() {
    let (_dir, spec) = script_engine(&format!("{SAY_HELLO}exec sleep 30\n"));
    let mut sleeping = player_from_spec(&spec, 0, Duration::from_secs(2)).unwrap();
    assert_fails_with(
        sleeping.new_game(),
        "no reply to {\"command\":\"new-game\"}",
    );
}

#[cfg(unix)]
#[test]
fn an_engine_that_does_not_choose_in_time_fails() {
    let body = format!("{SAY_HELLO}read line\necho '{{\"reply\":\"ready\"}}'\nexec sleep 30\n");
    let (_dir, spec) = script_engine(&body);
    let mut thinking = player_from_spec(&spec, 0, Duration::from_secs(2)).unwrap();
    thinking.new_game().unwrap();
    let limits = SearchLimits {
        move_time: Some(Duration::from_millis(100)),
        ..SearchLimits::default()
    };
    assert_fails_with(thinking.choose_move(&Game::new(), &limits), "within 2.1s");
}

#[cfg(unix)]
#[test]
fn an_engine_that_sends_an_extra_line_fails() {
    // Both lines are written at once, so the second is there when the first is read.
    let body = format!(
        "{SAY_HELLO}read line\nprintf '{{\"reply\":\"ready\"}}\\n{{\"reply\":\"resign\"}}\\n'\n\
         exec sleep 30\n"
    );
    let (_dir, spec) = script_engine(&body);
    let mut babbling = player(&spec, 0);
    babbling.new_game().unwrap();
    // Give the thread that reads the lines time to pass on the second one.
    std::thread::sleep(Duration::from_millis(200));
    let choice = babbling.choose_move(&Game::new(), &SearchLimits::default());
    assert_fails_with(choice, "extra line");
}

#[cfg(unix)]
#[test]
fn an_engine_that_goes_on_after_its_input_ends_is_killed() {
    // It writes its process id to a file next to the script, and doesn't read on.
    let note_id = r#"echo $$ > "${0%/*}/id""#;
    let (dir, spec) = script_engine(&format!("{note_id}\n{SAY_HELLO}exec sleep 30\n"));
    let engine = player(&spec, 0);
    let id = std::fs::read_to_string(dir.path().join("id")).unwrap();
    // The signal 0 only asks whether the process exists.
    let is_running = || {
        let ask = format!("kill -0 {id}");
        let output = Command::new("sh").args(["-c", &ask]).output().unwrap();
        output.status.success()
    };
    assert!(is_running());
    drop(engine);
    assert!(!is_running());
}

#[cfg(unix)]
#[test]
fn a_name_in_front_of_a_command_is_the_players_name() {
    let (_dir, spec) = script_engine(SAY_HELLO);
    // Without a name in front, a later `=cmd:` belongs to the command.
    let unnamed = format!("{spec} --x=cmd:y");
    assert_eq!(player(&unnamed, 0).name(), unnamed);
    assert_eq!(player(&format!("mine={unnamed}"), 0).name(), "mine");
}
