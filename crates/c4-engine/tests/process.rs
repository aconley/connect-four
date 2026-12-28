//! Spawns the built binary and plays a whole game through its pipes.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command as Process, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use c4_core::Position;
use c4_protocol::{Command, PROTOCOL_VERSION, Reply};

/// How long to wait for one line from the engine before failing the test, so
/// that a hung engine cannot hang CI.
const TIMEOUT: Duration = Duration::from_secs(10);

#[test]
fn plays_a_whole_game_over_pipes() {
    let mut child = Process::new(env!("CARGO_BIN_EXE_c4-engine"))
        .args(["--player", "random", "--seed", "7"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    // Lines are read on a helper thread so the test can time out.
    let (lines, received) = mpsc::channel();
    thread::spawn(move || {
        for line in stdout.lines() {
            if lines.send(line.unwrap()).is_err() {
                break;
            }
        }
    });

    // Sends a command and returns the reply.
    let mut send = |command: &Command| -> Reply {
        writeln!(stdin, "{}", serde_json::to_string(command).unwrap()).unwrap();
        stdin.flush().unwrap();
        let line = received
            .recv_timeout(TIMEOUT)
            .expect("engine hung up or timed out");
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("bad reply {line:?}: {e}"))
    };

    let version = PROTOCOL_VERSION;
    assert_eq!(send(&Command::Hello { version }), Reply::Hello { version });
    assert_eq!(send(&Command::NewGame {}), Reply::Ready {});
    let mut position = Position::new();
    let mut moves = Vec::new();
    let choose = |moves: &[_]| Command::Choose {
        moves: moves.to_vec(),
        limits: Default::default(),
    };
    while !position.is_over() {
        let Reply::Move(chosen) = send(&choose(&moves)) else {
            panic!("choose did not answer with a move");
        };
        position.play(chosen.column).unwrap();
        moves.push(chosen.column);
    }
    assert!(matches!(send(&choose(&moves)), Reply::Error { .. }));

    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn closing_stdin_exits_cleanly() {
    let mut child = Process::new(env!("CARGO_BIN_EXE_c4-engine"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, r#"{{"command":"new-game"}}"#).unwrap();
    drop(stdin);
    // `wait` has no timeout, so wait on a helper thread.
    let (done, waited) = mpsc::channel();
    thread::spawn(move || {
        let output = child.wait_with_output().unwrap();
        done.send(output).unwrap();
    });
    let output = waited
        .recv_timeout(TIMEOUT)
        .expect("engine did not exit after stdin closed");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "{\"reply\":\"ready\"}\n"
    );
}

#[test]
fn an_unknown_player_is_a_usage_error_listing_the_choices() {
    let output = Process::new(env!("CARGO_BIN_EXE_c4-engine"))
        .args(["--player", "minimax"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("minimax"), "{stderr}");
    assert!(
        ["easy", "medium", "hard", "perfect", "greedy", "random"]
            .iter()
            .all(|name| stderr.contains(name)),
        "{stderr}"
    );
}

#[test]
fn help_succeeds() {
    let output = Process::new(env!("CARGO_BIN_EXE_c4-engine"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("--player"));
}
