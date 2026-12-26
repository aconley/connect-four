//! The `play` subcommand, driven through the binary with piped stdin.

use std::io::Write;
use std::process::{Command, Output, Stdio};

/// A script that tries a nonsense token first, then every column in turn, many
/// times over: the human always ends up playing a legal move, whatever the
/// position.
fn script() -> String {
    format!("zebra\n{}", "1\n2\n3\n4\n5\n6\n7\n".repeat(42))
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
fn a_scripted_human_completes_a_game_from_either_side() {
    for side in ["first", "second"] {
        let out = play(&["--opponent", "random:5", "--side", side], &script());
        assert!(out.status.success(), "{out:?}");
        let text = stdout(&out);
        assert!(text.contains("Game over:"), "{side}: {text}");
        assert!(text.contains("Cannot read \"zebra\""), "{text}");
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
    // Handshake and new game, then exit before the first move.
    std::fs::write(
        &script,
        "#!/bin/sh\nread line\necho '{\"reply\":\"hello\",\"version\":1}'\n\
         read line\necho '{\"reply\":\"ready\"}'\n",
    )
    .unwrap();
    let opponent = format!("cmd:/bin/sh {}", script.display());
    // The human's input ends right after the opponent fails, so only the
    // opponent's failure may decide what is reported.
    let out = play(&["--opponent", &opponent], "1\n");
    assert!(out.status.success(), "{out:?}");
    let text = stdout(&out);
    assert!(text.contains("Game ended early (player-failure)"), "{text}");
    assert!(text.contains("X (first) wins."), "{text}");
    assert!(!text.contains("abandoned"), "{text}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn bad_arguments_fail_before_the_game() {
    for (args, mentioned) in [
        (&[][..], "--opponent"),
        (&["--opponent", "chess"], "unknown player"),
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
