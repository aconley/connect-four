//! The JSON messages between the browser and the server. This module
//! documentation is the specification; [`ClientMessage`] and
//! [`ServerMessage`] are its typed form.
//!
//! Each WebSocket text message is one JSON object whose `type` says what it
//! is. The server owns the game: the browser sends actions, and after every
//! change the server sends the whole state, so the browser needs no knowledge
//! of the rules. Squares are `a1` to `e5`, a move is a square or `pass`, and
//! a side is `first` or `second`.
//!
//! # From the browser
//!
//! | Message | Meaning |
//! | --- | --- |
//! | `{"type":"new_game","topology":"plane","komi":2,"first":"human","second":{"engine":"greedy"}}` | Start a game, dropping the current one. The topology is `plane` or `torus`; each player is `"human"` or an engine from `welcome` |
//! | `{"type":"play","square":"c2"}` | Place a piece for the human to move |
//! | `{"type":"undo"}` | Go back to the last time a human chose a square |
//! | `{"type":"analyze","on":true}` | Send an `analysis` with every `state` from now on, also in later games, or stop with `false` |
//!
//! The server answers each with a `state`, or with an `error`.
//!
//! There is no message for passing: a side with no legal placement passes
//! automatically, and the pass appears in `moves`.
//!
//! # From the server
//!
//! `welcome` is sent once, when the browser connects:
//!
//! ```json
//! {"type":"welcome","engines":["easy","medium","hard","greedy","random","perfect"],
//!  "variants":[{"topology":"plane","default_komi":2},{"topology":"torus","default_komi":2}]}
//! ```
//!
//! The default variant is first.
//!
//! `state` follows every change to the game, an `analyze`, and the moment when an
//! analysis is ready:
//!
//! ```json
//! {"type":"state","topology":"plane","komi":2,
//!  "players":{"first":"human","second":{"engine":"easy"}},
//!  "moves":["a1","c3"],"pieces":{"first":["a1"],"second":["c3"]},
//!  "margin":-2,"to_move":"first",
//!  "legal":["b1","c1","d1","e1","a2","b2","d2","e2","a3","e3","a4","b4","d4","e4",
//!           "a5","b5","c5","d5","e5"],
//!  "control":{"first":["b1","a2"],"second":["c2","b3","d3","c4"]},
//!  "can_undo":true,"evaluation":{"points":-1.5,"exact":false},"analysis":null,
//!  "status":{"kind":"human_turn"}}
//! ```
//!
//! - `moves` includes passes, so the sides strictly alternate, starting with
//!   the first. An automatic pass arrives in the same `state` as the move
//!   before it.
//! - `margin` is the first player's pieces minus the second's, minus komi.
//! - `legal` holds the squares a human may play now, so it is empty unless
//!   the status is `human_turn`.
//! - `control` holds, for each side, the empty squares where only that side can
//!   still place.
//! - `evaluation` is how the engine that just moved expects the game to end:
//!   the final `margin`, which is certain if `exact`, and otherwise an estimate
//!   that may not be a whole number. It is `null` if an engine did not place the
//!   last piece, after an `undo`, or if the engine did not give one.
//! - `analysis` is `null` unless the browser has turned it on. It then has a
//!   `kind`: `solving` at first, while the server solves the game, which takes about
//!   ten seconds for Connect 4 and is done once; another `state` follows
//!   when it is ready. Then it is `solved`:
//!   `{"kind":"solved","margin":-1,"moves":[{"square":"b1","margin":-3}]}`. The
//!   first `margin` is the final `margin` if both sides play perfectly from here
//!   on. `moves` has every legal placement of the side in `to_move`, human or
//!   not, with the final `margin` if it plays there and both sides then play
//!   perfectly. So the best moves are those with the same `margin` as the whole.
//! - `status` has a `kind`: `human_turn`; `engine_turn` (the engine is
//!   thinking); `finished`, with `winner` a side, or `null` for a draw;
//!   `engine_resigned`; or `engine_failed`, with a `reason`. In the last two
//!   the engine is the side in `to_move`. If `can_undo` is true, an `undo`
//!   resumes the game, with the engine restarted if it failed.
//!
//! `{"type":"error","message":"..."}` answers a message that could not be
//! carried out. The game is unchanged, and no `state` is sent in reply.
//!
//! An engine's move can arrive at any time, also between a message and its
//! reply. The latest `state` is always the current one.

use c4_core::{Move, Side, Square, Topology};
use serde::{Deserialize, Serialize};

/// A message from the browser. See the [module documentation](self).
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClientMessage {
    /// Start a game.
    NewGame(GameSetup),
    /// Place a piece for the human to move.
    Play {
        /// Where to place it.
        square: Square,
    },
    /// Go back to the last time a human chose a square.
    ///
    /// Braces, because serde ignores unknown fields in a variant without them.
    Undo {},
    /// Turn the analysis on or off.
    Analyze {
        /// Whether to send it.
        on: bool,
    },
}

/// What game to play, and who plays it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameSetup {
    /// The variant.
    pub topology: Topology,
    /// Points given to the second player.
    pub komi: i8,
    /// Who moves first.
    pub first: PlayerChoice,
    /// Who moves second.
    pub second: PlayerChoice,
}

/// Who plays a side.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerChoice {
    /// Someone at the browser.
    Human,
    /// The engine with this name, one of those listed in `welcome`.
    Engine(String),
}

/// A message to the browser. See the [module documentation](self).
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// What the server offers; sent once.
    Welcome {
        /// The names of the engines.
        engines: Vec<String>,
        /// The variants, the default first.
        variants: Vec<Variant>,
    },
    /// The whole state of the game, in a box because it is much larger than the rest.
    State(Box<GameState>),
    /// The last message could not be carried out.
    Error {
        /// What went wrong.
        message: String,
    },
}

/// A variant and the komi it is normally played with.
#[derive(Debug, Serialize)]
pub struct Variant {
    /// What tells the variants apart.
    pub topology: Topology,
    /// The komi to suggest.
    pub default_komi: i8,
}

/// The whole state of a game, as the browser shows it.
#[derive(Debug, Serialize)]
pub struct GameState {
    /// The variant.
    pub topology: Topology,
    /// Points given to the second player.
    pub komi: i8,
    /// Who plays each side.
    pub players: BySide<PlayerChoice>,
    /// The moves so far, oldest first, passes included.
    pub moves: Vec<Move>,
    /// Each side's pieces.
    pub pieces: BySide<Vec<Square>>,
    /// First minus second minus komi, counting the pieces now on the board.
    pub margin: i16,
    /// Whose turn it is.
    pub to_move: Side,
    /// Where a human may place a piece now.
    pub legal: Vec<Square>,
    /// The empty squares where only that side can still place.
    pub control: BySide<Vec<Square>>,
    /// Whether `undo` would succeed.
    pub can_undo: bool,
    /// How the engine that just moved expects the game to end.
    pub evaluation: Option<Evaluation>,
    /// What every move is worth, if the browser has asked for it.
    pub analysis: Option<Analysis>,
    /// What the game is waiting for, or how it ended.
    pub status: Status,
}

/// An engine's expectation of the final margin.
#[derive(Debug, Serialize)]
pub struct Evaluation {
    /// First minus second minus komi.
    pub points: f32,
    /// Whether it is certain, and not an estimate.
    pub exact: bool,
}

/// What every move is worth under perfect play.
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Analysis {
    /// The game is still being solved.
    Solving,
    /// The game is solved.
    Solved {
        /// The final margin if both sides play perfectly from here on: first minus
        /// second minus komi.
        margin: i16,
        /// Every legal placement of the side to move.
        moves: Vec<MoveValue>,
    },
}

/// What a placement leads to.
#[derive(Debug, Serialize)]
pub struct MoveValue {
    /// Where the piece is placed.
    pub square: Square,
    /// The final margin if both sides play perfectly after it: first minus second
    /// minus komi.
    pub margin: i16,
}

/// One value for each side.
#[derive(Debug, Serialize)]
pub struct BySide<T> {
    /// The first player's.
    pub first: T,
    /// The second player's.
    pub second: T,
}

/// What the game is waiting for, or how it ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Status {
    /// A human is to move.
    HumanTurn,
    /// An engine is choosing its move.
    EngineTurn,
    /// Neither side can place a piece.
    Finished {
        /// The winning side, or `None` for a draw.
        winner: Option<Side>,
    },
    /// The engine to move gave up.
    EngineResigned,
    /// The engine to move broke down.
    EngineFailed {
        /// What happened.
        reason: String,
    },
}
