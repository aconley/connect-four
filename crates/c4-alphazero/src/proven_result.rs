//! Results that a tree search is certain of, because it has seen how the game ends.
//!
//! A search mostly works with averages, and those take many visits to notice a trap: a move
//! with six harmless replies and one that wins for the opponent still looks good on average.
//! But some results don't need an average. A finished game is certain, and from there it can
//! follow for the positions before:
//!
//! - If one move wins, the side to move wins.
//! - If the results of all moves are known, the side to move gets the best of them.
//! - Otherwise, the result is open.
//!
//! For example, X to move has only the moves A, B and C left:
//!
//! ```text
//! X to move:                 open, as long as C is
//!                   /          |          \
//! O to move:    A: O wins   B: draw     C: open
//!               /    \
//! X to move: O won   open
//! ```
//!
//! A is lost, because one winning reply is enough, whatever the other leads to. X now chooses
//! between B and C. If C turns out to be lost as well, the position is a draw. If C wins, X
//! wins, and nobody has to look at A or B again.

use c4_core::Outcome;
use c4_players::ForcedResult;

/// How the game ends for one side, if both play on without a mistake.
///
/// The end may come sooner than it says, if the search has not found the quickest win.
///
/// Unlike [`ForcedResult`], which players report, it counts the pieces of both sides, so that it
/// can be passed on from one move to the one before, and in a single byte, to keep the nodes of
/// the tree small.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProvenResult {
    Win {
        /// How many pieces both sides together still drop until the end of the game.
        pieces_left: u8,
    },
    Draw,
    Loss {
        /// The same as for a win.
        pieces_left: u8,
    },
}

impl ProvenResult {
    /// The result of a finished game, for the side that made the last move.
    pub(crate) fn of_finished_game(outcome: Outcome) -> Self {
        match outcome {
            // Only the side that has just moved can have won.
            Outcome::Win(_) => Self::Win { pieces_left: 0 },
            Outcome::Draw => Self::Draw,
        }
    }

    /// The result of a position for the side to move, if it follows from those of the moves
    /// there. `after_moves` has that of each legal move, for the same side, or `None` if it is
    /// open.
    pub(crate) fn from_moves(after_moves: impl Iterator<Item = Option<Self>>) -> Option<Self> {
        let mut best: Option<Self> = None;
        let mut some_are_open = false;
        for result in after_moves {
            match result {
                None => some_are_open = true,
                Some(result) => {
                    if best.is_none_or(|best| result.desirability() > best.desirability()) {
                        best = Some(result);
                    }
                }
            }
        }
        let best = best?.one_piece_earlier();
        // An open move could be better than anything but a win.
        (!some_are_open || matches!(best, Self::Win { .. })).then_some(best)
    }

    /// Higher for a better result: a quick win, a slow win, a draw, a slow loss, a quick loss.
    pub(crate) fn desirability(self) -> i32 {
        /// More than the pieces of any game.
        const WIN: i32 = 100;
        match self {
            Self::Win { pieces_left } => WIN - i32::from(pieces_left),
            Self::Draw => 0,
            Self::Loss { pieces_left } => i32::from(pieces_left) - WIN,
        }
    }

    /// The same result for the opponent.
    pub(crate) fn for_opponent(self) -> Self {
        match self {
            Self::Win { pieces_left } => Self::Loss { pieces_left },
            Self::Draw => Self::Draw,
            Self::Loss { pieces_left } => Self::Win { pieces_left },
        }
    }

    /// The same result, seen from the position before the latest move.
    fn one_piece_earlier(self) -> Self {
        match self {
            Self::Win { pieces_left } => Self::Win {
                pieces_left: pieces_left + 1,
            },
            Self::Draw => Self::Draw,
            Self::Loss { pieces_left } => Self::Loss {
                pieces_left: pieces_left + 1,
            },
        }
    }

    /// 1 for a win, 0 for a draw and -1 for a loss.
    pub(crate) fn value(self) -> f32 {
        match self {
            Self::Win { .. } => 1.0,
            Self::Draw => 0.0,
            Self::Loss { .. } => -1.0,
        }
    }

    /// The same result as players report it. It must be that of the side to move.
    pub(crate) fn as_forced_result(self) -> ForcedResult {
        match self {
            Self::Win { pieces_left } => ForcedResult::win(0, usize::from(pieces_left)),
            Self::Draw => ForcedResult::Draw {},
            Self::Loss { pieces_left } => ForcedResult::loss(0, usize::from(pieces_left)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRAW: Option<ProvenResult> = Some(ProvenResult::Draw);
    const OPEN: Option<ProvenResult> = None;

    fn win(pieces_left: u8) -> Option<ProvenResult> {
        Some(ProvenResult::Win { pieces_left })
    }

    fn loss(pieces_left: u8) -> Option<ProvenResult> {
        Some(ProvenResult::Loss { pieces_left })
    }

    fn from_moves(after_moves: &[Option<ProvenResult>]) -> Option<ProvenResult> {
        ProvenResult::from_moves(after_moves.iter().copied())
    }

    #[test]
    fn one_winning_move_is_enough() {
        assert_eq!(from_moves(&[loss(1), OPEN, win(0), DRAW]), win(1));
    }

    #[test]
    fn the_quickest_win_counts() {
        assert_eq!(from_moves(&[win(4), win(2), win(6)]), win(3));
    }

    #[test]
    fn an_open_move_leaves_the_result_open() {
        assert_eq!(from_moves(&[loss(1), DRAW, OPEN]), OPEN);
        assert_eq!(from_moves(&[OPEN]), OPEN);
    }

    #[test]
    fn a_draw_is_better_than_a_loss() {
        assert_eq!(from_moves(&[loss(1), DRAW, loss(5)]), DRAW);
    }

    #[test]
    fn if_all_moves_lose_the_slowest_loss_counts() {
        assert_eq!(from_moves(&[loss(1), loss(5), loss(3)]), loss(6));
    }

    #[test]
    fn players_count_only_the_pieces_of_the_winner() {
        // The winner drops the first and the last of three pieces, or the last of two.
        let reported = |result: Option<ProvenResult>| result.unwrap().as_forced_result();
        assert_eq!(reported(win(3)), ForcedResult::Win { moves: 2 });
        assert_eq!(reported(loss(2)), ForcedResult::Loss { moves: 1 });
        assert_eq!(reported(DRAW), ForcedResult::Draw {});
    }
}
