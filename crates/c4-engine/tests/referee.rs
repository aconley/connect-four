//! Plays the built binary against a built-in player through the referee.

use std::time::Duration;

use c4_players::{Game, SearchLimits};
use c4_referee::{Termination, play_game, player_from_spec};

#[test]
fn a_real_engine_subprocess_plays_a_legal_game() {
    let timeout = Duration::from_secs(10);
    let spec = format!(
        "cmd:{} --player greedy --seed 5",
        env!("CARGO_BIN_EXE_c4-engine")
    );
    let mut engine = player_from_spec(&spec, 0, timeout).unwrap();
    let mut random = player_from_spec("random", 2, timeout).unwrap();
    let record = play_game(
        engine.as_mut(),
        random.as_mut(),
        &Game::new(),
        &SearchLimits::default(),
    );
    assert_eq!(
        record.termination,
        Termination::Normal,
        "{:?}",
        record.reason
    );
    assert!(Game::from_moves(record.moves).unwrap().is_over());
}
