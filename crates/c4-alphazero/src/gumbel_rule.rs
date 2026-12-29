//! Gumbel search, which is made to learn from few simulations.
//!
//! It comes from the paper [Policy improvement by planning with
//! Gumbel](https://openreview.net/forum?id=bERaNdoegnO), and this follows its authors'
//! program, [mctx](https://github.com/google-deepmind/mctx). The search of AlphaZero, in
//! [`puct_rule`](crate::puct_rule), spreads its simulations by a rule of thumb, and with
//! few of them the result can be worse than the net alone. With this one, the paper shows
//! that its choices in self-play are on average at least as good as picking moves with the
//! net's probabilities, as far as the values that it finds are right. It differs in three
//! ways.
//!
//! # 1. At the root, it narrows the moves down
//!
//! All moves first get the same number of visits. Then only the better half goes on, gets
//! more visits, and is halved again, down to two. This is called *sequential halving*. With
//! 32 simulations and 7 moves:
//!
//! | moves left | visits for each | simulations |
//! |---|---|---|
//! | 7 | 1 | 7 |
//! | 3 | 3 more | 9 |
//! | 2 | 5 more, and again until the simulations are used up | 16 |
//!
//! So the simulations go to the decision between the best moves, and not to confirming the
//! first of them. Better means a higher sum of three numbers:
//!
//! ```text
//! noise  +  log(prior)  +  value bonus
//! ```
//!
//! The code uses the net's own number for the move instead of `log(prior)`. It differs by the
//! same amount for all moves from a position, which changes neither their order nor a softmax.
//!
//! The noise is random in self-play, and 0 when we want the best move. It has a *Gumbel*
//! distribution, which gives the search its name and has a special property: the move with
//! the highest `noise + log(prior)` is a random move with exactly the prior as its
//! probability. So the search tries out other moves in step with what the net believes.
//! Once the values are known, the bonus is mostly larger than the noise.
//!
//! # 2. The net learns from the values, not from the visits
//!
//! The visits say little after so few simulations. Instead, the improved policy is the
//! net's own, moved towards the moves that turned out well:
//!
//! ```text
//! improved policy = softmax(log(prior) + value bonus)
//! ```
//!
//! The *value bonus* is the average value of a move, stretched so that the worst move gets 0
//! and the best one 0.1 * (50 + the most visits that any move has). So the more the search
//! has looked at, the more its values count against the net's opinion. For example, two moves
//! have the priors 0.9 and 0.1, and after 10 visits to each the second one turns out better.
//! It gets a bonus of 6, which multiplies its weight by e^6 = 403, and the improved policy is 0.02
//! and 0.98.
//!
//! A move without a visit has no value. It gets the average of the net's value for the
//! position itself and the values of the visited moves, weighted by their priors and
//! visits: see [`missing_value`].
//!
//! # 3. Below the root, it follows the improved policy
//!
//! There, the search goes where the visits so far lag most behind the improved policy of the
//! position. So the visits come out in proportion to it, without any random numbers.

use arrayvec::ArrayVec;
use c4_core::Column;
use rand::Rng;
use rand_distr::{Distribution, Gumbel};

use crate::tree::{Node, ROOT, Tree, softmax};
use crate::tree_search::{SearchResult, SelectionRule, place_of_best};

/// The value bonus of the best move is this many times the most visits of a move, after
/// adding [`BONUS_VISITS`]. Both are the defaults of mctx.
const BONUS_PER_VISIT: f32 = 0.1;

/// See [`BONUS_PER_VISIT`].
const BONUS_VISITS: f32 = 50.0;

/// Values that differ by less than this are the same but for rounding errors, and those must
/// not be stretched.
const SAME_VALUE: f32 = 1e-6;

/// A number for each legal move, from the left.
type MoveNumbers = ArrayVec<f32, { Column::COUNT }>;

/// Chooses moves as the [module documentation](self) explains.
pub(crate) struct GumbelRule {
    /// The noise for each column. All 0 when we want the best move.
    noise: [f32; Column::COUNT],
    /// How many simulations the search has.
    simulations: u32,
}

impl GumbelRule {
    /// The rule to find the best move with this many simulations.
    pub(crate) fn new(simulations: u32) -> Self {
        Self {
            noise: [0.0; Column::COUNT],
            simulations,
        }
    }

    /// The rule for self-play, with noise.
    pub(crate) fn exploring(simulations: u32, rng: &mut impl Rng) -> Self {
        let gumbel = Gumbel::new(0.0, 1.0).expect("the scale is not 0");
        Self {
            noise: std::array::from_fn(|_| gumbel.sample(rng)),
            simulations,
        }
    }

    /// The best of the moves at the root that have `visits` visits, as its place among
    /// [`Tree::children`]. There must be such a move.
    fn best_at_root(&self, tree: &Tree, visits: u32) -> usize {
        let children: &[Node] = tree.children(ROOT);
        let bonuses: MoveNumbers = value_bonuses(tree, ROOT);
        let still_in = children
            .iter()
            .zip(bonuses)
            .enumerate()
            .filter(|(_, (child, _))| child.visits == visits);
        let scores = still_in.map(|(place, (child, bonus))| {
            let noise = self.noise[child.column.index()];
            (place, noise + child.policy_logit + bonus)
        });
        place_of_best(scores).expect("some move has this many visits")
    }
}

impl SelectionRule for GumbelRule {
    fn choose_child(&self, tree: &Tree, parent: usize) -> usize {
        let children = tree.children(parent);
        let done: u32 = children.iter().map(|child| child.visits).sum();
        if parent == ROOT {
            let visits = visits_of_next(children.len() as u32, self.simulations, done);
            return self.best_at_root(tree, visits);
        }
        let improved = improved_policy(tree, parent);
        let lags = children
            .iter()
            .zip(improved)
            .map(|(child, share)| share - child.visits as f32 / (1 + done) as f32);
        place_of_best(lags.enumerate()).expect("a judged position has legal moves")
    }

    fn result(&self, tree: &Tree) -> SearchResult {
        let children = tree.children(ROOT);
        let most_visits = children.iter().map(|child| child.visits).max();
        let best = self.best_at_root(tree, most_visits.unwrap_or(0));
        let mut policy = [0.0; Column::COUNT];
        for (child, share) in children.iter().zip(improved_policy(tree, ROOT)) {
            policy[child.column.index()] = share;
        }
        SearchResult {
            column: children[best].column,
            policy,
            value: children[best].average_value(),
        }
    }
}

/// How many visits the move at the root has that the next simulation goes to, by sequential
/// halving, when `done` of `simulations` have been spent on `moves` moves.
///
/// That is enough to say which moves are still in: only those that were in up to now have as
/// many visits. So the search doesn't have to remember them.
fn visits_of_next(moves: u32, simulations: u32, done: u32) -> u32 {
    // Halving 7 moves down to 1 takes 3 phases, which share the simulations equally.
    let phases = moves.next_power_of_two().ilog2().max(1);
    let mut left = moves;
    // The simulations before the phase, and the visits that each move left then had.
    let (mut before, mut visits_before) = (0, 0);
    loop {
        let visits_each = (simulations / (phases * left)).max(1);
        if done < before + left * visits_each {
            // Within a phase, the moves take turns.
            return visits_before + (done - before) / left;
        }
        before += left * visits_each;
        visits_before += visits_each;
        // With two left, both go on to the end, since comparing them is what matters.
        left = (left / 2).max(2).min(moves);
    }
}

/// The net's policy after what the search has found out, for each move from `parent`.
fn improved_policy(tree: &Tree, parent: usize) -> MoveNumbers {
    let logits: MoveNumbers = tree
        .children(parent)
        .iter()
        .zip(value_bonuses(tree, parent))
        .map(|(child, bonus)| child.policy_logit + bonus)
        .collect();
    softmax(&logits)
}

/// The value bonus of each move from `parent`. See the [module documentation](self).
fn value_bonuses(tree: &Tree, parent: usize) -> MoveNumbers {
    let children = tree.children(parent);
    let missing = missing_value(tree, parent);
    let mut values: MoveNumbers = children
        .iter()
        .map(|child| match child.visits {
            0 => missing,
            _ => child.average_value(),
        })
        .collect();
    let lowest = values.iter().copied().fold(f32::INFINITY, f32::min);
    let highest = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let most_visits = children.iter().map(|child| child.visits).max().unwrap_or(0);
    let highest_bonus = BONUS_PER_VISIT * (BONUS_VISITS + most_visits as f32);
    // If all values are the same, all bonuses are 0, or almost.
    let stretch = highest_bonus / (highest - lowest).max(SAME_VALUE);
    for value in &mut values {
        *value = (*value - lowest) * stretch;
    }
    values
}

/// The value to assume for the moves from `parent` that have not been visited.
///
/// It is the average of two estimates of what `parent`'s position is worth to the side to
/// move. The net's value counts like one visit. The average value of the visited moves,
/// weighted by their priors, counts like as many visits as they have.
fn missing_value(tree: &Tree, parent: usize) -> f32 {
    let mut visits = 0;
    let (mut priors, mut weighted_values) = (0.0, 0.0);
    for child in tree.children(parent) {
        if child.visits > 0 {
            visits += child.visits;
            // A prior can be so small that it is rounded to 0.
            let prior = child.prior.max(f32::MIN_POSITIVE);
            priors += prior;
            weighted_values += prior * child.average_value();
        }
    }
    let judged = tree.node(parent).judged_value;
    if visits == 0 {
        return judged;
    }
    (judged + visits as f32 * weighted_values / priors) / (1 + visits) as f32
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use c4_core::{Position, Side};

    use super::*;
    use crate::evaluator::test_evaluators::JudgeWith;
    use crate::tree::test_trees::{EVEN, tree_of};
    use crate::{Judgment, SearchMethod, SearchSettings, search_positions};

    /// The visits that the chosen move has before each simulation.
    fn schedule(moves: u32, simulations: u32) -> Vec<u32> {
        (0..simulations)
            .map(|done| visits_of_next(moves, simulations, done))
            .collect()
    }

    #[test]
    fn seven_moves_are_halved_down_to_two() {
        let expected = [
            // Seven moves with one visit each.
            [0; 7].to_vec(),
            // Three with three more.
            [[1; 3], [2; 3], [3; 3]].concat(),
            // Two with five more, and again until the end.
            [[4; 2], [5; 2], [6; 2], [7; 2], [8; 2]].concat(),
            [[9; 2], [10; 2], [11; 2]].concat(),
        ];
        assert_eq!(schedule(7, 32), expected.concat());
    }

    #[test]
    fn few_moves_or_simulations_are_no_problem() {
        assert_eq!(schedule(1, 4), [0, 1, 2, 3]);
        assert_eq!(schedule(2, 5), [0, 0, 1, 1, 2]);
        // Not even one for each move.
        assert_eq!(schedule(7, 4), [0, 0, 0, 0]);
    }

    #[test]
    fn a_missing_value_is_between_the_nets_and_those_of_the_visited_moves() {
        let tree = tree_of(EVEN, /*judged_value=*/ 0.3, &[]);
        assert!((missing_value(&tree, ROOT) - 0.3).abs() < 1e-6);
        // Three times the prior, so its value counts three times as much: their average is
        // (3 * 0.8 + 1 * 0.4) / 4 = 0.7, which counts as two visits against one of 0.1.
        let priors = [0.3, 0.1, 0.12, 0.12, 0.12, 0.12, 0.12];
        let tree = tree_of(priors, /*judged_value=*/ 0.1, &[(0, 0.8), (1, 0.4)]);
        let missing = missing_value(&tree, ROOT);
        assert!(
            (missing - (0.1 + 2.0 * 0.7) / 3.0).abs() < 1e-5,
            "{missing}"
        );
    }

    #[test]
    fn the_value_bonuses_run_from_zero_to_a_tenth_of_the_visits() {
        let tree = tree_of(EVEN, /*judged_value=*/ 0.0, &[(0, 0.5), (1, -0.5)]);
        let bonuses = value_bonuses(&tree, ROOT);
        // The most visits are 1, and the missing values are 0, halfway between.
        for (bonus, expected) in bonuses.iter().zip([5.1, 0.0, 2.55, 2.55]) {
            assert!((bonus - expected).abs() < 1e-4, "{bonuses:?}");
        }
    }

    #[test]
    fn without_any_difference_in_value_the_policy_stays_the_nets() {
        let priors = [0.4, 0.1, 0.1, 0.1, 0.1, 0.1, 0.1];
        let tree = tree_of(priors, /*judged_value=*/ 0.2, &[(0, 0.2), (1, 0.2)]);
        for (improved, prior) in improved_policy(&tree, ROOT).iter().zip(priors) {
            assert!((improved - prior).abs() < 1e-4);
        }
    }

    #[test]
    fn a_better_value_moves_the_policy_as_in_the_documentation() {
        // The other five moves are as good as impossible.
        let priors = [0.9, 0.1, 1e-20, 1e-20, 1e-20, 1e-20, 1e-20];
        let visited = [(0, -0.2), (1, 0.2)].repeat(10);
        let improved = improved_policy(&tree_of(priors, /*judged_value=*/ 0.0, &visited), ROOT);
        assert!((improved[0] - 0.02).abs() < 0.005, "{improved:?}");
        assert!((improved[1] - 0.98).abs() < 0.005, "{improved:?}");
    }

    #[test]
    fn of_the_most_visited_moves_the_best_is_chosen() {
        // The first move has the best value, but was dropped after one visit.
        let visited = [(0, 0.9), (1, 0.1), (1, 0.1), (2, 0.3), (2, 0.3)];
        let tree = tree_of(EVEN, /*judged_value=*/ 0.0, &visited);
        let rule = GumbelRule::new(/*simulations=*/ 5);
        assert_eq!(rule.result(&tree).column.to_string(), "3");
    }

    #[test]
    fn noise_changes_the_move_but_not_what_the_net_learns() {
        let visited = [(0, 0.1), (1, 0.1), (2, 0.1)];
        let tree = tree_of(EVEN, /*judged_value=*/ 0.0, &visited);
        let without = GumbelRule::new(/*simulations=*/ 3).result(&tree);
        let mut with = GumbelRule::new(/*simulations=*/ 3);
        with.noise[2] = 100.0;
        let with = with.result(&tree);
        assert_eq!(without.column.to_string(), "1");
        assert_eq!(with.column.to_string(), "3");
        assert_eq!(with.policy, without.policy);
    }

    #[test]
    fn rounding_errors_are_not_taken_for_differences_in_value() {
        // Every position is worth the same to the first side, so the search finds nothing
        // out, and the policy has to stay the net's.
        for hundredths in 1..100 {
            let value = hundredths as f32 / 100.0;
            let mut evaluator = JudgeWith(|position: &Position| {
                let mut policy_logits = [0.0; Column::COUNT];
                policy_logits[3] = 1.0;
                Judgment {
                    policy_logits,
                    value: match position.to_move() {
                        Side::First => value,
                        Side::Second => -value,
                    },
                }
            });
            let settings = SearchSettings {
                method: SearchMethod::Gumbel,
                simulations: NonZeroU32::new(100).unwrap(),
            };
            let Ok(results) = search_positions(&[Position::new()], &settings, &mut evaluator);
            let prior = 1_f32.exp() / (1_f32.exp() + 6.0);
            let improved = results[0].policy[3];
            assert!((improved - prior).abs() < 0.01, "{value}: {improved}");
        }
    }
}
