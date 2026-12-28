//! What every move is worth under perfect play, computed while the game goes on.
//!
//! Early in a game this takes long, so it runs on another thread and each result is
//! shown as soon as it is there.

use std::future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc as std_mpsc};
use std::thread;

use c4_core::Position;
use c4_solver::{MoveScore, Score, Solver};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use crate::message::{Analysis, MoveResult, MoveValue};

/// Analyzes the games of one browser, while that is turned on. At most one position is
/// analyzed at a time.
///
/// One thread does the work, and starts on a position only when it has stopped the one
/// before. So a browser that changes the position quickly cannot pile up work.
pub struct Analyst {
    requests: std_mpsc::Sender<Request>,
    state: AnalystState,
}

/// Whether an [`Analyst`] is on.
enum AnalystState {
    Off,
    On {
        /// The analysis of the latest position, or `None` before the first one.
        current: Option<PositionAnalysis>,
    },
}

/// A position to analyze.
struct Request {
    position: Position,
    /// Becomes true when the scores are no longer wanted.
    cancel: Arc<AtomicBool>,
    /// Where to send them.
    scores: UnboundedSender<MoveScore>,
}

/// The analysis of one position. Dropping it stops the work.
struct PositionAnalysis {
    position: Position,
    cancel: Arc<AtomicBool>,
    /// Where the scores arrive. It closes when all have been sent.
    incoming: UnboundedReceiver<MoveScore>,
    /// Those that have arrived.
    scores: Vec<MoveScore>,
}

impl Drop for PositionAnalysis {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Analyst {
    /// An analyst that is off.
    pub fn new(solver: &'static Solver) -> Self {
        let (requests, incoming) = std_mpsc::channel::<Request>();
        // Ends when the analyst is dropped.
        thread::spawn(move || {
            for request in incoming {
                // Returns at once if a later request has already cancelled this one.
                solver.score_moves(&request.position, &request.cancel, |score| {
                    // Fails only if the analysis has been dropped.
                    let _ = request.scores.send(score);
                });
            }
        });
        Self {
            requests,
            state: AnalystState::Off,
        }
    }

    /// Turns the analysis on or off.
    pub fn set_on(&mut self, on: bool) {
        match (on, &self.state) {
            (false, _) => self.state = AnalystState::Off,
            (true, AnalystState::Off) => self.state = AnalystState::On { current: None },
            // The analysis goes on.
            (true, AnalystState::On { .. }) => {}
        }
    }

    /// What is known about the moves in `position`. Unless the analysis is off, this
    /// starts to analyze it, instead of any other position, if that has not been done;
    /// [`scored`](Self::scored) then tells when to ask again.
    pub fn analyze(&mut self, position: &Position) -> Analysis {
        let AnalystState::On { current } = &mut self.state else {
            return Analysis::Off;
        };
        let current = match current {
            Some(current) if current.position == *position => current,
            // Dropping the one before cancels it, so that the thread gets to this one.
            other => other.insert(PositionAnalysis::start(&self.requests, *position)),
        };
        while let Ok(score) = current.incoming.try_recv() {
            current.scores.push(score);
        }
        current.scores.sort_by_key(|score| score.column);
        let pieces = position.piece_count();
        let values = current.scores.iter().map(|&MoveScore { column, score }| {
            let result = result_of(score, pieces);
            MoveValue { column, result }
        });
        Analysis::On {
            values: values.collect(),
        }
    }

    /// Waits until another move has been scored. Waits forever if none will be.
    /// Nothing is lost if the future is dropped before it completes.
    pub async fn scored(&mut self) {
        if let AnalystState::On {
            current: Some(current),
        } = &mut self.state
            && let Some(score) = current.incoming.recv().await
        {
            // `analyze` takes any others that are waiting.
            current.scores.push(score);
        } else {
            future::pending().await
        }
    }
}

impl PositionAnalysis {
    /// Asks for the scores of the moves in `position`.
    fn start(requests: &std_mpsc::Sender<Request>, position: Position) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let (scores, incoming) = mpsc::unbounded_channel();
        let request = Request {
            position,
            cancel: Arc::clone(&cancel),
            scores,
        };
        requests
            .send(request)
            .expect("the thread runs until the analyst is dropped");
        Self {
            position,
            cancel,
            incoming,
            scores: Vec::new(),
        }
    }
}

/// What a `score` means for the side that moves in a position with `pieces` pieces.
fn result_of(score: Score, pieces: usize) -> MoveResult {
    // The sides take turns, so the winner's pieces are every second one of those that
    // are still to come: from the next one for the side to move, and from the one
    // after that for its opponent.
    let to_come = score.final_pieces() - pieces;
    if score.is_win() {
        let moves = to_come.div_ceil(2);
        MoveResult::Win { moves }
    } else if score.is_loss() {
        let moves = to_come / 2;
        MoveResult::Loss { moves }
    } else {
        MoveResult::Draw
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_winners_pieces_are_counted_from_the_position() {
        // With 22 pieces: X wins with the next one, or O with the one after, or later.
        for (number, expected) in [
            (20, MoveResult::Win { moves: 1 }),
            (18, MoveResult::Win { moves: 2 }),
            (-19, MoveResult::Loss { moves: 1 }),
            (-17, MoveResult::Loss { moves: 2 }),
            (0, MoveResult::Draw),
        ] {
            let score = Score::try_from(number).unwrap();
            assert_eq!(result_of(score, 22), expected, "{number}");
        }
    }
}
