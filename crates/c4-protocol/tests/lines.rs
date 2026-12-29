//! The lines of the protocol as the crate documentation shows them.

use std::fmt::Debug;
use std::time::Duration;

use c4_core::Column;
use c4_players::{ChosenMove, Evaluation, ForcedResult, Percent, SearchLimits};
use c4_protocol::{Command, Reply};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Checks that `line` is in the documentation, parses to `value` and is what
/// `value` prints as.
fn check<T: Serialize + DeserializeOwned + PartialEq + Debug>(line: &str, value: T) {
    let documented = include_str!("../src/lib.rs")
        .lines()
        .any(|doc| doc.strip_prefix("//! ") == Some(line));
    assert!(documented, "not documented: {line}");
    assert_eq!(serde_json::from_str::<T>(line).unwrap(), value, "{line}");
    assert_eq!(serde_json::to_string(&value).unwrap(), line);
}

fn column(name: &str) -> Column {
    name.parse().unwrap()
}

#[test]
fn every_documented_command_parses_and_prints_back() {
    check(
        r#"{"command":"hello","version":1}"#,
        Command::Hello { version: 1 },
    );
    check(r#"{"command":"new-game"}"#, Command::NewGame {});
    check(
        r#"{"command":"choose","moves":["4","4","3"],"limits":{"move_time_ms":1000,"depth":8}}"#,
        Command::Choose {
            moves: ["4", "4", "3"].map(column).to_vec(),
            limits: SearchLimits {
                move_time: Some(Duration::from_secs(1)),
                depth: Some(8),
            },
        },
    );
    check(
        r#"{"command":"choose","moves":[]}"#,
        Command::Choose {
            moves: Vec::new(),
            limits: SearchLimits::default(),
        },
    );
}

#[test]
fn every_documented_reply_parses_and_prints_back() {
    check(
        r#"{"reply":"hello","version":1}"#,
        Reply::Hello { version: 1 },
    );
    check(r#"{"reply":"ready"}"#, Reply::Ready {});
    check(
        r#"{"reply":"move","column":"4"}"#,
        Reply::Move(ChosenMove::without_evaluation(column("4"))),
    );
    for (line, evaluation) in [
        (
            r#"{"reply":"move","column":"4","evaluation":{"kind":"certain","result":"win","moves":4}}"#,
            Evaluation::Certain(ForcedResult::Win { moves: 4 }),
        ),
        (
            r#"{"reply":"move","column":"4","evaluation":{"kind":"certain","result":"draw"}}"#,
            Evaluation::Certain(ForcedResult::Draw {}),
        ),
        (
            r#"{"reply":"move","column":"4","evaluation":{"kind":"estimate","score":35,"depth":14}}"#,
            Evaluation::Estimate {
                score: 35,
                depth: 14,
            },
        ),
        (
            r#"{"reply":"move","column":"4","evaluation":{"kind":"expected_score","percent":72}}"#,
            Evaluation::ExpectedScore {
                percent: Percent::from_share(0.72),
            },
        ),
    ] {
        let chosen = ChosenMove {
            column: column("4"),
            evaluation,
        };
        check(line, Reply::Move(chosen));
    }
    check(r#"{"reply":"resign"}"#, Reply::Resign {});
    check(
        r#"{"reply":"error","message":"the game is over"}"#,
        Reply::Error {
            message: "the game is over".to_owned(),
        },
    );
}

#[test]
fn unknown_commands_fields_and_columns_are_rejected() {
    for line in [
        "",
        "hello",
        r#"{"version":1}"#,
        r#"{"command":"quit"}"#,
        r#"{"command":"hello"}"#,
        r#"{"command":"hello","version":1,"name":"x"}"#,
        r#"{"command":"new-game","moves":[]}"#,
        r#"{"command":"choose"}"#,
        r#"{"command":"choose","moves":["8"]}"#,
        r#"{"command":"choose","moves":[4]}"#,
        r#"{"command":"choose","moves":[],"limits":{"nodes":1}}"#,
    ] {
        assert!(serde_json::from_str::<Command>(line).is_err(), "{line}");
    }
    for line in [
        r#"{"reply":"ok"}"#,
        r#"{"reply":"ready","version":1}"#,
        r#"{"reply":"resign","column":"1"}"#,
        r#"{"reply":"move","column":"0"}"#,
        r#"{"reply":"move","column":"1","score":3}"#,
        r#"{"reply":"move","column":"1","evaluation":{"kind":"guess"}}"#,
        r#"{"reply":"move","column":"1","evaluation":{"kind":"estimate","score":3}}"#,
    ] {
        assert!(serde_json::from_str::<Reply>(line).is_err(), "{line}");
    }
}
