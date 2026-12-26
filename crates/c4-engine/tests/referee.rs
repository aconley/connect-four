//! Plays the built binary against a built-in player through the referee.

use std::time::Duration;

use c4_core::Rules;
use c4_players::Game;
use c4_referee::{Termination, play_game, player_from_spec};

#[test]
fn a_real_engine_subprocess_plays_a_legal_game() {
    let timeout = Duration::from_secs(10);
    // Without optimization, `perfect` takes too long over Connect 4.
    for (player, rules) in [
        ("greedy", Rules::BRITISH_SQUARES),
        ("greedy", Rules::BRITISH_DONUTS),
        ("perfect", Rules::BRITISH_DONUTS),
        ("medium", Rules::BRITISH_SQUARES),
        ("hard", Rules::BRITISH_DONUTS),
    ] {
        let spec = format!(
            "cmd:{} --player {player} --seed 5",
            env!("CARGO_BIN_EXE_c4-engine")
        );
        let mut engine = player_from_spec(&spec, 0, timeout).unwrap();
        let mut random = player_from_spec("random", 2, timeout).unwrap();
        let record = play_game(engine.as_mut(), random.as_mut(), rules, &Default::default());
        assert_eq!(
            record.termination,
            Termination::Normal,
            "{:?}",
            record.reason
        );
        assert!(!record.moves.is_empty());
        assert!(
            Game::from_moves(rules, record.moves.iter().copied())
                .unwrap()
                .is_over()
        );
    }
}
