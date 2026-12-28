//! Plays whole games between the simple players.

use c4_core::{Outcome, Side};
use c4_players::{Game, GreedyPlayer, Player, PlayerError, RandomPlayer, SearchLimits};
use proptest::prelude::*;

/// A game has at most 42 moves, so a longer game means a player misbehaved.
const MAX_PLIES: usize = 42;

/// Plays `first` against `second` to the end, checking that every move the
/// players choose is legal (`Game::play` rejects anything else) and that
/// they say so once the game is over.
fn play_game<'a>(first: &'a mut dyn Player, second: &'a mut dyn Player) -> Game {
    first.new_game().unwrap();
    second.new_game().unwrap();
    let mut game = Game::new();
    while !game.is_over() {
        assert!(
            game.moves().len() < MAX_PLIES,
            "the game passed {MAX_PLIES} plies: {:?}",
            game.moves()
        );
        let player = match game.position().to_move() {
            Side::First => &mut *first,
            Side::Second => &mut *second,
        };
        let column = player
            .choose_move(&game, &SearchLimits::default())
            .expect("simple players never fail")
            .column;
        game.play(column).expect("players choose legal moves");
    }
    for player in [first, second] {
        let column = player.choose_move(&game, &SearchLimits::default());
        assert_eq!(
            column,
            Err(PlayerError::GameOver),
            "{} after the end",
            player.name()
        );
    }
    game
}

proptest! {
    #[test]
    fn random_games_are_legal_and_terminate(seed in any::<u64>()) {
        let game = play_game(&mut RandomPlayer::new(seed), &mut RandomPlayer::new(!seed));
        prop_assert!(game.outcome().is_some());
    }

    #[test]
    fn greedy_games_are_legal_and_terminate(seed in any::<u64>()) {
        let game = play_game(&mut GreedyPlayer::new(seed), &mut RandomPlayer::new(seed));
        prop_assert!(game.outcome().is_some());
    }

    #[test]
    fn the_same_seeds_give_the_same_game(seed in any::<u64>()) {
        let play = || play_game(&mut GreedyPlayer::new(seed), &mut RandomPlayer::new(seed));
        let (a, b) = (play(), play());
        prop_assert_eq!(a.moves(), b.moves());
    }

    #[test]
    fn undoing_a_whole_game_returns_to_the_start(seed in any::<u64>()) {
        let mut game = play_game(&mut RandomPlayer::new(seed), &mut RandomPlayer::new(!seed));
        let length = game.moves().len();
        for _ in 0..length {
            prop_assert!(game.undo().is_some());
        }
        prop_assert_eq!(game.undo(), None);
        let fresh = Game::new();
        prop_assert_eq!(game.position(), fresh.position());
    }
}

#[test]
fn greedy_beats_random_in_a_clear_majority_of_seeded_games() {
    let mut greedy_wins = 0;
    // Alternate sides so that moving first gives neither player an edge.
    for seed in 0..100 {
        let mut greedy = GreedyPlayer::new(seed);
        let mut random = RandomPlayer::new(!seed);
        let greedy_side = if seed % 2 == 0 {
            Side::First
        } else {
            Side::Second
        };
        let game = match greedy_side {
            Side::First => play_game(&mut greedy, &mut random),
            Side::Second => play_game(&mut random, &mut greedy),
        };
        if game.outcome() == Some(Outcome::Win(greedy_side)) {
            greedy_wins += 1;
        }
    }
    assert!(greedy_wins >= 90, "greedy won only {greedy_wins} of 100");
}
