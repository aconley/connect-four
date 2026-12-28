use std::io::{self, BufRead, Write};

use c4_core::{Column, Side};
use c4_players::{ChosenMove, Game, Player, PlayerError, SearchLimits};

const HELP: &str = "Type a column, 1 to 7, to drop a piece there, `help` for this text, or \
`quit` (or `resign`) to resign.";

/// The reason in the [`PlayerError::Failed`] that [`HumanPlayer`] returns
/// when its input ends. The `play` command checks for it, on the human's side
/// only, to report an abandoned game rather than a failure.
pub(crate) const INPUT_ENDED: &str = "the human's input ended";

/// A person playing at a text terminal. `Input` is where the human's typed
/// lines come from (stdin in the `play` command) and `Output` is where the
/// board and prompts are written (stdout); tests use in-memory buffers.
///
/// [`choose_move`](Player::choose_move) shows the board and asks until the
/// human enters a legal move, so it never returns an illegal one. Typing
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
    /// which it returns. Lines that are not a legal move (unreadable text or a
    /// full column) get an explanation and a new prompt; `help` shows the
    /// commands.
    fn prompt_for_move(&mut self, game: &Game) -> Result<Column, Interrupted> {
        draw(&mut self.output, game)?;
        let mut line = Vec::new();
        loop {
            write!(self.output, "Your move: ")?;
            self.output.flush()?;
            line.clear();
            // Bytes, so that a mistyped one that is not UTF-8 gets a new prompt.
            if self.input.read_until(b'\n', &mut line)? == 0 {
                return Err(Interrupted::InputEnded);
            }
            let text = String::from_utf8_lossy(&line).trim().to_ascii_lowercase();
            match text.as_str() {
                "quit" | "resign" => return Err(Interrupted::Resigned),
                "help" | "?" => writeln!(self.output, "{HELP}")?,
                _ => match text.parse::<Column>() {
                    Err(_) => writeln!(
                        self.output,
                        "Cannot read {text:?}: type a column from 1 to 7, `help` or `quit`."
                    )?,
                    Ok(column) if game.position().is_legal(column) => return Ok(column),
                    Ok(column) => writeln!(self.output, "Column {column} is full.")?,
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
    ) -> Result<ChosenMove, PlayerError> {
        if game.is_over() {
            return Err(PlayerError::GameOver);
        }
        match self.prompt_for_move(game) {
            Ok(column) => Ok(ChosenMove::without_evaluation(column)),
            Err(Interrupted::Resigned) => Err(PlayerError::Resigned),
            Err(Interrupted::InputEnded) => Err(PlayerError::Failed(INPUT_ENDED.to_owned())),
            Err(Interrupted::Terminal(error)) => {
                Err(PlayerError::Failed(format!("terminal error: {error}")))
            }
        }
    }
}

/// Draws the board, the opponent's last move and which pieces are the human's.
fn draw(out: &mut impl Write, game: &Game) -> io::Result<()> {
    let position = game.position();
    writeln!(out, "\n{position}")?;
    if let Some(last) = game.moves().last() {
        writeln!(out, "Opponent played {last}.")?;
    }
    let mark = match position.to_move() {
        Side::First => 'X',
        Side::Second => 'O',
    };
    writeln!(out, "You are {mark}.")
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn game(moves: &str) -> Game {
        let moves = moves.chars().map(|m| m.to_string().parse().unwrap());
        Game::from_moves(moves).unwrap()
    }

    /// Runs `choose_move` with `script` as the human's typed input, and
    /// returns its result along with everything written to the terminal.
    fn choose_with_script(
        game: &Game,
        script: impl AsRef<[u8]>,
    ) -> (Result<ChosenMove, PlayerError>, String) {
        let mut out = Vec::new();
        let result = HumanPlayer::new(Cursor::new(script), &mut out)
            .choose_move(game, &SearchLimits::default());
        (result, String::from_utf8(out).unwrap())
    }

    #[test]
    fn reprompts_until_the_move_is_legal() {
        // Garbage, off the board, a full column.
        let (result, out) = choose_with_script(&game("111111"), "hello\n8\n1\nHELP\n  2 \n");
        assert_eq!(result.unwrap().column, "2".parse().unwrap());
        assert!(out.contains("Cannot read \"hello\""));
        assert!(out.contains("Cannot read \"8\""));
        assert!(out.contains("Column 1 is full."));
        assert!(out.contains("`quit`"));
    }

    #[test]
    fn input_that_is_not_text_gets_a_new_prompt() {
        let (result, out) = choose_with_script(&Game::new(), b"\xff\n4\n");
        assert_eq!(result.unwrap().column, "4".parse().unwrap());
        assert!(out.contains("Cannot read"));
    }

    #[test]
    fn draws_the_board_the_last_move_and_the_side() {
        let (_, out) = choose_with_script(&game("4"), "4\n");
        assert!(out.contains(". . . X . . .\n1 2 3 4 5 6 7\n"), "{out}");
        assert!(out.contains("Opponent played 4."));
        assert!(out.contains("You are O."));
    }

    #[test]
    fn quit_resigns_and_end_of_input_fails() {
        let game = Game::new();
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
        let finished = game("1212121");
        assert_eq!(
            choose_with_script(&finished, "1\n"),
            (Err(PlayerError::GameOver), String::new())
        );
    }
}
