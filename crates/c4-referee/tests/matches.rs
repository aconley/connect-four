//! End-to-end tests of matches, logs and subprocess players.

use std::time::Duration;

use c4_core::{Move, Outcome, Rules, Side, Square};
use c4_players::{Game, Player, PlayerError, SearchLimits};
use c4_referee::{
    GameRecord, LogParseError, Termination, play_game, player_from_spec, run_series,
};

const TIMEOUT: Duration = Duration::from_secs(10);

fn player(spec: &str, seed: u64) -> Box<dyn Player> {
    player_from_spec(spec, seed, TIMEOUT).unwrap()
}

fn series(rules: Rules, seed: u64, games: u32) -> (Vec<GameRecord>, [c4_referee::Tally; 2]) {
    let mut a = player("greedy", seed);
    let mut b = player("random", seed + 1);
    let mut records = Vec::new();
    let tallies = run_series(
        a.as_mut(),
        b.as_mut(),
        games,
        rules,
        &SearchLimits::default(),
        |r, _| records.push(r.clone()),
    );
    (records, tallies)
}

#[test]
fn perfect_never_loses_at_fair_komi() {
    let mut perfect = player("perfect", 0);
    let mut greedy = player("greedy", 1);
    let limits = SearchLimits::default();
    // The players alternate who moves first.
    let [perfect, _] = run_series(
        perfect.as_mut(),
        greedy.as_mut(),
        20,
        Rules::BRITISH_DONUTS,
        &limits,
        |_, _| (),
    );
    assert_eq!((perfect.wins + perfect.draws, perfect.losses), (20, 0));
}

#[test]
fn greedy_beats_random_and_the_tallies_add_up() {
    let games = 40;
    let (records, [greedy, random]) = series(Rules::BRITISH_SQUARES, 1, games);
    assert_eq!(records.len(), games as usize);
    assert_eq!(greedy.wins + greedy.draws + greedy.losses, games);
    assert_eq!(greedy.wins, random.losses);
    assert_eq!(greedy.losses, random.wins);
    assert_eq!(greedy.draws, random.draws);
    assert!(greedy.wins > random.wins, "{greedy:?} vs {random:?}");
    assert!(records.iter().all(|r| r.termination == Termination::Normal));
}

#[test]
fn sides_alternate_between_games() {
    let (records, _) = series(Rules::BRITISH_SQUARES, 0, 4);
    let firsts: Vec<_> = records.iter().map(|r| r.first.as_str()).collect();
    assert_eq!(firsts, ["greedy:0", "random:1", "greedy:0", "random:1"]);
}

#[test]
fn a_series_is_reproducible_from_its_seeds() {
    let (a, _) = series(Rules::BRITISH_DONUTS, 7, 6);
    let (b, _) = series(Rules::BRITISH_DONUTS, 7, 6);
    let (c, _) = series(Rules::BRITISH_DONUTS, 8, 6);
    let moves = |records: &[GameRecord]| -> Vec<Vec<Move>> {
        records.iter().map(|r| r.moves.clone()).collect()
    };
    assert_eq!(moves(&a), moves(&b));
    assert_ne!(moves(&a), moves(&c));
}

/// A player that misbehaves in a chosen way on every move.
enum BadPlayer {
    /// Plays the center, which the plane rules forbid as a first move.
    CenterOpener,
    /// Returns this error.
    Error(PlayerError),
    /// Returns no move, as if the game were over.
    NoMove,
}

impl Player for BadPlayer {
    fn name(&self) -> &str {
        "bad"
    }

    fn choose_move(
        &mut self,
        _game: &Game,
        _limits: &SearchLimits,
    ) -> Result<Option<Move>, PlayerError> {
        match self {
            Self::CenterOpener => Ok(Some(Move::Place("c3".parse::<Square>().unwrap()))),
            Self::Error(error) => Err(error.clone()),
            Self::NoMove => Ok(None),
        }
    }
}

/// Plays `bad` against greedy on the plane, with `bad` on `bad_side`.
fn play_against_greedy(mut bad: BadPlayer, bad_side: Side) -> GameRecord {
    let mut good = player("greedy", 0);
    let limits = SearchLimits::default();
    match bad_side {
        Side::First => play_game(&mut bad, good.as_mut(), Rules::BRITISH_SQUARES, &limits),
        Side::Second => play_game(good.as_mut(), &mut bad, Rules::BRITISH_SQUARES, &limits),
    }
}

#[test]
fn an_illegal_move_loses_with_a_reason() {
    for bad_side in [Side::First, Side::Second] {
        let record = play_against_greedy(BadPlayer::CenterOpener, bad_side);
        assert_eq!(record.termination, Termination::IllegalMove);
        assert_eq!(record.winner, Some(bad_side.other()));
        assert_eq!(record.margin, None);
        assert!(record.reason.unwrap().contains("c3"));
    }
}

#[test]
fn a_resignation_loses_and_is_logged_as_resigned() {
    for bad_side in [Side::First, Side::Second] {
        let record = play_against_greedy(BadPlayer::Error(PlayerError::Resigned), bad_side);
        assert_eq!(record.termination, Termination::Resigned);
        assert_eq!(record.winner, Some(bad_side.other()));
        let text = record.to_json_line(true);
        assert!(text.contains(r#""termination":"resigned""#), "{text}");
        assert_eq!(GameRecord::from_json_line(&text).unwrap(), record);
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
fn no_move_while_the_game_goes_on_is_a_player_failure() {
    let record = play_against_greedy(BadPlayer::NoMove, Side::Second);
    assert_eq!(record.termination, Termination::PlayerFailure);
    assert_eq!(record.winner, Some(Side::First));
    assert_eq!(record.moves.len(), 1);
    assert!(record.reason.unwrap().contains("not over"));
}

#[test]
fn log_lines_round_trip_and_replay_to_the_logged_result() {
    for rules in [Rules::BRITISH_SQUARES, Rules::BRITISH_DONUTS] {
        let (records, _) = series(rules, 3, 6);
        for record in &records {
            let text = record.to_json_line(false);
            assert!(!text.contains('\n'));
            let read = GameRecord::from_json_line(&text).unwrap();
            // Without times, everything but `move_micros` survives.
            let expected = GameRecord {
                move_micros: Vec::new(),
                ..record.clone()
            };
            assert_eq!(read, expected);
            let game = Game::from_moves(rules, read.moves.iter().copied()).unwrap();
            let winner = match game.outcome().unwrap() {
                Outcome::Win(side) => Some(side),
                Outcome::Draw => None,
            };
            assert_eq!(read.winner, winner);
            assert_eq!(read.margin, Some(game.position().margin()));
        }
    }
}

#[test]
fn per_move_times_are_logged_on_request() {
    let (records, _) = series(Rules::BRITISH_SQUARES, 0, 1);
    assert!(!records[0].to_json_line(false).contains("move_micros"));
    let read = GameRecord::from_json_line(&records[0].to_json_line(true)).unwrap();
    assert_eq!(read, records[0]);
    assert_eq!(read.move_micros.len(), read.moves.len());
}

#[test]
fn the_log_records_seeds_limits_and_a_version() {
    let (records, _) = series(Rules::BRITISH_SQUARES, 4, 1);
    assert_eq!(
        (records[0].first.as_str(), records[0].second.as_str()),
        ("greedy:4", "random:5")
    );
    let text = records[0].to_json_line(false);
    assert!(text.contains(r#""v":1"#));
    assert!(!text.contains("movetime_ms") && !text.contains("depth"));

    let limits = SearchLimits {
        move_time: Some(Duration::from_millis(250)),
        depth: Some(3),
    };
    let mut a = player("greedy", 0);
    let mut b = player("random", 1);
    let record = play_game(a.as_mut(), b.as_mut(), Rules::BRITISH_SQUARES, &limits);
    let text = record.to_json_line(false);
    assert!(text.contains(r#""movetime_ms":250"#) && text.contains(r#""depth":3"#));
    assert_eq!(GameRecord::from_json_line(&text).unwrap().limits, limits);
}

#[test]
fn a_draw_logs_a_null_winner_and_a_failure_omits_the_margin() {
    let mut draw = series(Rules::BRITISH_SQUARES, 0, 1).0.remove(0);
    draw.winner = None;
    assert!(draw.to_json_line(false).contains(r#""winner":null"#));
    assert_eq!(
        GameRecord::from_json_line(&draw.to_json_line(false))
            .unwrap()
            .winner,
        None
    );

    let record = play_against_greedy(BadPlayer::CenterOpener, Side::First);
    let text = record.to_json_line(false);
    assert!(!text.contains("margin") && text.contains("reason"));
    assert_eq!(GameRecord::from_json_line(&text).unwrap(), record);
}

#[test]
fn malformed_log_lines_are_rejected() {
    let good = series(Rules::BRITISH_SQUARES, 0, 1).0[0].to_json_line(false);
    assert!(GameRecord::from_json_line(&good).is_ok());
    for bad in [
        "",
        "not json",
        &good.replace(r#""v":1"#, r#""v":2"#),
        &good.replace("plane", "sphere"),
        &good.replace(r#""termination":"normal""#, r#""termination":"x""#),
        &good.replacen("\"moves\":[\"", "\"moves\":[\"z9", 1),
    ] {
        assert!(GameRecord::from_json_line(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_log_line_of_another_version_is_rejected_for_its_version() {
    let error = GameRecord::from_json_line(r#"{"v":2,"termination":"timeout"}"#).unwrap_err();
    assert!(matches!(error, LogParseError::Version(2)), "{error}");
}

#[cfg(unix)]
#[test]
fn an_engine_that_exits_at_once_cannot_be_started() {
    let error = player_from_spec("cmd:true", 0, TIMEOUT).err().unwrap();
    // Depending on timing, the write fails or the read hits the end.
    assert!(
        error.contains("closed") || error.contains("cannot write"),
        "{error}"
    );
    let error = player_from_spec("cmd:/nonexistent/engine", 0, TIMEOUT)
        .err()
        .unwrap();
    assert!(error.contains("cannot start"), "{error}");
}

#[cfg(unix)]
#[test]
fn an_engine_that_dies_mid_match_forfeits_without_hanging() {
    // A script that completes the handshake and then exits. Its path has a space, to
    // check that quotes keep it together.
    let dir = std::env::temp_dir().join(format!("c4-referee test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("dying-engine.sh");
    std::fs::write(&script, "#!/bin/sh\nread line\necho 'protocol 1'\n").unwrap();
    let mut dying = player(&format!("cmd:/bin/sh '{}'", script.display()), 0);
    let mut greedy = player("greedy", 0);
    let limits = SearchLimits::default();
    let record = play_game(
        dying.as_mut(),
        greedy.as_mut(),
        Rules::BRITISH_SQUARES,
        &limits,
    );
    assert_eq!(record.termination, Termination::PlayerFailure);
    assert_eq!(record.winner, Some(Side::Second));
    assert!(record.moves.is_empty());
    // Once failed, it keeps failing with the same reason.
    let again = play_game(
        dying.as_mut(),
        greedy.as_mut(),
        Rules::BRITISH_SQUARES,
        &limits,
    );
    assert_eq!(again.termination, Termination::PlayerFailure);
    assert_eq!(again.reason, record.reason);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn an_engine_that_answers_resign_resigns_and_stays_usable() {
    let dir = std::env::temp_dir().join(format!("c4-referee-resign-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("resigning-engine.sh");
    std::fs::write(
        &script,
        "#!/bin/sh\nread line\necho 'protocol 1'\n\
         while read line; do case \"$line\" in\n\
         choose*) echo resign ;;\n\
         quit) exit ;;\n\
         *) echo ok ;;\n\
         esac; done\n",
    )
    .unwrap();
    let mut resigning = player(&format!("cmd:/bin/sh {}", script.display()), 0);
    let mut greedy = player("greedy", 0);
    let [resigner, _] = run_series(
        resigning.as_mut(),
        greedy.as_mut(),
        2,
        Rules::BRITISH_SQUARES,
        &SearchLimits::default(),
        |record, _| assert_eq!(record.termination, Termination::Resigned, "{record:?}"),
    );
    assert_eq!(resigner.losses, 2);
    let _ = std::fs::remove_dir_all(dir);
}
