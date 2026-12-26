//! Runs the `c4-referee` binary.

use std::process::Command;

use c4_core::Rules;
use c4_players::Game;
use c4_referee::GameRecord;

fn referee(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_c4-referee"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn a_match_prints_a_table_and_writes_a_replayable_log() {
    let path = std::env::temp_dir().join(format!("c4-referee-cli-{}.jsonl", std::process::id()));
    let out = referee(&[
        "match",
        "--first",
        "greedy",
        "--second",
        "random:3",
        "--games",
        "4",
        "--rules",
        "donuts",
        "--seed",
        "9",
        "--log",
        path.to_str().unwrap(),
        "--log-times",
    ]);
    assert!(out.status.success(), "{out:?}");
    let table = String::from_utf8(out.stdout).unwrap();
    assert!(table.contains("wins") && table.contains("greedy") && table.contains("random:3"));

    let log = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<_> = log.lines().collect();
    assert_eq!(lines.len(), 4);
    for text in lines {
        let record = GameRecord::from_json_line(text).unwrap();
        assert_eq!(record.rules, Rules::BRITISH_DONUTS);
        let mut names = [record.first.as_str(), record.second.as_str()];
        names.sort();
        assert_eq!(names, ["greedy:9", "random:3"]);
        let game = Game::from_moves(record.rules, record.moves.iter().copied()).unwrap();
        assert!(game.is_over());
        assert_eq!(record.move_micros.len(), record.moves.len());
    }
    let _ = std::fs::remove_file(path);
}

#[cfg(unix)]
#[test]
fn a_failing_subprocess_gives_a_warning_and_exit_status_1() {
    let out = referee(&["match", "--first", "cmd:true", "--second", "greedy"]);
    // `true` exits at once, so the engine cannot even be started: a runtime
    // error, which exits 2 like a usage error.
    assert_eq!(out.status.code(), Some(2));

    // An engine that handshakes and then dies forfeits every game.
    let dir = std::env::temp_dir().join(format!("c4-referee-cli-fail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("dying-engine.sh");
    std::fs::write(&script, "#!/bin/sh\nread line\necho 'protocol 1'\n").unwrap();
    let spec = format!("cmd:/bin/sh {}", script.display());
    let out = referee(&[
        "match", "--first", &spec, "--second", "greedy", "--games", "3",
    ]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("warning") && stderr.contains("3 of 3"),
        "{stderr}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn bad_arguments_fail_with_a_message() {
    let base = ["match", "--first", "greedy", "--second", "random"];
    let with = |extra: &[&'static str]| [&base[..], extra].concat();
    for (args, mentioned) in [
        (vec!["match", "--first", "greedy"], "--second"),
        (
            vec!["match", "--first", "x", "--second", "random"],
            "unknown player",
        ),
        (with(&["--bogus"]), "--bogus"),
        (with(&["--games", "many"]), "--games"),
        (with(&["--rules", "Squares"]), "--rules"),
        (with(&["--komi"]), "--komi"),
        (vec!["frobnicate"], "frobnicate"),
        (vec![], "Usage"),
    ] {
        let out = referee(&args);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        let stderr = String::from_utf8(out.stderr).unwrap();
        assert!(stderr.contains(mentioned), "{args:?}: {stderr}");
    }
}

#[test]
fn a_tournament_prints_the_best_player_first_and_writes_a_log() {
    let path = std::env::temp_dir().join(format!(
        "c4-referee-tournament-{}.jsonl",
        std::process::id()
    ));
    let out = referee(&[
        "tournament",
        "random",
        "hard",
        "greedy",
        "--games",
        "10",
        "--rules",
        "donuts",
        "--log",
        path.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{out:?}");
    let table = String::from_utf8(out.stdout).unwrap();
    let first_words: Vec<_> = table
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    // Without a seed of its own, a player gets one by its place in the list.
    assert_eq!(first_words, ["player", "hard:1", "greedy:2", "random:0"]);
    let log = std::fs::read_to_string(&path).unwrap();
    assert_eq!(log.lines().count(), 30);
    let _ = std::fs::remove_file(path);
}

#[test]
fn a_tournament_rejects_a_player_that_is_listed_twice() {
    // `greedy` comes first, so its seed is 0.
    let out = referee(&["tournament", "greedy", "greedy:0"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("greedy:0 is listed twice"), "{stderr}");
}

#[test]
fn a_tournament_needs_two_players_and_a_game() {
    for args in [
        vec!["tournament"],
        vec!["tournament", "greedy"],
        vec!["tournament", "greedy", "random", "--games", "0"],
    ] {
        assert_eq!(referee(&args).status.code(), Some(2), "{args:?}");
    }
}
