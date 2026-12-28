//! The player that searches for its moves.

use std::time::Instant;

use arrayvec::ArrayVec;
use c4_core::{Cell, Column, Position};
use c4_players::{ChosenMove, Game, Player, PlayerError, SearchLimits};
use rand::SeedableRng;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;

use crate::heuristic::ThreatsAndLines;
use crate::search::{OutOfTime, Searcher};

/// How far an [`AlphaBetaPlayer`] looks ahead, in plies (one side's turn each).
///
/// It also notices, in the positions where it stops looking, that a side can win at
/// once or cannot stop the other from winning next. So it sees wins and losses up to
/// two plies further than this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookahead {
    /// At most this many plies. It always looks at its own next move, so 0 counts as 1.
    Plies(u8),
    /// As far as the time allows, which late in a game is to the end.
    Unlimited,
}

impl Lookahead {
    /// The size of the table of positions that have been searched, as a power of two.
    fn log2_table_len(self) -> u32 {
        match self {
            // 1 MiB, which is plenty for a shallow search.
            Self::Plies(0..=8) => 16,
            // 64 MiB.
            Self::Plies(_) | Self::Unlimited => 22,
        }
    }
}

/// Plays by looking ahead with alpha-beta search.
///
/// It looks one ply further at a time until it is certain of a win or a loss or
/// meets a limit. Of the moves that then look equally good, it prefers one that
/// already looked best a ply earlier, and otherwise picks at random.
///
/// It stops in the middle of a search when the time is up, so it keeps to a time
/// limit within about a millisecond. Without a time or depth limit,
/// [`Lookahead::Unlimited`] may think for a very long time early in a game.
///
/// With its move it says what it thinks of the position: how the game ends if it has
/// seen that, and an estimate otherwise. In rare cases there is a quicker win than the
/// one that it is certain of, if that one comes from what an earlier, deeper search
/// remembered.
pub struct AlphaBetaPlayer {
    name: &'static str,
    lookahead: Lookahead,
    rng: StdRng,
    /// Kept for a whole game, since it remembers what it has searched.
    searcher: Searcher<ThreatsAndLines>,
}

impl AlphaBetaPlayer {
    /// Creates a player called `name`, whose random choices are determined by `seed`.
    pub fn new(name: &'static str, lookahead: Lookahead, seed: u64) -> Self {
        Self {
            name,
            lookahead,
            rng: StdRng::seed_from_u64(seed),
            searcher: Searcher::new(ThreatsAndLines, lookahead.log2_table_len()),
        }
    }

    /// The best move that it finds by looking one ply ahead, then two, and so on, until
    /// the result is certain or it meets a limit. The game must not be over.
    fn best_move(&mut self, position: &Position, limits: &SearchLimits) -> ChosenMove {
        // A time too long to add to the clock is no limit.
        let deadline = limits
            .move_time
            .and_then(|time| Instant::now().checked_add(time));
        let max_depth = max_depth(self.lookahead, limits, position);

        // The search picks the first of equally good moves, so shuffling them makes
        // that a random one.
        let mut columns: ArrayVec<Column, { Column::COUNT }> = position.legal_moves().collect();
        columns.shuffle(&mut self.rng);

        // The first search has no deadline, so that there is always a move.
        let mut best = self
            .searcher
            .search(position, &columns, 1, None)
            .expect("a search without a deadline finishes");
        // How far the search that found `best` looked.
        let mut best_depth = 1;
        for depth in 2..=max_depth {
            if best.value.is_decided() {
                break;
            }
            // Trying the best move so far first makes the next search faster, and keeps
            // that move unless another turns out to be better.
            move_to_front(&mut columns, best.column);
            match self.searcher.search(position, &columns, depth, deadline) {
                Ok(deeper) => (best, best_depth) = (deeper, depth),
                Err(OutOfTime) => break,
            }
        }
        ChosenMove {
            column: best.column,
            evaluation: best.value.evaluation(position.piece_count(), best_depth),
        }
    }
}

/// The most plies to look ahead from `position`, at least 1: what `lookahead` and
/// `limits` allow, but not past the last empty cell.
fn max_depth(lookahead: Lookahead, limits: &SearchLimits, position: &Position) -> u8 {
    let allowed = match lookahead {
        Lookahead::Plies(plies) => plies,
        Lookahead::Unlimited => u8::MAX,
    };
    let limit = limits
        .depth
        .map_or(u8::MAX, |depth| u8::try_from(depth).unwrap_or(u8::MAX));
    let empty = (Cell::COUNT - position.piece_count()) as u8;
    allowed.min(limit).min(empty).max(1)
}

/// Moves `column` to the front of `columns`, which must hold it, and keeps the others
/// in order.
fn move_to_front(columns: &mut [Column], column: Column) {
    let index = columns.iter().position(|&other| other == column);
    columns[..=index.expect("the column is in the list")].rotate_right(1);
}

impl Player for AlphaBetaPlayer {
    fn name(&self) -> &str {
        self.name
    }

    fn new_game(&mut self) -> Result<(), PlayerError> {
        // What it remembers from earlier games must have no influence. Its random
        // numbers do go on, or it would play the same game again and again.
        self.searcher.forget();
        Ok(())
    }

    fn choose_move(
        &mut self,
        game: &Game,
        limits: &SearchLimits,
    ) -> Result<ChosenMove, PlayerError> {
        let position = game.position();
        if position.is_over() {
            return Err(PlayerError::GameOver);
        }
        Ok(self.best_move(position, limits))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use c4_core::{Outcome, Side};
    use c4_players::{Evaluation, ForcedResult, GreedyPlayer, RandomPlayer};

    use super::*;

    const LOOKAHEADS: [Lookahead; 3] = [
        Lookahead::Plies(1),
        Lookahead::Plies(5),
        Lookahead::Unlimited,
    ];

    fn player(lookahead: Lookahead, seed: u64) -> AlphaBetaPlayer {
        AlphaBetaPlayer::new("test", lookahead, seed)
    }

    fn depth_limit(depth: u32) -> SearchLimits {
        SearchLimits {
            depth: Some(depth),
            ..SearchLimits::default()
        }
    }

    fn time_limit(move_time: Duration) -> SearchLimits {
        SearchLimits {
            move_time: Some(move_time),
            ..SearchLimits::default()
        }
    }

    /// The game after `moves`, one digit each.
    fn game(moves: &str) -> Game {
        let moves = moves.chars().map(|m| m.to_string().parse().unwrap());
        Game::from_moves(moves).unwrap()
    }

    fn choose(player: &mut dyn Player, game: &Game, limits: &SearchLimits) -> String {
        player.choose_move(game, limits).unwrap().column.to_string()
    }

    /// Plays `game` to its end.
    fn play<'a>(
        mut game: Game,
        first: &'a mut dyn Player,
        second: &'a mut dyn Player,
        limits: &SearchLimits,
    ) -> Game {
        while !game.is_over() {
            let player = match game.position().to_move() {
                Side::First => &mut *first,
                Side::Second => &mut *second,
            };
            let column = player.choose_move(&game, limits).unwrap().column;
            game.play(column).unwrap();
        }
        game
    }

    #[test]
    fn looking_further_ahead_wins() {
        let limits = SearchLimits::default();
        for (further, less_far) in [(5, 1), (8, 5)] {
            let mut strong = player(Lookahead::Plies(further), 0);
            let mut weak = player(Lookahead::Plies(less_far), 1);
            let mut opener = RandomPlayer::new(2);
            let (mut wins, mut losses) = (0, 0);
            // Many openings, since a few can all happen to suit the weaker one.
            for _ in 0..40 {
                // Four random moves, which is too few to end a game.
                let mut opening = Game::new();
                for _ in 0..4 {
                    let column = opener.choose_move(&opening, &limits).unwrap().column;
                    opening.play(column).unwrap();
                }
                for side in [Side::First, Side::Second] {
                    let (first, second) = match side {
                        Side::First => (&mut strong, &mut weak),
                        Side::Second => (&mut weak, &mut strong),
                    };
                    let game = play(opening.clone(), first, second, &limits);
                    match game.position().outcome().unwrap() {
                        Outcome::Win(winner) if winner == side => wins += 1,
                        Outcome::Win(_) => losses += 1,
                        Outcome::Draw => {}
                    }
                }
            }
            assert!(wins > losses, "{further} plies won {wins}, lost {losses}");
        }
    }

    #[test]
    fn every_player_takes_a_win() {
        // Both sides have three in a column, and X is to move.
        for lookahead in LOOKAHEADS {
            let mut player = player(lookahead, 0);
            let column = choose(&mut player, &game("121212"), &SearchLimits::default());
            assert_eq!(column, "1", "{lookahead:?}");
        }
    }

    /// What `player` thinks of the position after `moves`.
    fn evaluation(lookahead: Lookahead, moves: &str, limits: &SearchLimits) -> Evaluation {
        let mut player = player(lookahead, 0);
        player.choose_move(&game(moves), limits).unwrap().evaluation
    }

    #[test]
    fn a_win_at_once_is_certain() {
        for lookahead in LOOKAHEADS {
            assert_eq!(
                evaluation(lookahead, "121212", &SearchLimits::default()),
                Evaluation::Certain(ForcedResult::Win { moves: 1 }),
                "{lookahead:?}"
            );
        }
    }

    #[test]
    fn a_draw_is_certain_once_the_search_reaches_the_end() {
        // 28 pieces, so 14 cells are empty.
        let moves = "41376533751655444343354577776";
        let empty = (Cell::COUNT - moves.len()) as u32;
        let to_the_end = evaluation(Lookahead::Unlimited, moves, &SearchLimits::default());
        assert_eq!(to_the_end, Evaluation::Certain(ForcedResult::Draw {}));
        let one_short = evaluation(Lookahead::Unlimited, moves, &depth_limit(empty - 1));
        assert!(
            matches!(one_short, Evaluation::Estimate { .. }),
            "{one_short:?}"
        );
    }

    #[test]
    fn an_undecided_position_is_estimated_at_the_depth_searched() {
        let found = evaluation(Lookahead::Plies(5), "", &depth_limit(3));
        assert!(
            matches!(found, Evaluation::Estimate { depth: 3, .. }),
            "{found:?}"
        );
    }

    #[test]
    fn every_player_blocks_a_loss() {
        // X has three in column 1, and O is to move.
        for lookahead in LOOKAHEADS {
            for seed in 0..5 {
                let mut player = player(lookahead, seed);
                let column = choose(&mut player, &game("12121"), &depth_limit(8));
                assert_eq!(column, "1", "{lookahead:?}");
            }
        }
    }

    #[test]
    fn the_time_limit_is_kept() {
        let mut player = player(Lookahead::Unlimited, 0);
        let start = Instant::now();
        choose(
            &mut player,
            &Game::new(),
            &time_limit(Duration::from_millis(50)),
        );
        let elapsed = start.elapsed();
        assert!(elapsed >= Duration::from_millis(40), "{elapsed:?}");
        assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    }

    #[test]
    fn a_player_without_time_still_moves() {
        for lookahead in LOOKAHEADS {
            let mut player = player(lookahead, 0);
            let limits = time_limit(Duration::ZERO);
            choose(&mut player, &Game::new(), &limits);
        }
    }

    #[test]
    fn the_longest_time_limit_is_no_limit() {
        let mut player = player(Lookahead::Unlimited, 0);
        let limits = SearchLimits {
            move_time: Some(Duration::MAX),
            depth: Some(4),
        };
        choose(&mut player, &Game::new(), &limits);
    }

    #[test]
    fn the_lowest_limit_sets_the_depth() {
        let max_depth = |lookahead, limit, moves| {
            let limits = SearchLimits {
                depth: limit,
                ..SearchLimits::default()
            };
            max_depth(lookahead, &limits, game(moves).position())
        };
        let five = Lookahead::Plies(5);
        assert_eq!(max_depth(five, None, ""), 5);
        // A depth limit can lower the depth, but not raise it.
        assert_eq!(max_depth(five, Some(4), ""), 4);
        assert_eq!(max_depth(five, Some(9), ""), 5);
        assert_eq!(max_depth(five, Some(u32::MAX), ""), 5);
        // Without limits, it is the number of empty cells.
        assert_eq!(max_depth(Lookahead::Unlimited, None, ""), 42);
        assert_eq!(max_depth(Lookahead::Unlimited, None, "4444"), 38);
        // It is never 0.
        assert_eq!(max_depth(Lookahead::Unlimited, Some(0), ""), 1);
        assert_eq!(max_depth(Lookahead::Plies(0), None, ""), 1);
    }

    #[test]
    fn move_to_front_keeps_the_others_in_order() {
        let mut columns: Vec<Column> = Column::all().collect();
        move_to_front(&mut columns, "4".parse().unwrap());
        let names: String = columns.iter().map(Column::to_string).collect();
        assert_eq!(names, "4123567");
    }

    #[test]
    fn the_seed_decides_among_equally_good_moves() {
        // The board is symmetric, and the best moves at this depth are a pair of
        // mirror images.
        let first_move = |seed| {
            let mut player = player(Lookahead::Plies(5), seed);
            choose(&mut player, &game("44"), &depth_limit(3))
        };
        assert_eq!(first_move(3), first_move(3));
        let chosen: BTreeSet<String> = (0..20).map(first_move).collect();
        assert_eq!(chosen.into_iter().collect::<Vec<_>>(), ["3", "5"]);
    }

    #[test]
    fn earlier_games_do_not_influence_a_new_one() {
        let limits = SearchLimits::default();
        let game_after = |games| {
            let mut player = player(Lookahead::Plies(5), 0);
            for _ in 0..games {
                play(Game::new(), &mut player, &mut GreedyPlayer::new(1), &limits);
            }
            player.rng = StdRng::seed_from_u64(7);
            player.new_game().unwrap();
            play(Game::new(), &mut player, &mut GreedyPlayer::new(2), &limits)
        };
        assert_eq!(game_after(0).moves(), game_after(3).moves());
    }

    #[test]
    fn a_finished_game_has_no_move() {
        for lookahead in LOOKAHEADS {
            let mut player = player(lookahead, 0);
            let column = player.choose_move(&game("1212121"), &SearchLimits::default());
            assert_eq!(column, Err(PlayerError::GameOver), "{lookahead:?}");
        }
    }
}
