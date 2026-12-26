//! Spawns the built binary and plays a whole game through its pipes.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use c4_protocol::Reply;

/// How long to wait for one line from the engine before failing the test, so
/// that a hung engine cannot hang CI.
const TIMEOUT: Duration = Duration::from_secs(10);

#[test]
fn plays_a_whole_game_over_pipes() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_c4-engine"))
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

    // Sends a command and returns the reply lines, ending at the terminal one.
    let mut send = |command: &str| -> Vec<Reply> {
        writeln!(stdin, "{command}").unwrap();
        stdin.flush().unwrap();
        let mut replies = Vec::new();
        loop {
            let line = received
                .recv_timeout(TIMEOUT)
                .expect("engine hung up or timed out");
            let reply = Reply::parse(&line).unwrap_or_else(|e| panic!("bad reply {line:?}: {e}"));
            let terminal = reply.is_terminal();
            replies.push(reply);
            if terminal {
                return replies;
            }
        }
    };

    assert_eq!(send("protocol 1"), [Reply::Protocol { version: 1 }]);
    assert_eq!(send("rules topology=torus komi=2"), [Reply::Ok]);
    let mut plies = 0;
    loop {
        let Some(Reply::Legal(moves)) = send("legal").pop() else {
            panic!("legal did not answer with a legal reply");
        };
        if moves.is_empty() {
            break;
        }
        let Some(Reply::BestMove(mv)) = send("choose depth 1").pop() else {
            panic!("choose did not answer with a bestmove");
        };
        assert!(moves.contains(&mv), "{mv} is not among {moves:?}");
        assert_eq!(send(&format!("play {mv}")), [Reply::Ok]);
        plies += 1;
        assert!(plies <= 60, "the game does not end");
    }
    assert!(plies > 0);
    let choose = send("choose");
    assert!(
        matches!(choose[..], [Reply::Error { kind, .. }] if kind == c4_protocol::ErrorKind::GameOver)
    );
    let show = send("show");
    assert_eq!(show.len(), 7, "six board lines then ok");
    assert_eq!(show.last(), Some(&Reply::Ok));

    writeln!(stdin, "quit").unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn closing_stdin_without_quit_exits_cleanly() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_c4-engine"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(stdin, "newgame").unwrap();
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
    assert_eq!(String::from_utf8_lossy(&output.stdout), "ok\n");
}

#[test]
fn an_unknown_player_is_a_usage_error_listing_the_choices() {
    let output = Command::new(env!("CARGO_BIN_EXE_c4-engine"))
        .args(["--player", "minimax"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("minimax"), "{stderr}");
    assert!(
        ["random", "greedy", "perfect", "easy", "medium", "hard"]
            .iter()
            .all(|name| stderr.contains(name)),
        "{stderr}"
    );
}

#[test]
fn help_succeeds() {
    let output = Command::new(env!("CARGO_BIN_EXE_c4-engine"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("--player"));
}
