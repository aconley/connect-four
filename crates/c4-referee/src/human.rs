use std::io::{self, BufRead, Write};

use c4_core::{Move, Side, display_board};
use c4_players::{Game, Player, PlayerError, SearchLimits};

const HELP: &str = "Type a square such as c3 to place a piece there, `help` for this text, or \
`quit` (or `resign`) to resign. You pass automatically when you have no legal placement.";

/// The reason in the [`PlayerError::Failed`] that [`HumanPlayer`] returns
/// when its input ends. The `play` command checks for it, on the human's side
/// only, to report an abandoned game rather than a failure.
pub(crate) const INPUT_ENDED: &str = "the human's input ended";

/// A person playing at a text terminal. `Input` is where the human's typed
/// lines come from (stdin in the `play` command) and `Output` is where the
/// board and prompts are written (stdout); tests use in-memory buffers.
///
/// [`choose_move`](Player::choose_move) shows the board and asks until the
/// human enters a legal move, so it never returns an illegal one; when the
/// only legal move is to pass, it says so and passes without asking. Typing
/// `quit` or `resign` returns [`PlayerError::Resigned`]; the end of input
/// returns [`PlayerError::Failed`] with [`INPUT_ENDED`], and a terminal error
/// a `Failed` with its message.
pub(crate) struct HumanPlayer<Input, Output> {
    input: Input,
    output: Output,
}

/// How prompting the human can end without a move.
enum Interrupted {
    /// The human typed `quit` or `resign`.
    Resigned,
    /// The input reached its end (for example, Ctrl-D at the terminal).
    InputEnded,
    /// Reading or writing the terminal failed.
    Terminal(io::Error),
}

impl From<io::Error> for Interrupted {
    fn from(error: io::Error) -> Self {
        Self::Terminal(error)
    }
}

impl<Input: BufRead, Output: Write> HumanPlayer<Input, Output> {
    /// A human reading commands from `input` and drawing on `output`.
    pub(crate) fn new(input: Input, output: Output) -> Self {
        Self { input, output }
    }

    /// Shows the board and prompts the human until they type a legal move,
    /// which it returns. If passing is the only legal move it says so and
    /// passes without prompting. Lines that are not a legal move (unreadable
    /// text, an illegal square, `pass` while a placement exists) get an
    /// explanation and a new prompt; `help` shows the commands.
    fn prompt_for_move(&mut self, game: &Game) -> Result<Move, Interrupted> {
        draw(&mut self.output, game)?;
        if game.position().legal_placements().is_empty() {
            writeln!(self.output, "No legal placements; you pass.")?;
            return Ok(Move::Pass);
        }
        let mut line = String::new();
        loop {
            write!(self.output, "Your move: ")?;
            self.output.flush()?;
            line.clear();
            if self.input.read_line(&mut line)? == 0 {
                return Err(Interrupted::InputEnded);
            }
            let text = line.trim().to_ascii_lowercase();
            match text.as_str() {
                "quit" | "resign" => return Err(Interrupted::Resigned),
                "help" | "?" => writeln!(self.output, "{HELP}")?,
                _ => match text.parse::<Move>() {
                    Err(_) => writeln!(
                        self.output,
                        "Cannot read {text:?}: type a square like c3, `help` or `quit`."
                    )?,
                    Ok(mv) if game.position().is_legal(mv) => return Ok(mv),
                    Ok(Move::Pass) => {
                        writeln!(self.output, "You cannot pass: you have a legal placement.")?
                    }
                    Ok(mv) => writeln!(self.output, "{mv} is not a legal move here.")?,
                },
            }
        }
    }
}

impl<Input: BufRead, Output: Write> Player for HumanPlayer<Input, Output> {
    fn name(&self) -> &str {
        "human"
    }

    fn choose_move(
        &mut self,
        game: &Game,
        _limits: &SearchLimits,
    ) -> Result<Option<Move>, PlayerError> {
        if game.is_over() {
            return Ok(None);
        }
        match self.prompt_for_move(game) {
            Ok(mv) => Ok(Some(mv)),
            Err(Interrupted::Resigned) => Err(PlayerError::Resigned),
            Err(Interrupted::InputEnded) => Err(PlayerError::Failed(INPUT_ENDED.to_owned())),
            Err(Interrupted::Terminal(error)) => {
                Err(PlayerError::Failed(format!("terminal error: {error}")))
            }
        }
    }
}

/// Draws the board, the score, the opponent's last move and the legal moves.
fn draw(out: &mut impl Write, game: &Game) -> io::Result<()> {
    let position = game.position();
    let side = position.to_move();
    let (first, second) = (position.pieces(Side::First), position.pieces(Side::Second));
    writeln!(out, "\n{}", display_board(first, second))?;
    writeln!(
        out,
        "X {} - O {}, komi {}: margin {:+} for X",
        first.count(),
        second.count(),
        position.rules().komi,
        position.margin()
    )?;
    if let Some(last) = game.moves().last() {
        writeln!(out, "Opponent played {last}.")?;
    }
    let mark = if side == Side::First { 'X' } else { 'O' };
    write!(out, "You are {mark}.")?;
    let placements = position.legal_placements();
    if !placements.is_empty() {
        write!(out, " Legal moves:")?;
        for square in placements.iter() {
            write!(out, " {square}")?;
        }
    }
    writeln!(out)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use c4_core::Rules;
    use c4_players::RandomPlayer;

    use super::*;

    /// Runs `choose_move` with `script` as the human's typed input, and
    /// returns its result along with everything written to the terminal.
    fn choose_with_script(
        game: &Game,
        script: &str,
    ) -> (Result<Option<Move>, PlayerError>, String) {
        let mut out = Vec::new();
        let result = HumanPlayer::new(Cursor::new(script.to_owned()), &mut out)
            .choose_move(game, &SearchLimits::default());
        (result, String::from_utf8(out).unwrap())
    }

    #[test]
    fn reprompts_until_the_move_is_legal() {
        let game = Game::new(Rules::BRITISH_SQUARES);
        // Garbage, off the board, forbidden center, pass with placements.
        let (result, out) = choose_with_script(&game, "hello\nf9\nc3\npass\nHELP\n  B2 \n");
        assert_eq!(result, Ok(Some("b2".parse().unwrap())));
        assert!(out.contains("Cannot read \"hello\""));
        assert!(out.contains("c3 is not a legal move"));
        assert!(out.contains("You cannot pass"));
        assert!(out.contains("`quit`"));
    }

    #[test]
    fn draws_board_and_legal_moves() {
        let mut game = Game::new(Rules::BRITISH_SQUARES);
        game.play("a1".parse().unwrap()).unwrap();
        let (_, out) = choose_with_script(&game, "b2\n");
        assert!(out.contains("5 . . . . ."));
        assert!(out.contains("Opponent played a1."));
        assert!(out.contains("You are O. Legal moves: "));
        assert!(out.contains("X 1 - O 0, komi 2: margin -1 for X"));
    }

    /// A game, found by seeded random play, in which the side to move has no
    /// placement but the game is not over.
    fn game_where_one_side_must_pass() -> Game {
        for seed in 0..1000 {
            let mut player = RandomPlayer::new(seed);
            let mut game = Game::new(Rules::BRITISH_SQUARES);
            while let Some(mv) = player.choose_move(&game, &SearchLimits::default()).unwrap() {
                if mv == Move::Pass {
                    return game;
                }
                game.play(mv).unwrap();
            }
        }
        panic!("no game with a pass found");
    }

    #[test]
    fn a_forced_pass_is_played_without_asking() {
        let game = game_where_one_side_must_pass();
        let (result, out) = choose_with_script(&game, "");
        assert_eq!(result, Ok(Some(Move::Pass)));
        assert!(out.contains("No legal placements; you pass."));
        assert!(!out.contains("Legal moves"));
    }

    #[test]
    fn the_center_is_not_listed_on_the_first_plane_move() {
        let game = Game::new(Rules::BRITISH_SQUARES);
        let (_, out) = choose_with_script(&game, "a1\n");
        let legal = out.lines().find(|l| l.contains("Legal moves:")).unwrap();
        assert!(legal.contains(" a1") && legal.contains(" b3"));
        assert!(!legal.contains(" c3"));
    }

    #[test]
    fn quit_resigns_and_end_of_input_fails() {
        let game = Game::new(Rules::BRITISH_SQUARES);
        assert_eq!(
            choose_with_script(&game, "quit\n").0,
            Err(PlayerError::Resigned)
        );
        assert_eq!(
            choose_with_script(&game, "resign\n").0,
            Err(PlayerError::Resigned)
        );
        let ended = Err(PlayerError::Failed(INPUT_ENDED.to_owned()));
        assert_eq!(choose_with_script(&game, "").0, ended);
        assert_eq!(choose_with_script(&game, "zz\n").0, ended);
    }

    #[test]
    fn a_finished_game_gets_no_move_and_no_prompt() {
        let mut game = game_where_one_side_must_pass();
        while !game.is_over() {
            let placements = game.position().legal_placements();
            game.play(placements.iter().next().map_or(Move::Pass, Move::Place))
                .unwrap();
        }
        assert_eq!(choose_with_script(&game, "a1\n"), (Ok(None), String::new()));
    }
}
