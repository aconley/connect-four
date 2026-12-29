//! The protocol between a Connect 4 engine and what drives it, such as the
//! referee. This documentation is the specification; [`Command`] and [`Reply`]
//! are its typed form.
//!
//! The controller writes commands to the engine's input, and the engine writes
//! replies to its output. Each is one JSON object on a line of its own, and the
//! engine answers every command with exactly one line. A move is a column,
//! `"1"` to `"7"` from the left.
//!
//! # Commands
//!
//! `hello` asks whether the engine speaks a version of the protocol. This is
//! version 1.
//!
//! ```json
//! {"command":"hello","version":1}
//! ```
//!
//! `new-game` comes before each game. The engine gets ready, which may take
//! long, and forgets the game before.
//!
//! ```json
//! {"command":"new-game"}
//! ```
//!
//! `choose` asks for a move. `moves` has all the moves of the game from the
//! start. The engine does not play the move it chooses: the controller lists it
//! in the next `choose`. `limits` may be left out, and so may either limit:
//! `move_time_ms` is in whole milliseconds, and `depth` in moves of either side.
//!
//! ```json
//! {"command":"choose","moves":["4","4","3"],"limits":{"move_time_ms":1000,"depth":8}}
//! {"command":"choose","moves":[]}
//! ```
//!
//! # Replies
//!
//! To `hello`, if the engine speaks that version; otherwise the reply is
//! `error`:
//!
//! ```json
//! {"reply":"hello","version":1}
//! ```
//!
//! To `new-game`:
//!
//! ```json
//! {"reply":"ready"}
//! ```
//!
//! To `choose`, the move, or `resign` if the engine gives up the game:
//!
//! ```json
//! {"reply":"move","column":"4"}
//! {"reply":"resign"}
//! ```
//!
//! With its move, an engine may say what it thinks of the position it moves in, always
//! for its own side. Without an `evaluation` it says nothing. Otherwise it is certain how
//! the game ends if nobody makes a mistake from here on, or it estimates, or it says what
//! share of the points it expects:
//!
//! ```json
//! {"reply":"move","column":"4","evaluation":{"kind":"certain","result":"win","moves":4}}
//! {"reply":"move","column":"4","evaluation":{"kind":"certain","result":"draw"}}
//! {"reply":"move","column":"4","evaluation":{"kind":"estimate","score":35,"depth":14}}
//! {"reply":"move","column":"4","evaluation":{"kind":"expected_score","percent":72}}
//! ```
//!
//! `result` is `win`, `draw` or `loss`. With `win` and `loss`, `moves` is how many more
//! pieces the winner drops, including the winning one; the engine may have missed a
//! quicker win. A `score` is a whole number, higher
//! is better for the engine, in no particular unit. `depth` is how far the engine looked
//! ahead, in moves of either side. `percent` is the share of the points that the engine
//! expects on average, if a win counts as one point, a draw as half and a loss as none: a
//! whole number from 0, a sure loss, to 100, a sure win. An even position has 50.
//!
//! To any command that cannot be carried out, with a reason on one line. This
//! includes a line that is not a command, a `choose` in a finished game and a
//! `choose` before the first successful `new-game`. The engine then goes on to
//! the next command.
//!
//! ```json
//! {"reply":"error","message":"the game is over"}
//! ```
//!
//! Blank lines are ignored, without a reply. The engine ends when its input
//! ends.

use c4_core::Column;
use c4_players::{ChosenMove, SearchLimits};
use serde::{Deserialize, Serialize};

/// The version of the protocol that this crate describes.
pub const PROTOCOL_VERSION: u32 = 1;

// The variants without fields have braces, because without them serde ignores
// unknown fields.

/// One line from the controller to the engine. See the crate documentation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Command {
    /// Asks whether the engine speaks `version` of the protocol.
    Hello {
        /// The version that the controller speaks.
        version: u32,
    },
    /// Gets the engine ready for a game.
    NewGame {},
    /// Asks for a move.
    Choose {
        /// All the moves of the game so far.
        moves: Vec<Column>,
        /// How much effort the engine may spend.
        #[serde(default, skip_serializing_if = "is_default")]
        limits: SearchLimits,
    },
}

/// One line from the engine to the controller. See the crate documentation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Reply {
    /// The engine speaks the version of `hello`.
    Hello {
        /// That version.
        version: u32,
    },
    /// The engine is ready for the new game.
    Ready {},
    /// The move that the engine chose, and what it thinks of the position.
    Move(ChosenMove),
    /// The engine gives up the game.
    Resign {},
    /// The command could not be carried out.
    Error {
        /// Why, on one line.
        message: String,
    },
}

fn is_default(limits: &SearchLimits) -> bool {
    *limits == SearchLimits::default()
}
