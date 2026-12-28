//! The search of AlphaZero.
//!
//! The move to walk down is the one with the highest sum of two numbers:
//!
//! ```text
//! average value so far  +  C * prior * sqrt(parent's visits) / (1 + own visits)
//! ```
//!
//! The first rewards moves that have done well. The second rewards moves that the
//! evaluator finds promising (the prior) and that were tried rarely, and it shrinks with
//! every visit. For example, take C = 1.5 and a position visited 100 times. A move with
//! prior 0.2 that averaged 0.3 over 59 visits gets 0.3 + 1.5 * 0.2 * 10 / 60 = 0.35. One
//! with the same prior that averaged 0.1 over 9 visits gets 0.1 + 1.5 * 0.2 * 10 / 10 =
//! 0.4, so it is tried next, to find out whether it is really worse. A move that was never
//! tried has no average yet, and counts as a draw. This rule is known as PUCT.
//!
//! In the end we play the most visited move. With enough simulations, a move keeps getting
//! visits only if it stays good while it is looked at closely. The net learns to suggest
//! the moves in proportion to their visits.
//!
//! With few simulations this works less well. Seven moves that share 16 visits get about
//! two each, which says little about which is best, and the net then learns from numbers
//! that are mostly chance.

use c4_core::Column;

use crate::tree::{Node, ROOT, Tree};
use crate::tree_search::{SearchResult, SelectionRule, place_of_best};

/// How much the search explores moves that it has tried rarely: `C` in the module
/// documentation.
const EXPLORATION: f32 = 1.5;

/// Chooses moves as the [module documentation](self) explains.
pub(crate) struct PuctRule;

impl SelectionRule for PuctRule {
    fn choose_child(&self, tree: &Tree, parent: usize) -> usize {
        let parent_visits = tree.node(parent).visits;
        let score = |child: &Node| {
            puct_score(
                child.average_value(),
                child.prior,
                parent_visits,
                child.visits,
            )
        };
        let scores = tree.children(parent).iter().map(score);
        place_of_best(scores.enumerate()).expect("a judged position has legal moves")
    }

    fn result(&self, tree: &Tree) -> SearchResult {
        let children = tree.children(ROOT);
        let total: u32 = children.iter().map(|child| child.visits).sum();
        let mut policy = [0.0; Column::COUNT];
        for child in children {
            policy[child.column.index()] = child.visits as f32 / total as f32;
        }
        let visits = children.iter().map(|child| child.visits as f32);
        let most_visited =
            place_of_best(visits.enumerate()).expect("a judged position has legal moves");
        SearchResult {
            column: children[most_visited].column,
            policy,
        }
    }
}

/// How much a move deserves the next simulation, by the formula in the
/// [module documentation](self).
fn puct_score(average_value: f32, prior: f32, parent_visits: u32, own_visits: u32) -> f32 {
    let exploration = EXPLORATION * prior * (parent_visits as f32).sqrt();
    average_value + exploration / (1 + own_visits) as f32
}

#[cfg(test)]
mod tests {
    use c4_test_positions::position;

    use super::*;
    use crate::Judgment;
    use crate::tree::test_trees::{EVEN, tree_of};

    /// The place of the move at the root that the next simulation tries.
    fn next_at_root(priors: [f32; 7], visited: &[(usize, f32)]) -> usize {
        PuctRule.choose_child(&tree_of(priors, 0.0, visited), ROOT)
    }

    #[test]
    fn a_rarely_tried_move_can_deserve_more_than_a_better_one() {
        // The example in the documentation.
        assert!((puct_score(0.3, 0.2, 100, 59) - 0.35).abs() < 1e-6);
        assert!((puct_score(0.1, 0.2, 100, 9) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn the_first_simulation_tries_the_most_promising_move() {
        let priors = [0.1, 0.1, 0.1, 0.1, 0.3, 0.2, 0.1];
        assert_eq!(next_at_root(priors, &[]), 4);
    }

    #[test]
    fn of_equally_good_moves_the_leftmost_untried_one_comes_next() {
        assert_eq!(next_at_root(EVEN, &[]), 0);
        assert_eq!(next_at_root(EVEN, &[(0, 0.0), (1, 0.0)]), 2);
    }

    #[test]
    fn a_good_move_is_tried_again_and_a_bad_one_is_not() {
        // The root has two visits. An untried move gets 1.5 / 7 * sqrt(2) = 0.30, and a move
        // with one visit its value and half of that.
        assert_eq!(next_at_root(EVEN, &[(0, 0.2)]), 0);
        assert_eq!(next_at_root(EVEN, &[(0, 0.1)]), 1);
        assert_eq!(next_at_root(EVEN, &[(0, -0.5)]), 1);
    }

    #[test]
    fn the_opponent_looks_for_moves_that_are_good_for_the_opponent() {
        // The root's children come right after it in the tree.
        let after_column_4 = ROOT + 4;
        // The first visit to column 4 judges it, and the second tries the opponent's reply in
        // column 1. The values are for the side to move at the root.
        for (value_of_reply, expected) in [(-0.8, 0), (0.8, 1)] {
            let tree = tree_of(EVEN, 0.0, &[(3, 0.0), (3, value_of_reply)]);
            assert_eq!(PuctRule.choose_child(&tree, after_column_4), expected);
        }
    }

    #[test]
    fn the_most_visited_move_is_played_even_if_another_has_a_better_value() {
        let visited = [(1, 0.2), (0, 0.9), (1, 0.2), (3, 0.0)];
        let result = PuctRule.result(&tree_of(EVEN, 0.0, &visited));
        assert_eq!(result.column.to_string(), "2");
        // The policy is the share of the four visits. The one that judged the position itself
        // doesn't count.
        assert_eq!(result.policy, [0.25, 0.5, 0.0, 0.25, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_full_column_gets_no_share_and_does_not_shift_the_others() {
        let mut tree = Tree::new(position("111111"));
        let judgment = Judgment {
            policy_logits: [0.0; Column::COUNT],
            value: 0.0,
        };
        // Judges the position, and then visits the first legal move, which is column 2.
        for _ in 0..2 {
            let leaf = tree.find_leaf(|_, _| 0).unwrap();
            tree.expand(leaf, &judgment);
        }
        let result = PuctRule.result(&tree);
        assert_eq!(result.column.to_string(), "2");
        assert_eq!(result.policy, [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    }
}
