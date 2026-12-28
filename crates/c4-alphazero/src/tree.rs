//! The tree that a search grows, without the rules for where it grows.

use std::ops::Range;

use arrayvec::ArrayVec;
use c4_core::{Column, Outcome, Position};

use crate::Judgment;

/// The index of the node that stands for the position that the search started from.
pub(crate) const ROOT: usize = 0;

/// A position in the tree, and the move that led to it. The root has no such move, and
/// its `column` means nothing.
pub(crate) struct Node {
    pub(crate) column: Column,
    /// How promising the evaluator found the move, as a probability.
    pub(crate) prior: f32,
    /// The logarithm of `prior`.
    pub(crate) log_prior: f32,
    /// How many simulations went through this node.
    pub(crate) visits: u32,
    /// The sum of the values that those simulations found, for the side that made the
    /// move. In `f64`, because rounding errors add up over many visits, and Gumbel search
    /// stretches small differences.
    total_value: f64,
    /// The evaluator's value of the position, for the side to move there. 0 until it has
    /// judged it.
    pub(crate) judged_value: f32,
    /// The indices of the positions after each legal move. Empty until the position has
    /// been judged.
    children: Range<usize>,
}

impl Node {
    fn new(column: Column, prior: f32, log_prior: f32) -> Self {
        Self {
            column,
            prior,
            log_prior,
            visits: 0,
            total_value: 0.0,
            judged_value: 0.0,
            children: 0..0,
        }
    }

    /// The average value for the side that made the move, or 0 (a draw) before the first
    /// visit.
    pub(crate) fn average_value(&self) -> f32 {
        (self.total_value / f64::from(self.visits.max(1))) as f32
    }
}

/// A position that is new to the tree and has to be judged.
pub(crate) struct Leaf {
    pub(crate) position: Position,
    /// The nodes from the root to this position, both included.
    path: Vec<usize>,
}

impl Leaf {
    /// Whether this is the position that the search started from.
    pub(crate) fn is_root(&self) -> bool {
        self.path == [ROOT]
    }
}

/// All positions that a search has looked at, and what it found out about them.
pub(crate) struct Tree {
    root_position: Position,
    /// All nodes, starting with the root. The children of a node are next to each other,
    /// in the order of their columns.
    nodes: Vec<Node>,
}

impl Tree {
    /// A tree of only `root_position`, in which the game must not be over.
    pub(crate) fn new(root_position: Position) -> Self {
        let no_move = Column::all().next().expect("the board has columns");
        Self {
            root_position,
            nodes: vec![Node::new(no_move, 1.0, 0.0)],
        }
    }

    pub(crate) fn node(&self, node: usize) -> &Node {
        &self.nodes[node]
    }

    /// The nodes after each legal move in the position of `parent`, from the left. Empty
    /// if that has not been judged.
    pub(crate) fn children(&self, parent: usize) -> &[Node] {
        &self.nodes[self.nodes[parent].children.clone()]
    }

    /// The same as [`children`](Self::children), to change them.
    pub(crate) fn children_mut(&mut self, parent: usize) -> &mut [Node] {
        let children = self.nodes[parent].children.clone();
        &mut self.nodes[children]
    }

    /// Walks from the root to a position that has to be judged, and returns it.
    ///
    /// If the walk ends in a finished game instead, backs up its result, which completes
    /// the simulation, and returns `None`. `choose_child` says which way to go: it gets a
    /// node with children, and returns the place of one of them among
    /// [`children`](Self::children).
    pub(crate) fn find_leaf(
        &mut self,
        choose_child: impl Fn(&Self, usize) -> usize,
    ) -> Option<Leaf> {
        let mut position = self.root_position;
        let mut path = vec![ROOT];
        let mut node = ROOT;
        while !self.nodes[node].children.is_empty() {
            node = self.nodes[node].children.start + choose_child(self, node);
            position = position.after(self.nodes[node].column);
            path.push(node);
        }
        let Some(outcome) = position.outcome() else {
            return Some(Leaf { position, path });
        };
        let value = match outcome {
            // Only the side that has just moved can have won.
            Outcome::Win(_) => 1.0,
            Outcome::Draw => 0.0,
        };
        self.back_up(&path, value);
        None
    }

    /// Adds the moves from `leaf` to the tree, and completes the simulation.
    pub(crate) fn expand(&mut self, leaf: Leaf, judgment: &Judgment) {
        let columns: ArrayVec<Column, { Column::COUNT }> = leaf.position.legal_moves().collect();
        let logits: ArrayVec<f32, { Column::COUNT }> = columns
            .iter()
            .map(|column| judgment.policy_logits[column.index()])
            .collect();
        let priors = log_softmax(&logits);

        let first = self.nodes.len();
        let children = columns.iter().zip(&priors);
        self.nodes
            .extend(children.map(|(&column, &log)| Node::new(column, log.exp(), log)));
        let node = leaf.path[leaf.path.len() - 1];
        self.nodes[node].children = first..self.nodes.len();
        self.nodes[node].judged_value = judgment.value;
        // The judgment is for the side to move, and a node's value is for the side that
        // moved there.
        self.back_up(&leaf.path, -judgment.value);
    }

    /// Counts a simulation at every node of `path`. `value` is for the side that made the
    /// last move of the path.
    fn back_up(&mut self, path: &[usize], value: f32) {
        let mut value = value;
        for &node in path.iter().rev() {
            self.nodes[node].visits += 1;
            self.nodes[node].total_value += f64::from(value);
            // The move before was made by the other side.
            value = -value;
        }
    }
}

/// The logarithms of the probabilities that a softmax makes of `logits`.
pub(crate) fn log_softmax(logits: &[f32]) -> ArrayVec<f32, { Column::COUNT }> {
    // Without the highest one, the exponential of a large logit could be infinite.
    let highest = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let sum: f32 = logits.iter().map(|logit| (logit - highest).exp()).sum();
    logits
        .iter()
        .map(|logit| logit - highest - sum.ln())
        .collect()
}

#[cfg(test)]
pub(crate) mod test_trees {
    //! Small trees for the tests of the rules.

    use c4_core::Side;

    use super::*;

    /// The same prior for all seven moves.
    pub(crate) const EVEN: [f32; 7] = [1.0 / 7.0; 7];

    /// The tree of the empty board, which the net judges with these `priors` and this value,
    /// after a visit to each of the `visited` moves. Those are places among the moves, with
    /// the value that the net then gives, for the side to move at the root.
    ///
    /// A second visit to a move goes on to the leftmost reply, a third to the next reply, and
    /// so on.
    pub(crate) fn tree_of(priors: [f32; 7], judged_value: f32, visited: &[(usize, f32)]) -> Tree {
        let mut tree = Tree::new(Position::new());
        let leaf = tree.find_leaf(|_, _| unreachable!()).unwrap();
        let judgment = Judgment {
            policy_logits: priors.map(f32::ln),
            value: judged_value,
        };
        tree.expand(leaf, &judgment);
        for &(place, value) in visited {
            let leaf = tree.find_leaf(|tree, parent| match parent {
                ROOT => place,
                // The least visited, so that no game ends.
                _ => (0..tree.children(parent).len())
                    .min_by_key(|&reply| tree.children(parent)[reply].visits)
                    .unwrap(),
            });
            let leaf = leaf.unwrap();
            let judgment = Judgment {
                policy_logits: [0.0; Column::COUNT],
                value: match leaf.position.to_move() {
                    Side::First => value,
                    Side::Second => -value,
                },
            };
            tree.expand(leaf, &judgment);
        }
        tree
    }
}

#[cfg(test)]
mod tests {
    use c4_test_positions::position;

    use super::*;

    #[test]
    fn a_softmax_keeps_the_ratios_and_adds_up_to_one() {
        // e^0 : e^ln(3) is 1 : 3, wherever the logits start.
        for start in [0.0, 1000.0, -1000.0] {
            let logs = log_softmax(&[start, start + 3_f32.ln()]);
            assert!((logs[0].exp() - 0.25).abs() < 1e-4, "{logs:?}");
            assert!((logs[1].exp() - 0.75).abs() < 1e-4, "{logs:?}");
        }
    }

    #[test]
    fn full_columns_get_no_child_and_no_share_of_the_prior() {
        let mut tree = Tree::new(position("111111"));
        let leaf = tree.find_leaf(|_, _| unreachable!()).unwrap();
        let mut policy_logits = [0.0; Column::COUNT];
        policy_logits[0] = 100.0;
        let judgment = Judgment {
            policy_logits,
            value: 0.0,
        };
        tree.expand(leaf, &judgment);
        let children = tree.children(ROOT);
        assert_eq!(children.len(), 6);
        for (child, name) in children.iter().zip(["2", "3", "4", "5", "6", "7"]) {
            assert_eq!(child.column.to_string(), name);
            assert!((child.prior - 1.0 / 6.0).abs() < 1e-6);
        }
    }

    #[test]
    fn a_value_changes_its_sign_on_the_way_to_the_root() {
        let mut tree = Tree::new(Position::new());
        for value in [0.0, 0.5] {
            let leaf = tree.find_leaf(|_, _| 3).unwrap();
            let policy_logits = [0.0; Column::COUNT];
            let judgment = Judgment {
                policy_logits,
                value,
            };
            tree.expand(leaf, &judgment);
        }
        // After the move into column 4, the opponent stands well there.
        assert_eq!(tree.children(ROOT)[3].average_value(), -0.5);
        // The root's value is for the side that is not to move. It has two visits.
        assert_eq!(tree.node(ROOT).average_value(), 0.25);
    }
}
