//! The searches for one player's moves in a game, each of which goes on from the one before.
//!
//! A search doesn't only look at the move that is played in the end, but also at the replies
//! to it and at what could follow. Once the opponent has replied, that part of the tree is
//! about the new position, and just as valid as before. So the next search starts from there
//! instead of from nothing, and only the rest of the tree is forgotten:
//!
//! ```text
//! before        our move, and the reply        the next search starts with
//!
//!     A                    A
//!    / \                    \
//!   B   C                    C
//!      / \                    \
//!     D   E                    E                          E
//!        / \                                             / \
//!       F   G                                           F   G
//! ```
//!
//! How much is kept depends on the opponent. The search spends most of its simulations on the
//! replies that it expects, so a surprising one leaves it with little.

use std::num::NonZeroU32;

use c4_core::{Column, Position};
use c4_players::{Deadline, ForcedResult};

use crate::Evaluator;
use crate::puct_rule::{PuctRule, best_move};
use crate::tree::{ROOT, Tree};
use crate::tree_search::{TreeSearch, judge};

/// The move that a [`GameSearch`] found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FoundMove {
    /// The move to play.
    pub column: Column,
    /// How the game will probably end after the move, for the side that makes it, from -1
    /// for a sure loss to 1 for a sure win.
    pub value: f32,
    /// How the game ends for that side, if the search has seen it to the end for every move
    /// that could matter. The end may come sooner than this says.
    pub proven: Option<ForcedResult>,
}

/// Finds one player's moves in a game with the search of AlphaZero, and keeps what it has
/// found out between them, as long as it can still come up in the game.
///
/// This is for playing, and always uses [PUCT](crate::SearchMethod::Puct), which can stop when
/// the time is up. Self-play can use Gumbel search instead, which learns more from few
/// simulations.
///
/// It also finds out which results are certain, and stops as soon as that of the position is.
/// Only with a single simulation it doesn't, and plays the move that the evaluator likes best.
pub struct GameSearch {
    simulations: NonZeroU32,
    /// That of the latest search. `None` before the first one.
    tree: Option<Tree>,
}

impl GameSearch {
    /// A search that runs up to `simulations` new simulations for each move, on top of those
    /// that it can keep.
    pub fn new(simulations: NonZeroU32) -> Self {
        Self {
            simulations,
            tree: None,
        }
    }

    /// Finds the best move in `position`, in which the game must not be over. Fails if the
    /// evaluator does.
    ///
    /// It goes on from the latest search if `position` can come up within two moves of the
    /// position of that one, and starts from nothing otherwise.
    ///
    /// It looks at the clock before every simulation, and ends the search early once `deadline`
    /// has passed, but not before it has looked at one move, so that there is a result.
    pub fn best_move<E: Evaluator>(
        &mut self,
        position: Position,
        evaluator: &mut E,
        deadline: Deadline,
    ) -> Result<FoundMove, E::Error> {
        let tree = self
            .tree
            .take()
            .and_then(|tree| tree.into_subtree(position))
            .unwrap_or_else(|| match self.simulations {
                NonZeroU32::MIN => Tree::new(position),
                _ => Tree::proving_results(position),
            });
        // Unlike Gumbel search, which plans ahead how to use its simulations, PUCT can stop at
        // any time, and go on with a tree that has already grown.
        let rule = Box::new(PuctRule::new());
        let mut search = TreeSearch::with_tree(tree, rule, self.simulations.get());
        while let Some(leaf) = search.next_leaf_before(deadline) {
            let judgments = judge(std::slice::from_ref(&leaf), evaluator)?;
            search.expand(&judgments[0]);
        }
        let tree = search.into_tree();
        let best = best_move(&tree);
        let found = FoundMove {
            column: best.column,
            value: best.value(),
            // That of a node is for the side that moved there, so for the opponent here.
            proven: tree
                .node(ROOT)
                .proven
                .map(|result| result.for_opponent().as_forced_result()),
        };
        self.tree = Some(tree);
        Ok(found)
    }

    /// Forgets everything, so that the next search doesn't depend on those before.
    pub fn forget(&mut self) {
        self.tree = None;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use c4_core::Column;
    use c4_solver::{Score, Solver};
    use c4_test_positions::{position, position_with};
    use proptest::prelude::*;

    use super::*;
    use crate::Judgment;
    use crate::evaluator::test_evaluators::{JudgeWith, no_idea};

    fn game_search(simulations: u32) -> GameSearch {
        GameSearch::new(NonZeroU32::new(simulations).unwrap())
    }

    /// Finds column 6 promising, and every position equally good.
    fn likes_column_6(position: &Position) -> Judgment {
        let mut judgment = no_idea(position);
        judgment.policy_logits[5] = 4.0;
        judgment
    }

    /// What `search` finds in `position`, and how many positions it had judged for it.
    fn best_move(search: &mut GameSearch, position: Position) -> (FoundMove, u32) {
        let mut judged = 0;
        let mut evaluator = JudgeWith(|position: &Position| {
            judged += 1;
            likes_column_6(position)
        });
        let Ok(result) = search.best_move(position, &mut evaluator, Deadline::Never);
        (result, judged)
    }

    #[test]
    fn the_position_after_an_expected_reply_is_not_judged_again() {
        let mut search = game_search(50);
        // The position itself, and one for each simulation. No game ends this early.
        assert_eq!(best_move(&mut search, position("")).1, 51);
        assert_eq!(best_move(&mut search, position("66")).1, 50);
        assert_eq!(best_move(&mut search, position("6666")).1, 50);
    }

    #[test]
    fn an_unrelated_position_is_searched_from_nothing() {
        for unrelated in ["1", "121", "6"] {
            let mut search = game_search(50);
            best_move(&mut search, position("66"));
            assert_eq!(
                best_move(&mut search, position(unrelated)),
                best_move(&mut game_search(50), position(unrelated)),
                "{unrelated}"
            );
        }
    }

    #[test]
    fn nothing_is_left_after_forgetting() {
        let mut search = game_search(50);
        let first = best_move(&mut search, position("66"));
        search.forget();
        assert_eq!(best_move(&mut search, position("66")), first);
    }

    #[test]
    fn a_reply_that_was_never_looked_at_leaves_nothing_to_go_on_from() {
        // With a single simulation, the search has only looked at its own move.
        let mut search = game_search(1);
        assert_eq!(best_move(&mut search, position("")).1, 2);
        assert_eq!(
            best_move(&mut search, position("66")),
            best_move(&mut game_search(1), position("66"))
        );
    }

    #[test]
    fn a_search_that_is_out_of_time_has_looked_at_one_move() {
        let mut judged = 0;
        let mut evaluator = JudgeWith(|position: &Position| {
            judged += 1;
            likes_column_6(position)
        });
        let Ok(result) = game_search(1000).best_move(
            Position::new(),
            &mut evaluator,
            Deadline::At(Instant::now()),
        );
        assert_eq!(judged, 2);
        // The only move that it had time for is the most promising one.
        assert_eq!(result.column.to_string(), "6");
        assert_eq!(result.value, 0.0);
    }

    /// What a search of up to `simulations` in the position after `moves` finds.
    fn found_after(moves: &str, simulations: u32) -> FoundMove {
        let mut search = game_search(simulations);
        let Ok(found) = search.best_move(position(moves), &mut JudgeWith(no_idea), Deadline::Never);
        found
    }

    #[test]
    fn a_win_with_the_next_piece_is_certain_at_once() {
        // X has three in column 1.
        let found = found_after("121212", /*simulations=*/ 2);
        assert_eq!(found.column.to_string(), "1");
        assert_eq!(found.value, 1.0);
        assert_eq!(found.proven, Some(ForcedResult::Win { moves: 1 }));
    }

    #[test]
    fn an_open_three_is_proven_to_lose() {
        // X has 3, 4 and 5 in the bottom row, and O can block only one end.
        let found = found_after("33445", /*simulations=*/ 500);
        assert_eq!(found.value, -1.0);
        assert_eq!(found.proven, Some(ForcedResult::Loss { moves: 1 }));
    }

    #[test]
    fn a_move_that_loses_is_not_played_even_if_the_net_likes_it() {
        // X has three in column 1, and O has to block there. The net wants column 6.
        let mut search = game_search(10);
        let (found, _) = best_move(&mut search, position("12121"));
        assert_eq!(found.column.to_string(), "1");
        assert_eq!(found.proven, None);
    }

    #[test]
    fn a_single_simulation_plays_the_favorite_of_the_net() {
        // The win in column 1 would need a look ahead.
        let (found, _) = best_move(&mut game_search(1), position("121212"));
        assert_eq!(found.column.to_string(), "6");
        assert_eq!(found.proven, None);
    }

    #[test]
    fn a_proven_win_stays_proven_and_comes_nearer() {
        // X has 3 and 4 in the bottom row, and both sides of them are empty.
        let start = position("3344");
        for reply in Column::all() {
            let mut search = game_search(500);
            let (found, _) = best_move(&mut search, start);
            assert_eq!(found.proven, Some(ForcedResult::Win { moves: 2 }));
            let after_reply = start.after(found.column).after(reply);
            let (next, judged) = best_move(&mut search, after_reply);
            assert_eq!(next.proven, Some(ForcedResult::Win { moves: 1 }));
            assert_eq!(judged, 0, "nothing was left to find out");
            assert!(after_reply.after(next.column).is_over());
        }
    }

    #[test]
    fn a_search_that_is_certain_ends_early() {
        let mut search = game_search(u32::MAX);
        // Only the top of column 1 is empty, and it fills the board.
        let start = position("65617356615221567642233737747314144542532");
        let (found, judged) = best_move(&mut search, start);
        assert_eq!(found.column.to_string(), "1");
        assert_eq!(found.proven, Some(ForcedResult::Draw {}));
        assert_eq!(judged, 1);
    }

    #[test]
    fn a_failed_search_leaves_nothing_behind() {
        struct Broken;
        impl Evaluator for Broken {
            type Error = &'static str;

            fn evaluate(&mut self, _: &[Position]) -> Result<Vec<Judgment>, &'static str> {
                Err("broken")
            }
        }
        let mut search = game_search(50);
        best_move(&mut search, position(""));
        let failed = search.best_move(position("66"), &mut Broken, Deadline::Never);
        assert_eq!(failed, Err("broken"));
        assert_eq!(
            best_move(&mut search, position("66")),
            best_move(&mut game_search(50), position("66"))
        );
    }

    proptest! {
        #[test]
        fn late_in_the_game_every_move_keeps_the_best_result(start in position_with(33..40)) {
            // Even an evaluator that knows nothing is enough here, because the search
            // reaches the end of the game. The opponent plays the leftmost move.
            let result_of = |score: Score| score.cmp(&Score::DRAW);
            let mut search = game_search(2000);
            let mut position = start;
            while !position.is_over() {
                let scores = Solver::shared().scores_by_column(&position);
                let best = scores.iter().flatten().copied().map(result_of).max();
                let Ok(found) =
                    search.best_move(position, &mut JudgeWith(no_idea), Deadline::Never);
                prop_assert_eq!(scores[found.column.index()].map(result_of), best);
                position = position.after(found.column);
                let reply: Option<Column> = position.legal_moves().next();
                if let (false, Some(reply)) = (position.is_over(), reply) {
                    position = position.after(reply);
                }
            }
        }

        #[test]
        fn what_is_proven_is_true(position in position_with(20..42)) {
            let solved = Solver::shared().scores_by_column(&position);
            let best = solved.iter().flatten().copied().max().unwrap();
            let Ok(found) = game_search(300).best_move(
                position,
                &mut JudgeWith(likes_column_6),
                Deadline::Never,
            );
            let kind = std::mem::discriminant::<ForcedResult>;
            if let Some(proven) = found.proven {
                let truth = best.forced_result(&position);
                prop_assert_eq!(kind(&proven), kind(&truth), "{:?}, {:?}", proven, truth);
                let played = solved[found.column.index()].unwrap().forced_result(&position);
                prop_assert_eq!(kind(&played), kind(&truth));
                // The end can only be sooner than the search has found.
                let moves = |result| match result {
                    ForcedResult::Win { moves } | ForcedResult::Loss { moves } => moves,
                    ForcedResult::Draw {} => 0,
                };
                prop_assert!(moves(proven) >= moves(truth), "{:?}, {:?}", proven, truth);
            }
        }
    }
}
