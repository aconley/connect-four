//! Runs the `c4-referee` binary.

use std::process::Command;

use c4_players::Game;
use serde_json::Value;

fn referee(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_c4-referee"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn a_tournament_prints_the_best_player_first_and_writes_a_replayable_log() {
    let path = std::env::temp_dir().join(format!(
        "c4-referee-tournament-{}.jsonl",
        std::process::id()
    ));
    let out = referee(&[
        "tournament",
        "random",
        "greedy",
        "--games",
        "10",
        "--opening-moves",
        "2",
        "--seed",
        "9",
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
    assert_eq!(first_words, ["player", "greedy:10", "random:9"]);

    let log = std::fs::read_to_string(&path).unwrap();
    assert_eq!(log.lines().count(), 10);
    for line in log.lines() {
        let record: Value = serde_json::from_str(line).unwrap();
        assert_eq!(record["opening_moves"], 2);
        let moves = record["moves"].as_array().unwrap().iter();
        let moves = moves.map(|m| m.as_str().unwrap().parse().unwrap());
        assert!(Game::from_moves(moves).unwrap().is_over());
    }
    let _ = std::fs::remove_file(path);
}

#[cfg(unix)]
#[test]
fn a_failing_subprocess_gives_a_warning_and_exit_status_1() {
    let out = referee(&["tournament", "cmd:true", "greedy"]);
    // `true` exits at once, so the engine cannot even be started: a runtime
    // error, which exits 2 like a usage error.
    assert_eq!(out.status.code(), Some(2));

    // An engine that handshakes and then dies forfeits every game.
    let dir = std::env::temp_dir().join(format!("c4-referee-cli-fail-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("dying-engine.sh");
    std::fs::write(
        &script,
        "#!/bin/sh\nread line\necho '{\"reply\":\"hello\",\"version\":1}'\n",
    )
    .unwrap();
    let spec = format!("cmd:/bin/sh {}", script.display());
    let out = referee(&["tournament", &spec, "greedy", "--games", "3"]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        ["warning", "3 of 3", "The first failure was cmd:"]
            .iter()
            .all(|part| stderr.contains(part)),
        "{stderr}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn bad_arguments_fail_with_a_message() {
    let base = ["tournament", "greedy", "random"];
    let with = |extra: &[&'static str]| [&base[..], extra].concat();
    for (args, mentioned) in [
        (vec!["tournament", "x", "random"], "unknown player"),
        (with(&["--bogus"]), "--bogus"),
        (with(&["--games", "many"]), "--games"),
        (with(&["--games", "0"]), "--games"),
        (with(&["--opening-moves", "7"]), "--opening-moves"),
        (
            with(&["--log", "/nonexistent-dir/x.jsonl"]),
            "cannot create",
        ),
        (vec!["tournament"], "SPEC"),
        (vec!["tournament", "greedy"], "SPEC"),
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
fn a_tournament_rejects_a_player_that_is_listed_twice() {
    // `greedy` comes first, so its seed is 0.
    let out = referee(&["tournament", "greedy", "greedy:0"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("greedy:0 is listed twice"), "{stderr}");
}

#[test]
fn grading_prints_a_line_for_each_player_with_the_best_first() {
    let out = referee(&["grade", "random", "medium", "--depth", "3"]);
    assert!(out.status.success(), "{out:?}");
    let table = String::from_utf8(out.stdout).unwrap();
    let first_words: Vec<_> = table
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(first_words, ["player", "medium:1", "random:0"]);
}

#[cfg(unix)]
#[test]
fn a_player_that_fails_ends_the_grading_with_its_name() {
    let out = referee(&["grade", "cmd:true"]);
    assert_eq!(out.status.code(), Some(2));
    let error = String::from_utf8(out.stderr).unwrap();
    assert!(error.contains("cmd:true"), "{error}");
}
