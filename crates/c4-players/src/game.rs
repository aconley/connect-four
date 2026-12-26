use c4_core::{IllegalMove, Move, Outcome, Position, Rules};

/// A game in progress: the rules, the moves played so far, and the current
/// position.
///
/// Every move is checked for legality as it is played. The position before
/// each move is kept on a stack, so [`undo`](Game::undo) is a pop rather than
/// a replay. A [`Position`] is a few words, and a game has at most about 50
/// moves, so the stack costs almost nothing.
#[derive(Clone, Debug)]
pub struct Game {
    moves: Vec<Move>,
    /// `positions_before_moves[i]` is the position before `moves[i]`.
    positions_before_moves: Vec<Position>,
    position: Position,
}

impl Game {
    /// Starts a game with no moves played.
    pub fn new(rules: Rules) -> Self {
        Self {
            moves: Vec::new(),
            positions_before_moves: Vec::new(),
            position: Position::new(rules),
        }
    }

    /// Starts a game and plays `moves` in order. Returns the error for the
    /// first illegal move, if any.
    pub fn from_moves(
        rules: Rules,
        moves: impl IntoIterator<Item = Move>,
    ) -> Result<Self, IllegalMove> {
        let mut game = Self::new(rules);
        for mv in moves {
            game.play(mv)?;
        }
        Ok(game)
    }

    /// The rules the game is played under.
    pub fn rules(&self) -> Rules {
        self.position.rules()
    }

    /// The current position.
    pub fn position(&self) -> &Position {
        &self.position
    }

    /// The moves played so far, oldest first. Passes are included.
    pub fn moves(&self) -> &[Move] {
        &self.moves
    }

    /// Plays `mv` for the side to move, or returns an error and leaves the
    /// game unchanged if it is illegal.
    pub fn play(&mut self, mv: Move) -> Result<(), IllegalMove> {
        let before = self.position;
        self.position.play(mv)?;
        self.positions_before_moves.push(before);
        self.moves.push(mv);
        Ok(())
    }

    /// Takes back the last move and returns it, or returns `None` at the
    /// start of the game.
    pub fn undo(&mut self) -> Option<Move> {
        let mv = self.moves.pop()?;
        self.position = self
            .positions_before_moves
            .pop()
            .expect("one position per move");
        Some(mv)
    }

    /// Whether neither side can place a piece.
    pub fn is_over(&self) -> bool {
        self.position.is_over()
    }

    /// The result, or `None` while the game is still going.
    pub fn outcome(&self) -> Option<Outcome> {
        self.position.outcome()
    }
}

#[cfg(test)]
mod tests {
    use c4_core::Side;

    use super::*;

    fn place(name: &str) -> Move {
        Move::Place(name.parse().unwrap())
    }

    #[test]
    fn a_new_game_is_empty() {
        let game = Game::new(Rules::BRITISH_SQUARES);
        assert_eq!(game.rules(), Rules::BRITISH_SQUARES);
        assert_eq!(*game.position(), Position::new(Rules::BRITISH_SQUARES));
        assert!(game.moves().is_empty());
        assert_eq!(game.outcome(), None);
    }

    #[test]
    fn moves_are_recorded_in_order() {
        let mut game = Game::new(Rules::BRITISH_SQUARES);
        game.play(place("a1")).unwrap();
        game.play(place("e5")).unwrap();
        assert_eq!(game.moves(), [place("a1"), place("e5")]);
        assert_eq!(game.position().to_move(), Side::First);
    }

    #[test]
    fn an_illegal_move_is_rejected_and_changes_nothing() {
        let mut game = Game::new(Rules::BRITISH_SQUARES);
        let err = game.play(place("c3")).unwrap_err();
        assert_eq!(err, IllegalMove(place("c3")));
        assert_eq!(game.play(Move::Pass), Err(IllegalMove(Move::Pass)));
        assert!(game.moves().is_empty());
        assert_eq!(*game.position(), Position::new(Rules::BRITISH_SQUARES));
    }

    #[test]
    fn undo_restores_each_earlier_position_exactly() {
        let moves = ["a1", "e5", "c1", "a3"].map(place);
        let mut game = Game::new(Rules::BRITISH_DONUTS);
        let mut snapshots = vec![*game.position()];
        for mv in moves {
            game.play(mv).unwrap();
            snapshots.push(*game.position());
        }
        for (i, expected) in snapshots.iter().enumerate().rev().skip(1) {
            assert_eq!(game.undo(), Some(moves[i]));
            assert_eq!(game.position(), expected);
            assert_eq!(game.moves(), &moves[..i]);
        }
        assert_eq!(game.undo(), None);
    }

    #[test]
    fn from_moves_replays_and_rejects_illegal_input() {
        let moves = [place("a1"), place("e5")];
        let game = Game::from_moves(Rules::BRITISH_SQUARES, moves).unwrap();
        assert_eq!(game.moves(), moves);
        let bad = Game::from_moves(Rules::BRITISH_SQUARES, [place("a1"), place("a1")]);
        assert_eq!(bad.unwrap_err(), IllegalMove(place("a1")));
    }

    #[test]
    fn the_outcome_appears_when_the_game_ends_and_goes_on_undo() {
        // Play the first legal move each turn until the game ends.
        let mut game = Game::new(Rules::BRITISH_DONUTS);
        while !game.is_over() {
            assert_eq!(game.outcome(), None);
            let mv = match game.position().legal_placements().iter().next() {
                Some(square) => Move::Place(square),
                None => Move::Pass,
            };
            game.play(mv).unwrap();
        }
        assert_eq!(game.outcome(), game.position().outcome());
        assert!(game.outcome().is_some());
        assert!(game.undo().is_some());
        assert_eq!(game.outcome(), None);
    }
}
