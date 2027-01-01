//! Runs the `c4-solver` binary.

use std::fs;
use std::process::{Command, Output};

fn solver(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_c4-solver"))
        .args(args)
        .output()
        .unwrap()
}

/// Checks that the command failed with exit status 2 and a message with `expected` in it.
fn assert_fails_with(output: &Output, expected: &str) {
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(message.contains(expected), "{message}");
}

/// The openings that are built into the program.
const OPENINGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/openings.bin");

#[test]
fn query_prints_the_legal_moves_from_the_best_to_the_worst() {
    // X wins at once in column 1, and unless it plays there or in column 2, O wins with
    // the next move.
    let output = solver(&["query", "6477353636445377121212"]);
    assert!(output.status.success(), "{output:?}");
    let printed = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.len(), 7, "{printed}");
    assert_eq!(lines[0], "1  win with piece 23");
    assert!(lines[1].starts_with("2  "), "{printed}");
    assert_eq!(lines[2], "3  loss with piece 24");
}

#[test]
fn query_refuses_a_game_that_is_over() {
    assert_fails_with(&solver(&["query", "1212121"]), "the game is over");
}

#[test]
fn query_refuses_text_that_is_no_game() {
    assert_fails_with(&solver(&["query", "48"]), "invalid column \"8\"");
}

#[test]
fn openings_that_are_complete_are_not_searched_again() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("openings.bin");
    fs::copy(OPENINGS, &file).unwrap();
    let output = solver(&["openings", file.to_str().unwrap(), "--pieces", "6"]);
    assert!(output.status.success(), "{output:?}");
    // It reports its progress after each piece of work, so here only once.
    let text = String::from_utf8(output.stderr).unwrap();
    let progress: Vec<&str> = text.lines().filter(|l| l.contains(" of ")).collect();
    assert_eq!(progress.len(), 1, "{text}");
    assert!(progress[0].starts_with("8231 of 8231 "), "{text}");
    // Equal bytes, without printing 250 KB if they differ.
    assert!(fs::read(&file).unwrap() == fs::read(OPENINGS).unwrap());
}

#[test]
fn openings_refuses_a_file_that_holds_something_else() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("notes.txt");
    fs::write(&file, "shopping").unwrap();
    let output = solver(&["openings", file.to_str().unwrap()]);
    assert_fails_with(&output, "is not an openings file");
    assert_eq!(fs::read_to_string(&file).unwrap(), "shopping");
}

#[test]
fn graded_positions_names_the_file_that_it_cannot_write() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("missing").join("graded.jsonl");
    let output = solver(&["graded-positions", file.to_str().unwrap()]);
    assert_fails_with(&output, &format!("cannot write {}", file.display()));
}
