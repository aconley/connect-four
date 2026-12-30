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
//!
//! In play, but not in self-play, the tree also knows some
//! [results for certain](crate::proven_result). Then the search doesn't look at moves that
//! lose any more, and doesn't play them as long as there is another. If it knows the result
//! of the position itself, it plays the move that leads to it, however often it has looked at
//! that: the quickest win that it knows, or the slowest loss.

use c4_core::Column;
use rand::Rng;
use rand_distr::{Distribution, Exp1};

use crate::proven_result::ProvenResult;
use crate::tree::{Node, ROOT, Tree};
use crate::tree_search::{SearchResult, SelectionRule, place_of_best};

/// How much the search explores moves that it has tried rarely: `C` in the module
/// documentation.
const EXPLORATION: f32 = 1.5;

/// How much of the priors at the root is replaced by random numbers in self-play.
const ROOT_NOISE: f32 = 0.25;

/// Chooses moves as the [module documentation](self) explains.
pub(crate) struct PuctRule {
    /// For self-play, a random number for each column. See [`exploring`](Self::exploring).
    root_noise: Option<[f32; Column::COUNT]>,
}

impl PuctRule {
    /// The rule to find the best move.
    pub(crate) fn new() -> Self {
        Self { root_noise: None }
    }

    /// The rule for self-play. It mixes random numbers into the priors at the root, so that
    /// once in a while the search looks closely at a move that the net thinks nothing of,
    /// and the net finds out if that was wrong.
    pub(crate) fn exploring(rng: &mut impl Rng) -> Self {
        Self {
            root_noise: Some(std::array::from_fn(|_| Exp1.sample(rng))),
        }
    }
}

impl SelectionRule for PuctRule {
    fn root_expanded(&self, tree: &mut Tree) {
        let Some(noise) = self.root_noise else {
            return;
        };
        // The random numbers have to add up to 1, like the priors. They come from an
        // exponential distribution, and dividing those by their sum makes all such numbers
        // equally likely. That usually favors a few moves clearly. It is a Dirichlet
        // distribution with parameter 1.
        let children = tree.children_mut(ROOT);
        let noise_of = |child: &Node| noise[child.column.index()];
        let total: f32 = children.iter().map(noise_of).sum();
        for child in children {
            child.prior = (1.0 - ROOT_NOISE) * child.prior + ROOT_NOISE * noise_of(child) / total;
        }
    }

    fn choose_child(&self, tree: &Tree, parent: usize) -> usize {
        let parent_visits = tree.node(parent).visits;
        let score =
            |child: &Node| puct_score(child.value(), child.prior, parent_visits, child.visits);
        let scores = tree
            .children(parent)
            .iter()
            .enumerate()
            .filter(|(_, child)| !is_lost(child))
            .map(|(place, child)| (place, score(child)));
        // If all moves lost, the result of `parent` would be known, and nobody would ask.
        place_of_best(scores).expect("some move may still be good")
    }

    fn result(&self, tree: &Tree) -> SearchResult {
        let children = tree.children(ROOT);
        let total: u32 = children.iter().map(|child| child.visits).sum();
        let mut policy = [0.0; Column::COUNT];
        for child in children {
            policy[child.column.index()] = child.visits as f32 / total as f32;
        }
        let best = best_move(tree);
        SearchResult {
            column: best.column,
            policy,
            value: best.value(),
        }
    }
}

/// The move to play at the root of `tree`, which must have been judged.
pub(crate) fn best_move(tree: &Tree) -> &Node {
    let children = tree.children(ROOT);
    if tree.node(ROOT).proven.is_some() {
        return children
            .iter()
            .filter_map(|child| Some((child, child.proven?)))
            .max_by_key(|(_, result)| result.desirability())
            .map(|(child, _)| child)
            .expect("a proven result comes from that of a move");
    }
    let candidates = children
        .iter()
        .enumerate()
        .filter(|(_, child)| !is_lost(child));
    // It can happen that all moves that were looked at are lost. Then the net has to say which
    // of the others to play.
    let none_visited = candidates.clone().all(|(_, child)| child.visits == 0);
    let scores = candidates.map(|(place, child)| {
        let score = if none_visited {
            child.prior
        } else {
            child.visits as f32
        };
        (place, score)
    });
    &children[place_of_best(scores).expect("if all moves lost, the result would be proven")]
}

/// Whether the move to `node` certainly loses.
fn is_lost(node: &Node) -> bool {
    matches!(node.proven, Some(ProvenResult::Loss { .. }))
}

/// How much a move deserves the next simulation, by the formula in the
/// [module documentation](self).
fn puct_score(average_value: f32, prior: f32, parent_visits: u32, own_visits: u32) -> f32 {
    let exploration = EXPLORATION * prior * (parent_visits as f32).sqrt();
    average_value + exploration / (1 + own_visits) as f32
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use c4_test_positions::position;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    use super::*;
    use crate::Judgment;
    use crate::tree::test_trees::{EVEN, tree_of};

    /// The place of the move at the root that the next simulation tries.
    fn next_at_root(priors: [f32; 7], visited: &[(usize, f32)]) -> usize {
        PuctRule::new().choose_child(&tree_of(priors, /*judged_value=*/ 0.0, visited), ROOT)
    }

    #[test]
    fn a_rarely_tried_move_can_deserve_more_than_a_better_one() {
        // The example in the documentation.
        let (prior, parent_visits) = (0.2, 100);
        let often_tried = puct_score(0.3, prior, parent_visits, /*own_visits=*/ 59);
        let rarely_tried = puct_score(0.1, prior, parent_visits, /*own_visits=*/ 9);
        assert!((often_tried - 0.35).abs() < 1e-6);
        assert!((rarely_tried - 0.4).abs() < 1e-6);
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
            let tree = tree_of(
                EVEN,
                /*judged_value=*/ 0.0,
                &[(3, 0.0), (3, value_of_reply)],
            );
            assert_eq!(
                PuctRule::new().choose_child(&tree, after_column_4),
                expected
            );
        }
    }

    #[test]
    fn the_most_visited_move_is_played_even_if_another_has_a_better_value() {
        let visited = [(1, 0.2), (0, 0.9), (1, 0.2), (3, 0.0)];
        let result = PuctRule::new().result(&tree_of(EVEN, /*judged_value=*/ 0.0, &visited));
        assert_eq!(result.column.to_string(), "2");
        // The policy is the share of the four visits. The one that judged the position itself
        // doesn't count.
        assert_eq!(result.policy, [0.25, 0.5, 0.0, 0.25, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn if_all_visited_moves_lose_the_most_promising_other_one_is_played() {
        // X threatens to win in column 7. After any other move of O, it does.
        let mut tree = Tree::proving_results(position("72727"));
        let judgment = Judgment {
            policy_logits: [0.0, 0.0, 0.0, 0.0, 0.0, 2.0, 1.0],
            value: 0.0,
        };
        // Judges the position, and then its favorite, column 6.
        for _ in 0..2 {
            tree.find_leaf(|_, _| 5).unwrap();
            tree.expand(&judgment);
        }
        assert_eq!(best_move(&tree).column.to_string(), "7");
    }

    #[test]
    fn noise_replaces_a_quarter_of_the_priors_and_favors_other_moves_each_time() {
        let mut rng = StdRng::seed_from_u64(1);
        let mut favorites = HashSet::new();
        for _ in 0..50 {
            let mut tree = tree_of(EVEN, /*judged_value=*/ 0.0, &[]);
            let rule = PuctRule::exploring(&mut rng);
            rule.root_expanded(&mut tree);
            let priors = tree.children(ROOT).iter().map(|child| child.prior);
            assert!((priors.clone().sum::<f32>() - 1.0).abs() < 1e-5);
            // Each keeps three quarters of its own.
            assert!(priors.clone().all(|prior| prior >= 0.75 / 7.0));
            favorites.insert(rule.choose_child(&tree, ROOT));
        }
        assert_eq!(favorites.len(), 7);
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
            tree.find_leaf(|_, _| 0).unwrap();
            tree.expand(&judgment);
        }
        let result = PuctRule::new().result(&tree);
        assert_eq!(result.column.to_string(), "2");
        assert_eq!(result.policy, [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    }
}
