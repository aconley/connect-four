//! Runs a net that Python has written, and compares its answers with PyTorch's.
//!
//! These tests need `uv`, which installs the Python packages of `trainer/`, so they only run
//! when asked to: `cargo test -p c4-net-player -- --ignored`.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;

use c4_alphazero::Evaluator;
use c4_core::{Column, Position};
use c4_net_player::{AlphaZeroPlayer, NetError, NetEvaluator, OnnxRuntime};
use c4_players::{Game, Player, SearchLimits};
use c4_solver::graded_positions;

/// Runs a Python module in `trainer/`, and returns what it prints.
fn python(arguments: &[&str]) -> String {
    let trainer = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../trainer");
    let output = Command::new("uv")
        .args(["run", "--locked", "--directory"])
        .arg(trainer)
        .args(["python", "-m"])
        .args(arguments)
        .output()
        .expect("uv should be installed");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// The tests share a process, which can load the library only once.
static RUNTIME: LazyLock<OnnxRuntime> = LazyLock::new(|| {
    let library = python(&["c4_trainer.onnx_runtime"]);
    OnnxRuntime::load(Path::new(&library)).unwrap()
});

/// What PyTorch says about the graded positions.
#[derive(serde::Deserialize)]
struct Judgments {
    policy: Vec<[f32; Column::COUNT]>,
    value: Vec<f32>,
}

/// A net with random weights, and what PyTorch answers with it.
struct RandomNet {
    file: PathBuf,
    judgments: Judgments,
}

static RANDOM_NET: LazyLock<RandomNet> = LazyLock::new(|| {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("random_net.onnx");
    let printed = python(&["tests.judge_graded_positions", file.to_str().unwrap()]);
    RandomNet {
        file,
        judgments: serde_json::from_str(&printed).unwrap(),
    }
});

#[test]
#[ignore = "needs uv and the Python packages of trainer/"]
fn the_answers_are_those_of_pytorch() {
    let RandomNet { file, judgments } = &*RANDOM_NET;
    let positions: Vec<Position> = graded_positions()
        .into_iter()
        .map(|graded| *Game::from_moves(graded.moves).unwrap().position())
        .collect();
    let mut evaluator = NetEvaluator::load(&RUNTIME, file).unwrap();
    let answers = evaluator.evaluate(&positions).unwrap();

    assert_eq!(answers.len(), positions.len());
    assert_eq!(judgments.policy.len(), positions.len());
    assert_eq!(judgments.value.len(), positions.len());
    let close = |ours: f32, theirs: f32| (ours - theirs).abs() < 1e-4;
    for ((answer, policy), &value) in answers.iter().zip(&judgments.policy).zip(&judgments.value) {
        for (&ours, &theirs) in answer.policy_logits.iter().zip(policy) {
            assert!(close(ours, theirs), "{answer:?}, {policy:?}");
        }
        assert!(close(answer.value, value), "{answer:?}, {value}");
    }
}

#[test]
#[ignore = "needs uv and the Python packages of trainer/"]
fn a_net_plays_a_whole_game() {
    let evaluator = NetEvaluator::load(&RUNTIME, &RANDOM_NET.file).unwrap();
    let mut player = AlphaZeroPlayer::new(evaluator, NonZeroU32::new(50).unwrap());
    let mut game = Game::new();
    while !game.is_over() {
        let chosen = player.choose_move(&game, &SearchLimits::default()).unwrap();
        game.play(chosen.column).unwrap();
    }
}

#[test]
#[ignore = "needs uv and the Python packages of trainer/"]
fn a_file_without_a_net_is_an_error() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    let error = NetEvaluator::load(&RUNTIME, &file).unwrap_err();
    assert!(matches!(error, NetError::Net { .. }), "{error}");
}
