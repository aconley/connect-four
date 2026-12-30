//! The tree that a search grows, without the rules for where it grows.

use std::ops::Range;

use arrayvec::ArrayVec;
use c4_core::{Column, Position};

use crate::Judgment;
use crate::proven_result::ProvenResult;

/// The index of the node that stands for the position that the search started from.
pub(crate) const ROOT: usize = 0;

/// How many nodes a new tree has room for. A larger tree has to be copied to a larger place
/// as it grows, and this saves the first few times.
const FIRST_CAPACITY: usize = 256;

/// A position in the tree, and the move that led to it. The root has no such move, and
/// its `column` means nothing.
///
/// Most of the time of a search goes into reading nodes from memory, so they are kept small.
#[derive(Clone)]
pub(crate) struct Node {
    pub(crate) column: Column,
    /// How promising the evaluator found the move, as a probability.
    pub(crate) prior: f32,
    /// The evaluator's number for the move, before the softmax that makes a probability of it.
    /// It is the logarithm of that probability plus a constant, which is the same for all
    /// moves from a position.
    pub(crate) policy_logit: f32,
    /// How many simulations went through this node.
    pub(crate) visits: u32,
    /// The sum of the values that those simulations found, for the side that made the
    /// move. In `f64`, because rounding errors add up over many visits, and Gumbel search
    /// stretches small differences.
    total_value: f64,
    /// The evaluator's value of the position, for the side to move there. 0 until it has
    /// judged it.
    pub(crate) judged_value: f32,
    /// The index of the position after the leftmost legal move. The others follow it. Means
    /// nothing until the position has been judged.
    first_child: u32,
    /// How many legal moves there are. 0 until the position has been judged.
    child_count: u8,
    /// How the game ends from here for the side that made the move, if that is certain.
    pub(crate) proven: Option<ProvenResult>,
}

impl Node {
    fn new(column: Column, prior: f32, policy_logit: f32) -> Self {
        Self {
            column,
            prior,
            policy_logit,
            visits: 0,
            total_value: 0.0,
            judged_value: 0.0,
            first_child: 0,
            child_count: 0,
            proven: None,
        }
    }

    /// The value for the side that made the move: the exact one if the result is proven, and
    /// otherwise the average so far, or 0 (a draw) before the first visit.
    pub(crate) fn value(&self) -> f32 {
        if let Some(result) = self.proven {
            return result.value();
        }
        (self.total_value / f64::from(self.visits.max(1))) as f32
    }

    /// The indices of the positions after each legal move. Empty until the position has been
    /// judged.
    fn children(&self) -> Range<usize> {
        let first = self.first_child as usize;
        first..first + usize::from(self.child_count)
    }
}

/// All positions that a search has looked at, and what it found out about them.
pub(crate) struct Tree {
    root_position: Position,
    /// All nodes, starting with the root. The children of a node are next to each other,
    /// in the order of their columns.
    nodes: Vec<Node>,
    /// The nodes that the latest simulation went through, from the root on. Kept here, so
    /// that not every simulation has to allocate memory for it.
    path: Vec<usize>,
    /// The position at the end of `path`.
    leaf: Position,
    /// Whether to look for results that are certain. If not, no node is ever proven.
    proves_results: bool,
}

impl Tree {
    /// A tree of only `root_position`, in which the game must not be over. It doesn't look for
    /// [proven results](crate::proven_result).
    pub(crate) fn new(root_position: Position) -> Self {
        let no_move = Column::all().next().expect("the board has columns");
        let mut nodes = Vec::with_capacity(FIRST_CAPACITY);
        nodes.push(Node::new(
            no_move, /*prior=*/ 1.0, /*policy_logit=*/ 0.0,
        ));
        Self {
            root_position,
            nodes,
            path: Vec::new(),
            leaf: root_position,
            proves_results: false,
        }
    }

    /// Like [`new`](Self::new), but the tree also finds out which results are certain.
    pub(crate) fn proving_results(root_position: Position) -> Self {
        Self {
            proves_results: true,
            ..Self::new(root_position)
        }
    }

    /// The part of the tree from `position` on, as a tree of its own. `None` if `position` is
    /// not in this tree, or more than two moves after its root.
    pub(crate) fn into_subtree(self, position: Position) -> Option<Self> {
        let new_root = self.find(position)?;
        if new_root == ROOT {
            return Some(self);
        }
        // Copies the nodes level by level. A node that has been copied still says where its
        // children are in the old tree, until its turn comes: then they are copied to the end,
        // and it gets their new place.
        let mut nodes = Vec::with_capacity(FIRST_CAPACITY);
        nodes.push(self.nodes[new_root].clone());
        let mut next = 0;
        while next < nodes.len() {
            let children = nodes[next].children();
            nodes[next].first_child = node_index(nodes.len());
            nodes.extend_from_slice(&self.nodes[children]);
            next += 1;
        }
        Some(Self {
            root_position: position,
            nodes,
            path: self.path,
            leaf: position,
            proves_results: self.proves_results,
        })
    }

    /// The node of `position`, if it is at most two moves after the root.
    fn find(&self, position: Position) -> Option<usize> {
        if self.root_position == position {
            return Some(ROOT);
        }
        for child in self.nodes[ROOT].children() {
            let after_move = self.root_position.after(self.nodes[child].column);
            if after_move == position {
                return Some(child);
            }
            let mut replies = self.nodes[child].children();
            let found =
                replies.find(|&reply| after_move.after(self.nodes[reply].column) == position);
            if found.is_some() {
                return found;
            }
        }
        None
    }

    pub(crate) fn node(&self, node: usize) -> &Node {
        &self.nodes[node]
    }

    /// The nodes after each legal move in the position of `parent`, from the left. Empty
    /// if that has not been judged.
    pub(crate) fn children(&self, parent: usize) -> &[Node] {
        &self.nodes[self.nodes[parent].children()]
    }

    /// The same as [`children`](Self::children), to change them.
    pub(crate) fn children_mut(&mut self, parent: usize) -> &mut [Node] {
        let children = self.nodes[parent].children();
        &mut self.nodes[children]
    }

    /// Walks from the root to a position that has to be judged, and returns it.
    ///
    /// If the walk ends in a position whose result is certain instead, such as a finished game,
    /// backs up that result, which completes the simulation, and returns `None`. `choose_child`
    /// says which way to go: it gets a node with children, and returns the place of one of
    /// them among [`children`](Self::children).
    pub(crate) fn find_leaf(
        &mut self,
        choose_child: impl Fn(&Self, usize) -> usize,
    ) -> Option<Position> {
        let mut position = self.root_position;
        self.path.clear();
        self.path.push(ROOT);
        let mut node = ROOT;
        while self.nodes[node].child_count > 0 && self.nodes[node].proven.is_none() {
            node = self.nodes[node].first_child as usize + choose_child(self, node);
            position = position.after(self.nodes[node].column);
            self.path.push(node);
        }
        let result = self.nodes[node]
            .proven
            .or_else(|| position.outcome().map(ProvenResult::of_finished_game));
        if let Some(result) = result {
            self.back_up(result.value());
            return None;
        }
        self.leaf = position;
        Some(position)
    }

    /// Adds the moves from the position that [`find_leaf`](Self::find_leaf) has just returned
    /// to the tree, and completes the simulation. `judgment` is that of the position.
    pub(crate) fn expand(&mut self, judgment: &Judgment) {
        let columns: ArrayVec<Column, { Column::COUNT }> = self.leaf.legal_moves().collect();
        let logits: ArrayVec<f32, { Column::COUNT }> = columns
            .iter()
            .map(|column| judgment.policy_logits[column.index()])
            .collect();
        let priors = softmax(&logits);

        let first_child = node_index(self.nodes.len());
        let children = columns.iter().zip(priors).zip(logits);
        self.nodes
            .extend(children.map(|((&column, prior), logit)| Node::new(column, prior, logit)));
        let node = self.path[self.path.len() - 1];
        debug_assert_eq!(self.nodes[node].child_count, 0, "it is new to the tree");
        self.nodes[node].first_child = first_child;
        self.nodes[node].child_count = columns.len() as u8;
        self.nodes[node].judged_value = judgment.value;
        if self.proves_results {
            // A game that ends with the next piece is found without a simulation for it.
            let leaf = self.leaf;
            for child in self.children_mut(node) {
                let outcome = leaf.after(child.column).outcome();
                child.proven = outcome.map(ProvenResult::of_finished_game);
            }
            self.prove_path();
        }
        // The judgment is for the side to move, and a node's value is for the side that
        // moved there.
        self.back_up(-judgment.value);
    }

    /// Finds out which results on the path have become certain by the moves that were added at
    /// its end.
    fn prove_path(&mut self) {
        for &node in self.path.iter().rev() {
            let after_moves = self.children(node).iter().map(|child| child.proven);
            let Some(result) = ProvenResult::from_moves(after_moves) else {
                // Then nothing has changed for the positions before either.
                return;
            };
            // It is for the side to move, and a node's is for the side that moved there.
            self.nodes[node].proven = Some(result.for_opponent());
        }
    }

    /// Counts a simulation at every node of its path. `value` is for the side that made the
    /// last move of the path.
    fn back_up(&mut self, value: f32) {
        let mut value = value;
        for &node in self.path.iter().rev() {
            // What was proven in this simulation is better than what it was judged to be.
            if let Some(result) = self.nodes[node].proven {
                value = result.value();
            }
            self.nodes[node].visits += 1;
            self.nodes[node].total_value += f64::from(value);
            // The move before was made by the other side.
            value = -value;
        }
    }
}

/// `index` as a [`Node`] stores it.
fn node_index(index: usize) -> u32 {
    u32::try_from(index).expect("no tree gets that large")
}

/// Probabilities that add up to 1, in proportion to the exponentials of `logits`.
pub(crate) fn softmax(logits: &[f32]) -> ArrayVec<f32, { Column::COUNT }> {
    // Without the highest one, the exponential of a large logit could be infinite.
    let highest = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut shares: ArrayVec<f32, { Column::COUNT }> =
        logits.iter().map(|logit| (logit - highest).exp()).collect();
    let sum: f32 = shares.iter().sum();
    for share in &mut shares {
        *share /= sum;
    }
    shares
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
        tree.find_leaf(|_, _| unreachable!()).unwrap();
        let judgment = Judgment {
            policy_logits: priors.map(f32::ln),
            value: judged_value,
        };
        tree.expand(&judgment);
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
                value: match leaf.to_move() {
                    Side::First => value,
                    Side::Second => -value,
                },
            };
            tree.expand(&judgment);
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
            let shares = softmax(&[start, start + 3_f32.ln()]);
            assert!((shares[0] - 0.25).abs() < 1e-4, "{shares:?}");
            assert!((shares[1] - 0.75).abs() < 1e-4, "{shares:?}");
        }
    }

    #[test]
    fn a_node_takes_32_bytes() {
        // A larger node makes the search slower.
        assert_eq!(size_of::<Node>(), 32);
    }

    #[test]
    fn full_columns_get_no_child_and_no_share_of_the_prior() {
        let mut tree = Tree::new(position("111111"));
        tree.find_leaf(|_, _| unreachable!()).unwrap();
        let mut policy_logits = [0.0; Column::COUNT];
        policy_logits[0] = 100.0;
        let judgment = Judgment {
            policy_logits,
            value: 0.0,
        };
        tree.expand(&judgment);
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
            tree.find_leaf(|_, _| 3).unwrap();
            let policy_logits = [0.0; Column::COUNT];
            let judgment = Judgment {
                policy_logits,
                value,
            };
            tree.expand(&judgment);
        }
        // After the move into column 4, the opponent stands well there.
        assert_eq!(tree.children(ROOT)[3].value(), -0.5);
        // The root's value is for the side that is not to move. It has two visits.
        assert_eq!(tree.node(ROOT).value(), 0.25);
    }

    /// What is left of a small tree of the empty board after `moves`. Column 4 has been
    /// visited four times there: itself, and then its replies in columns 1 to 3.
    fn small_subtree_after(moves: &str) -> Tree {
        let visited = [(3, 0.0), (3, 0.5), (0, 0.0), (3, -0.5), (3, 1.0)];
        let tree = test_trees::tree_of(test_trees::EVEN, 0.0, &visited);
        tree.into_subtree(position(moves)).unwrap()
    }

    #[test]
    fn the_new_root_keeps_its_visits_and_its_value() {
        let subtree = small_subtree_after("4");
        assert_eq!(subtree.node(ROOT).visits, 4);
        assert_eq!(subtree.node(ROOT).value(), 0.25);
    }

    #[test]
    fn the_children_of_the_new_root_keep_their_visits_and_values() {
        let subtree = small_subtree_after("4");
        let replies = subtree.children(ROOT);
        let visits: Vec<u32> = replies.iter().map(|reply| reply.visits).collect();
        assert_eq!(visits, [1, 1, 1, 0, 0, 0, 0]);
        // For the opponent, who made the replies.
        assert_eq!(replies[0].value(), -0.5);
        assert_eq!(replies[1].value(), 0.5);
        assert_eq!(replies[2].value(), -1.0);
    }

    #[test]
    fn a_subtree_can_start_two_moves_after_the_root() {
        let subtree = small_subtree_after("42");
        assert_eq!(subtree.node(ROOT).visits, 1);
        assert_eq!(subtree.children(ROOT).len(), 7);
    }

    #[test]
    fn a_subtree_can_start_at_a_position_without_visits() {
        let subtree = small_subtree_after("47");
        assert_eq!(subtree.node(ROOT).visits, 0);
        assert!(subtree.children(ROOT).is_empty());
    }

    #[test]
    fn a_proof_replaces_the_judgment_and_reaches_the_moves_before() {
        // X has three in column 1, and O ignores that with its favorite, column 3.
        let mut tree = Tree::proving_results(position("12121"));
        for _ in 0..2 {
            tree.find_leaf(|_, _| 2).unwrap();
            // Wrongly finds that both sides stand well.
            let judgment = Judgment {
                policy_logits: [0.0; Column::COUNT],
                value: 0.5,
            };
            tree.expand(&judgment);
        }
        let ignores = &tree.children(ROOT)[2];
        // For O, who made the move. X still has to drop one piece.
        assert_eq!(ignores.proven, Some(ProvenResult::Loss { pieces_left: 1 }));
        assert_eq!(ignores.value(), -1.0);
        // O has other moves, so nothing is proven for the position itself. For X, it got -0.5
        // from the judgment and 1 from the proof.
        assert_eq!(tree.node(ROOT).proven, None);
        assert_eq!(tree.node(ROOT).value(), 0.25);
    }

    /// A tree of `simulations` simulations, with something different in every node.
    fn varied_tree(simulations: u32) -> Tree {
        let mut tree = Tree::proving_results(Position::new());
        for simulation in 0..simulations {
            // Always one of the first two moves, so that the tree gets deep.
            let leaf = tree.find_leaf(|tree, parent| tree.node(parent).visits as usize % 2);
            if leaf.is_some() {
                let judgment = Judgment {
                    policy_logits: std::array::from_fn(|column| {
                        ((simulation as usize + column) % 5) as f32
                    }),
                    value: (simulation % 9) as f32 / 9.0 - 0.5,
                };
                tree.expand(&judgment);
            }
        }
        tree
    }

    /// Checks that `node` of `tree` and `copy` of `copied` are the same, with all that follows.
    fn assert_same_below(tree: &Tree, node: usize, copied: &Tree, copy: usize) {
        let (original, copied_node) = (tree.node(node), copied.node(copy));
        assert_eq!(copied_node.column, original.column);
        assert_eq!(copied_node.prior, original.prior);
        assert_eq!(copied_node.policy_logit, original.policy_logit);
        assert_eq!(copied_node.visits, original.visits);
        assert_eq!(copied_node.total_value, original.total_value);
        assert_eq!(copied_node.judged_value, original.judged_value);
        assert_eq!(copied_node.child_count, original.child_count);
        assert_eq!(copied_node.proven, original.proven);
        for (child, child_copy) in original.children().zip(copied_node.children()) {
            assert_same_below(tree, child, copied, child_copy);
        }
    }

    #[test]
    fn a_subtree_is_the_same_as_that_part_of_the_tree() {
        for moves in ["", "1", "2", "11", "21", "22"] {
            let tree = varied_tree(500);
            let position = position(moves);
            let node = tree.find(position).unwrap();
            assert!(tree.node(node).visits > 10, "{moves}");
            let subtree = varied_tree(500).into_subtree(position).unwrap();
            assert_same_below(&tree, node, &subtree, ROOT);
        }
    }

    #[test]
    fn a_position_outside_of_the_tree_has_no_subtree() {
        let visited = [(3, 0.0), (3, 0.5)];
        // No reply to column 1 has been added, and the last is three moves away.
        for moves in ["11", "414"] {
            let tree = test_trees::tree_of(test_trees::EVEN, 0.0, &visited);
            assert!(tree.into_subtree(position(moves)).is_none(), "{moves}");
        }
    }
}
