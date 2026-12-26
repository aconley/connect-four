//! The `play` subcommand, driven through the binary with piped stdin.

use std::io::Write;
use std::process::{Command, Output, Stdio};

use c4_core::Side;
use c4_referee::{GameRecord, Termination};

/// A script that tries a nonsense token, an illegal placement and a pass
/// first, then every square in turn, many times over: the human always ends
/// up playing the first legal option, whatever the position. (A forced pass
/// is played without input.)
fn script() -> String {
    let squares: Vec<String> = ('1'..='5')
        .flat_map(|row| ('a'..='e').map(move |col| format!("{col}{row}")))
        .collect();
    let cycle = format!("{}\n", squares.join("\n"));
    format!("zebra\nc3\npass\n{}", cycle.repeat(40))
}

fn play(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_c4-referee"))
        .arg("play")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The child may exit before reading everything; ignore a broken pipe.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn a_scripted_human_completes_a_game_under_both_rules_and_sides() {
    for rules in ["squares", "donuts"] {
        for side in ["first", "second"] {
            let out = play(
                &["--opponent", "random:5", "--rules", rules, "--side", side],
                &script(),
            );
            assert!(out.status.success(), "{out:?}");
            let text = stdout(&out);
            assert!(text.contains("Game over:"), "{rules} {side}: {text}");
            assert!(text.contains("Cannot read \"zebra\""), "{text}");
            assert!(text.contains("You cannot pass"), "{text}");
            // The center is forbidden as the first plane move only; later
            // it may be illegal for other reasons, so check just that case.
            if rules == "squares" && side == "first" {
                assert!(text.contains("c3 is not a legal move"), "{text}");
            }
        }
    }
}

#[test]
fn resigning_and_end_of_input_are_reported_and_exit_cleanly() {
    let out = play(&["--opponent", "greedy"], "quit\n");
    assert!(out.status.success());
    assert!(stdout(&out).contains("You resigned."));

    let out = play(&["--opponent", "greedy"], "resign\n");
    assert!(stdout(&out).contains("You resigned."));

    let out = play(&["--opponent", "greedy"], "");
    assert!(out.status.success());
    let text = stdout(&out);
    assert!(text.contains("Input ended; game abandoned."), "{text}");
    assert!(!text.contains("player-failure"));
}

#[cfg(unix)]
#[test]
fn an_opponent_failure_is_reported_as_one_and_the_human_wins() {
    let dir = std::env::temp_dir().join(format!("c4-referee-play-dies-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("dying-engine.sh");
    // Handshake and rules, then exit before the first move.
    std::fs::write(
        &script,
        "#!/bin/sh\nread line\necho 'protocol 1'\nread line\necho ok\n",
    )
    .unwrap();
    let opponent = format!("cmd:/bin/sh {}", script.display());
    // The human's input ends right after the opponent fails, so only the
    // opponent's failure may decide what is reported.
    let out = play(&["--opponent", &opponent], "a1\n");
    assert!(out.status.success(), "{out:?}");
    let text = stdout(&out);
    assert!(text.contains("Game ended early (player-failure)"), "{text}");
    assert!(text.contains("X (first) wins."), "{text}");
    assert!(!text.contains("abandoned"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_game_is_appended_to_the_log_and_parses_back() {
    let dir = std::env::temp_dir().join(format!("c4-referee-play-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("play.jsonl");
    let _ = std::fs::remove_file(&path);
    let log = path.to_str().unwrap();

    for _ in 0..2 {
        let out = play(
            &["--opponent", "random:3", "--side", "second", "--log", log],
            &script(),
        );
        assert!(out.status.success(), "{out:?}");
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let records: Vec<GameRecord> = text
        .lines()
        .map(|line| GameRecord::from_json_line(line).unwrap())
        .collect();
    assert_eq!(records.len(), 2, "the log is appended to, not overwritten");
    for record in &records {
        assert_eq!(record.first, "random:3");
        assert_eq!(record.second, "human");
        assert_eq!(record.termination, Termination::Normal);
    }

    // A resignation is logged as one, lost by the human.
    play(&["--opponent", "greedy", "--log", log], "quit\n");
    let text = std::fs::read_to_string(&path).unwrap();
    let last = GameRecord::from_json_line(text.lines().last().unwrap()).unwrap();
    assert_eq!(last.termination, Termination::Resigned);
    assert_eq!(last.winner, Some(Side::Second));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_bad_log_path_fails_before_the_game() {
    let out = play(
        &["--opponent", "random", "--log", "/nonexistent-dir/x.jsonl"],
        "a1\n",
    );
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout(&out).is_empty(), "no game was started");
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot open"));
}

#[test]
fn bad_arguments_fail_before_the_game() {
    for (args, mentioned) in [
        (&[][..], "--opponent"),
        (&["--opponent", "greedy", "--side", "third"], "--side"),
        (&["--opponent", "greedy", "--games", "2"], "--games"),
    ] {
        let out = play(args, "");
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert!(stdout(&out).is_empty(), "no game was started");
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains(mentioned), "{args:?}: {stderr}");
    }
}
