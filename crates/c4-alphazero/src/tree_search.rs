//! Tree search, guided by an [`Evaluator`].
//!
//! Alpha-beta looks at every reply that could matter, up to some depth. This search
//! instead grows a tree one position at a time, and spends most of its effort on the moves
//! that look best so far. It repeats one step, called a simulation:
//!
//! 1. **Select.** Walk down from the root, choosing a move at each position, until reaching
//!    a position that is new to the tree.
//! 2. **Evaluate.** Ask the evaluator how good that position is, and how promising each move
//!    from there looks. If the game is over, use its result instead.
//! 3. **Back up.** Go back along the path to the root, and add the value to the average of
//!    every move on it.
//!
//! There are two rules for choosing the moves in step 1, and for what to make of the tree
//! in the end: that of AlphaZero, explained in [`puct_rule`](crate::puct_rule), and the
//! newer one of Gumbel search, in [`gumbel_rule`](crate::gumbel_rule).

use std::num::NonZeroU32;

use c4_core::{Column, Position};
use c4_players::Deadline;
use rand::Rng;

use crate::gumbel_rule::GumbelRule;
use crate::puct_rule::PuctRule;
use crate::tree::{Leaf, ROOT, Tree};
use crate::{Evaluator, Judgment};

/// Which rule a tree search follows. As text it is `puct` or `gumbel`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, strum::EnumString)]
#[strum(serialize_all = "lowercase")]
pub enum SearchMethod {
    /// The search of AlphaZero.
    Puct,
    /// Gumbel search, which is made to learn from few simulations.
    Gumbel,
}

/// How to search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchSettings {
    /// The rule to follow.
    pub method: SearchMethod,
    /// How many simulations to run for a move, after the position itself has been judged.
    pub simulations: NonZeroU32,
}

/// What a tree search found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchResult {
    /// The move to play.
    pub column: Column,
    /// The policy that the net should have given: a probability for each move, column by
    /// column from the left. 0 for full columns.
    pub policy: [f32; Column::COUNT],
    /// How the game will probably end after the move, for the side that makes it, from -1
    /// for a sure loss to 1 for a sure win: the average of what the simulations found.
    pub value: f32,
}

/// Finds the best move in `position`, in which the game must not be over. Fails if the
/// evaluator does.
///
/// It looks at the clock before every simulation, and ends the search early once `deadline`
/// has passed, but not before it has looked at one move, so that there is a result. Gumbel
/// search plans ahead how to use its simulations, so ending it early makes it worse than a
/// search with fewer; PUCT doesn't mind.
pub fn search_position<E: Evaluator>(
    position: Position,
    settings: &SearchSettings,
    evaluator: &mut E,
    deadline: Deadline,
) -> Result<SearchResult, E::Error> {
    let mut search = TreeSearch::new(position, settings);
    while let Some(leaf) = search.next_leaf_before(deadline) {
        let judgments = judge(std::slice::from_ref(&leaf), evaluator)?;
        search.expand(leaf, &judgments[0]);
    }
    Ok(search.result())
}

/// Finds the best move in each of `positions`, in which the game must not be over, and
/// returns the results in the same order. The searches run side by side and share batches
/// for the evaluator. The same answers of the evaluator always give the same results. Fails
/// if the evaluator does.
pub fn search_positions<E: Evaluator>(
    positions: &[Position],
    settings: &SearchSettings,
    evaluator: &mut E,
) -> Result<Vec<SearchResult>, E::Error> {
    let mut searches: Vec<TreeSearch> = positions
        .iter()
        .map(|&position| TreeSearch::new(position, settings))
        .collect();
    loop {
        // The searches that are done have no more leaves.
        let (waiting, leaves): (Vec<&mut TreeSearch>, Vec<Leaf>) = searches
            .iter_mut()
            .filter_map(|search| search.next_leaf().map(|leaf| (search, leaf)))
            .unzip();
        if leaves.is_empty() {
            return Ok(searches.iter().map(TreeSearch::result).collect());
        }
        let judgments = judge(&leaves, evaluator)?;
        for ((search, leaf), judgment) in waiting.into_iter().zip(leaves).zip(&judgments) {
            search.expand(leaf, judgment);
        }
    }
}

/// Lets `evaluator` judge the positions of `leaves`, all at once and in the same order.
pub(crate) fn judge<E: Evaluator>(
    leaves: &[Leaf],
    evaluator: &mut E,
) -> Result<Vec<Judgment>, E::Error> {
    let positions: Vec<Position> = leaves.iter().map(|leaf| leaf.position).collect();
    let judgments = evaluator.evaluate(&positions)?;
    assert_eq!(judgments.len(), positions.len(), "a judgment for each");
    Ok(judgments)
}

/// What the two kinds of tree search do differently.
pub(crate) trait SelectionRule {
    /// Called once, when the moves at the root have been added to `tree`.
    fn root_expanded(&self, _tree: &mut Tree) {}

    /// Which move from `parent` the next simulation should try: its place among
    /// [`Tree::children`].
    ///
    /// `parent` always has children. A position has none before it is judged or when the game
    /// is over in it, and [`Tree::find_leaf`] ends its walk there, before it would ask for a
    /// move.
    fn choose_child(&self, tree: &Tree, parent: usize) -> usize;

    /// What the finished search found.
    fn result(&self, tree: &Tree) -> SearchResult;
}

/// The place of the move with the highest score, and of the first one if several are equal.
/// `scores` holds the place and the score of each move to compare. `None` if there are none.
pub(crate) fn place_of_best(scores: impl Iterator<Item = (usize, f32)>) -> Option<usize> {
    scores
        .reduce(|best, next| if next.1 > best.1 { next } else { best })
        .map(|(place, _)| place)
}

/// A search for the best move in one position.
///
/// The caller asks for a [`next_leaf`](Self::next_leaf), has it judged and gives it back to
/// [`expand`](Self::expand), until there are no more.
pub(crate) struct TreeSearch {
    tree: Tree,
    rule: Box<dyn SelectionRule>,
    /// Including the first, which only judges the position itself.
    simulations_left: u32,
}

impl TreeSearch {
    /// A search for the best move in `position`, in which the game must not be over.
    pub(crate) fn new(position: Position, settings: &SearchSettings) -> Self {
        let simulations = settings.simulations.get();
        let rule: Box<dyn SelectionRule> = match settings.method {
            SearchMethod::Puct => Box::new(PuctRule::new()),
            SearchMethod::Gumbel => Box::new(GumbelRule::new(simulations)),
        };
        Self::with_rule(position, rule, simulations)
    }

    /// A search for a move in self-play, from `position`, in which the game must not be over.
    /// Unlike [`new`](Self::new), it also tries out other moves than the best ones, by using
    /// random numbers.
    pub(crate) fn exploring(
        position: Position,
        settings: &SearchSettings,
        rng: &mut impl Rng,
    ) -> Self {
        let simulations = settings.simulations.get();
        let rule: Box<dyn SelectionRule> = match settings.method {
            SearchMethod::Puct => Box::new(PuctRule::exploring(rng)),
            SearchMethod::Gumbel => Box::new(GumbelRule::exploring(simulations, rng)),
        };
        Self::with_rule(position, rule, simulations)
    }

    fn with_rule(position: Position, rule: Box<dyn SelectionRule>, simulations: u32) -> Self {
        Self {
            tree: Tree::new(position),
            rule,
            simulations_left: simulations.saturating_add(1),
        }
    }

    /// Runs simulations until one needs a position judged, and returns that, or `None` when
    /// the search is done.
    pub(crate) fn next_leaf(&mut self) -> Option<Leaf> {
        self.next_leaf_before(Deadline::Never)
    }

    /// Like [`next_leaf`](Self::next_leaf), but the search is also done once `deadline` has
    /// passed and it has looked at one move.
    fn next_leaf_before(&mut self, deadline: Deadline) -> Option<Leaf> {
        while self.simulations_left > 0 {
            // The first simulation only judges the position itself. The second is the first
            // to look at a move, and without one there would be no result.
            if self.tree.node(ROOT).visits >= 2 && deadline.has_passed() {
                return None;
            }
            self.simulations_left -= 1;
            let rule = &self.rule;
            let leaf = self
                .tree
                .find_leaf(|tree, parent| rule.choose_child(tree, parent));
            if leaf.is_some() {
                return leaf;
            }
        }
        None
    }

    /// Completes the simulation that found `leaf`.
    pub(crate) fn expand(&mut self, leaf: Leaf, judgment: &Judgment) {
        let is_root = leaf.is_root();
        self.tree.expand(leaf, judgment);
        if is_root {
            self.rule.root_expanded(&mut self.tree);
        }
    }

    /// What the search found. It must be done.
    pub(crate) fn result(&self) -> SearchResult {
        self.rule.result(&self.tree)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::{Duration, Instant};

    use c4_solver::{Score, Solver};
    use c4_test_positions::{position, position_with};
    use proptest::prelude::*;

    use super::*;
    use crate::evaluator::test_evaluators::{JudgeWith, no_idea};

    const METHODS: [SearchMethod; 2] = [SearchMethod::Puct, SearchMethod::Gumbel];

    fn settings(method: SearchMethod, simulations: u32) -> SearchSettings {
        SearchSettings {
            method,
            simulations: NonZeroU32::new(simulations).unwrap(),
        }
    }

    /// What a search in one position finds.
    fn search(
        position: Position,
        settings: &SearchSettings,
        judge: impl FnMut(&Position) -> Judgment,
    ) -> SearchResult {
        let Ok(results) = search_positions(&[position], settings, &mut JudgeWith(judge));
        results[0]
    }

    #[test]
    fn the_place_of_the_best_is_that_of_the_first_highest_score() {
        assert_eq!(place_of_best([].into_iter()), None);
        assert_eq!(place_of_best([(3, -5.0)].into_iter()), Some(3));
        let scores = [(0, -1.0), (2, 0.5), (4, 0.5), (5, 0.1)];
        assert_eq!(place_of_best(scores.into_iter()), Some(2));
    }

    #[test]
    fn both_methods_take_a_win_and_block_a_loss() {
        for method in METHODS {
            // X has three in column 1. Then either side is to move.
            for moves in ["121212", "12121"] {
                let result = search(
                    position(moves),
                    &settings(method, /*simulations=*/ 100),
                    no_idea,
                );
                assert_eq!(result.column.to_string(), "1", "{method:?} after {moves}");
                assert!(result.policy[0] > 0.5, "{method:?}: {result:?}");
            }
        }
    }

    #[test]
    fn the_nets_favorite_is_played_if_the_values_say_nothing() {
        for method in METHODS {
            let result = search(
                Position::new(),
                &settings(method, /*simulations=*/ 32),
                |position| {
                    let mut judgment = no_idea(position);
                    judgment.policy_logits[5] = 4.0;
                    judgment
                },
            );
            assert_eq!(result.column.to_string(), "6", "{method:?}");
            assert!(result.policy[5] > 0.8, "{method:?}: {result:?}");
        }
    }

    #[test]
    fn the_values_overrule_the_nets_favorite() {
        for method in METHODS {
            // Column 6 looks promising, but whoever has a piece in column 2 stands better.
            let result = search(
                Position::new(),
                &settings(method, /*simulations=*/ 200),
                |position| {
                    let mut judgment = no_idea(position);
                    judgment.policy_logits[5] = 1.0;
                    let column = "2".parse().unwrap();
                    let bottom = c4_core::Row::all().next().unwrap();
                    let owner = position.piece_at(c4_core::Cell {
                        column,
                        row: bottom,
                    });
                    judgment.value = match owner {
                        Some(side) if side == position.to_move() => 0.8,
                        Some(_) => -0.8,
                        None => 0.0,
                    };
                    judgment
                },
            );
            assert_eq!(result.column.to_string(), "2", "{method:?}: {result:?}");
        }
    }

    #[test]
    fn each_simulation_judges_at_most_one_position() {
        for method in METHODS {
            for simulations in [1, 7, 50] {
                let judged = Cell::new(0);
                search(
                    Position::new(),
                    &settings(method, simulations),
                    |position| {
                        judged.set(judged.get() + 1);
                        no_idea(position)
                    },
                );
                // The position itself comes first. No game ends this early.
                assert_eq!(judged.get(), simulations + 1, "{method:?}");
            }
        }
    }

    #[test]
    fn a_search_that_is_out_of_time_has_looked_at_one_move() {
        for method in METHODS {
            let judged = Cell::new(0);
            let mut evaluator = JudgeWith(|position: &Position| {
                judged.set(judged.get() + 1);
                let mut judgment = no_idea(position);
                judgment.policy_logits[5] = 4.0;
                judgment
            });
            let Ok(result) = search_position(
                Position::new(),
                &settings(method, /*simulations=*/ 1000),
                &mut evaluator,
                Deadline::At(Instant::now()),
            );
            assert_eq!(judged.get(), 2, "{method:?}");
            // The only move that it had time for is the most promising one.
            assert_eq!(result.column.to_string(), "6", "{method:?}");
            assert_eq!(result.value, 0.0, "{method:?}");
        }
    }

    #[test]
    fn a_search_also_runs_out_of_time_when_all_games_have_ended() {
        // Only the top of column 1 is empty, so the second simulation and all later ones end
        // in a full board, and nothing needs judging any more.
        let position = position("65617356615221567642233737747314144542532");
        let settings = settings(SearchMethod::Puct, /*simulations=*/ u32::MAX);
        let deadline = Deadline::after(Duration::from_millis(10));
        let Ok(result) = search_position(position, &settings, &mut JudgeWith(no_idea), deadline);
        assert_eq!(result.column.to_string(), "1");
        // All its simulations would take many minutes.
        assert!(deadline.has_passed());
    }

    #[test]
    fn the_value_is_that_of_the_position_for_the_side_to_move() {
        for method in METHODS {
            // X is to move, and has three in column 1.
            let wins = search(
                position("121212"),
                &settings(method, /*simulations=*/ 200),
                no_idea,
            );
            assert!(wins.value > 0.9, "{method:?}: {wins:?}");
            // O is to move, and X has 3, 4 and 5 in the bottom row, with both ends open.
            let loses = search(
                position("33445"),
                &settings(method, /*simulations=*/ 500),
                no_idea,
            );
            assert!(loses.value < -0.8, "{method:?}: {loses:?}");
        }
    }

    #[test]
    fn searching_side_by_side_changes_nothing() {
        // In the second, a win is near, so its search ends in finished games.
        let positions = ["", "1212", "4444", "1213"].map(position);
        // Something that differs from position to position.
        let judge = |position: &Position| Judgment {
            policy_logits: std::array::from_fn(|column| {
                (position.key() >> column) as u8 as f32 / 100.0
            }),
            value: (position.key() % 100) as f32 / 100.0 - 0.5,
        };
        for method in METHODS {
            let settings = settings(method, /*simulations=*/ 60);
            let Ok(together) = search_positions(&positions, &settings, &mut JudgeWith(judge));
            for (position, result) in positions.into_iter().zip(together) {
                assert_eq!(result, search(position, &settings, judge), "{method:?}");
            }
        }
    }

    #[test]
    fn a_failing_evaluator_stops_the_search() {
        struct Broken;
        impl Evaluator for Broken {
            type Error = &'static str;

            fn evaluate(&mut self, _: &[Position]) -> Result<Vec<Judgment>, &'static str> {
                Err("broken")
            }
        }
        let result = search_positions(
            &[Position::new()],
            &settings(SearchMethod::Gumbel, /*simulations=*/ 10),
            &mut Broken,
        );
        assert_eq!(result, Err("broken"));
    }

    proptest! {
        #[test]
        fn late_in_the_game_both_methods_keep_the_best_result(
            position in position_with(33..40)
        ) {
            // Even an evaluator that knows nothing is enough here, because the search
            // reaches the end of the game.
            let result_of = |score: Score| score.cmp(&Score::DRAW);
            let scores = Solver::shared().scores_by_column(&position);
            let best = scores.iter().flatten().copied().map(result_of).max();
            for method in METHODS {
                let found = search(position, &settings(method, /*simulations=*/ 2000), no_idea);
                let score = scores[found.column.index()];
                prop_assert_eq!(score.map(result_of), best, "{:?}", method);
            }
        }

        #[test]
        fn the_policy_is_a_probability_for_each_legal_move(
            position in position_with(0..40),
            simulations in 1_u32..60,
        ) {
            for method in METHODS {
                let result = search(position, &settings(method, simulations), no_idea);
                prop_assert!(position.is_legal(result.column));
                prop_assert!((result.policy.iter().sum::<f32>() - 1.0).abs() < 1e-4);
                for column in Column::all() {
                    let share = result.policy[column.index()];
                    prop_assert!(share >= 0.0);
                    prop_assert!(position.is_legal(column) || share == 0.0);
                }
            }
        }
    }
}
