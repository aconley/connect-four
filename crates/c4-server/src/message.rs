//! The JSON messages between the browser and the server. This module
//! documentation is the specification; [`ClientMessage`] and
//! [`ServerMessage`] are its typed form.
//!
//! Each WebSocket text message is one JSON object whose `type` says what it
//! is. The server owns the game: the browser sends actions, and after every
//! change the server sends the whole state, so the browser needs no knowledge
//! of the rules. A move is a column, `"1"` to `"7"` from the left, and a side
//! is `first` or `second`.
//!
//! # From the browser
//!
//! | Message | Meaning |
//! | --- | --- |
//! | `{"type":"new_game","first":"human","second":{"engine":"greedy"}}` | Start a game, dropping the current one. Each player is `"human"`, an engine from `welcome`, or the neural net with a number of playouts, such as `{"net":{"playouts":300}}` |
//! | `{"type":"play","column":"4"}` | Drop a piece for the human to move |
//! | `{"type":"undo"}` | Go back to before the last move of a human |
//! | `{"type":"analyze","on":true}` | Say from now on what each move is worth, also in later games, or with `false` stop. Needs a game |
//!
//! The server answers each with a `state`, or with an `error`.
//!
//! # From the server
//!
//! `welcome` is sent once, when the browser connects:
//!
//! ```json
//! {"type":"welcome",
//!  "engines":[{"name":"random","description":"Plays any legal move at random."}],
//!  "net":{"description":"The neural net.","max_playouts":10000}}
//! ```
//!
//! - `engines` has the players to choose from by name, each with a sentence or two for the
//!   person who chooses.
//! - `net` is there if the browser can also choose the neural net with its own number of
//!   playouts, from 1 to `max_playouts`, and `null` if the server has no net. In a playout,
//!   the search looks at one more position. With a single one, the net plays the move that it
//!   likes best, without a search.
//!
//! `state` follows every change to the game:
//!
//! ```json
//! {"type":"state","players":{"first":"human","second":{"engine":"greedy"}},
//!  "moves":[{"column":"4"},{"column":"4"}],"board":[[],[],[],["first","second"],[],[],[]],
//!  "winning_cells":[],"to_move":"first","legal":["1","2","3","4","5","6","7"],
//!  "can_undo":true,"status":{"kind":"human_turn"},"analysis":{"kind":"off"}}
//! ```
//!
//! - `moves` has the moves so far. The sides alternate, starting with the first. A move
//!   of an engine that judges positions also has an `evaluation`: what the engine thought
//!   of the position it moved in, for its own side.
//!
//!   ```json
//!   [{"column":"4","evaluation":{"kind":"certain","result":"win","moves":21}},
//!    {"column":"4","evaluation":{"kind":"estimate","score":-35,"depth":14}},
//!    {"column":"4","evaluation":{"kind":"expected_score","percent":72}},
//!    {"column":"3"}]
//!   ```
//!
//!   `certain` means that the engine knows how the game ends if nobody makes a mistake,
//!   with `result` and `moves` as in `analysis` below, except that the engine may have
//!   missed a quicker win. An `estimate` has a `score`, higher
//!   being better for the engine, in no particular unit, and the `depth` that the engine
//!   looked ahead, in moves of either side. An `expected_score` has the `percent` of the
//!   points that the engine expects on average, if a win counts as one point, a draw as
//!   half and a loss as none: from 0, a sure loss, to 100, a sure win.
//! - `board` has for each column, from the left, whose pieces are in it, from
//!   the bottom up.
//! - `winning_cells` has the cells of the lines of four or more that won the
//!   game, such as `{"column":"4","row":0}`, where row 0 is the bottom one. It
//!   is empty while nobody has won.
//! - `legal` holds the columns a human may play now, so it is empty unless the
//!   status is `human_turn`.
//! - `status` has a `kind`: `human_turn`; `engine_turn` (the engine is
//!   thinking); `finished`, with `winner` a side, or `null` for a draw;
//!   `engine_resigned`; or `engine_failed`, with a `reason`. In the last two
//!   the engine is the side in `to_move`. If `can_undo` is true, an `undo`
//!   resumes the game, with the engine restarted if it failed.
//! - `analysis` is `{"kind":"off"}`, or what the moves of the side to move are worth
//!   under perfect play:
//!
//!   ```json
//!   {"kind":"on","values":[{"column":"1","result":"draw"},
//!    {"column":"2","result":"loss","moves":7},{"column":"4","result":"win","moves":4}]}
//!   ```
//!
//!   `moves` is how many more pieces the winner drops, including the winning one.
//!   `values` has only the moves whose worth is known yet. Early in a game this can take
//!   seconds, and each result is sent in a new `state` when it is ready. In a finished
//!   game there are no moves, so it stays empty.
//!
//! `{"type":"error","message":"..."}` answers a message that could not be
//! carried out. The game is unchanged, and no `state` is sent in reply.
//!
//! An engine's move can arrive at any time, also between a message and its
//! reply. The latest `state` is always the current one.

use std::num::NonZeroU32;

use c4_core::{Cell, Column, Side};
use c4_players::{ChosenMove, ForcedResult};
use serde::{Deserialize, Serialize};

/// A message from the browser. See the [module documentation](self).
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClientMessage {
    /// Start a game.
    NewGame(GameSetup),
    /// Drop a piece for the human to move.
    Play {
        /// Where to drop it.
        column: Column,
    },
    /// Go back to before the last move of a human.
    ///
    /// Braces, because serde ignores unknown fields in a variant without them.
    Undo {},
    /// Turn on or off the analysis of what each move is worth.
    Analyze {
        /// Whether it is on.
        on: bool,
    },
}

/// What game to play, and who plays it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameSetup {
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
    /// The neural net, with a number of playouts chosen at the browser.
    Net {
        /// How many positions it looks at for each move.
        playouts: Playouts,
    },
}

/// How many positions the neural net looks at for a move: from 1 to [`Playouts::MAX`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "NonZeroU32")]
pub struct Playouts(NonZeroU32);

impl Playouts {
    /// The most that the browser can ask for, which takes a few seconds for each move.
    pub const MAX: u32 = 10_000;

    /// The number itself.
    pub fn get(self) -> NonZeroU32 {
        self.0
    }
}

/// The number of playouts is larger than [`Playouts::MAX`].
#[derive(Debug, thiserror::Error)]
#[error("{0} playouts are too many; the most is {max}", max = Playouts::MAX)]
pub struct TooManyPlayouts(NonZeroU32);

impl TryFrom<NonZeroU32> for Playouts {
    type Error = TooManyPlayouts;

    fn try_from(number: NonZeroU32) -> Result<Self, TooManyPlayouts> {
        if number.get() > Self::MAX {
            return Err(TooManyPlayouts(number));
        }
        Ok(Self(number))
    }
}

/// A message to the browser. See the [module documentation](self).
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// What the server offers; sent once.
    Welcome {
        /// The engines that can be chosen by name.
        engines: Vec<EngineInfo>,
        /// What to know to choose the net's number of playouts, if there is a net.
        net: Option<NetInfo>,
    },
    /// The whole state of the game.
    State(GameState),
    /// The last message could not be carried out.
    Error {
        /// What went wrong.
        message: String,
    },
}

/// What the browser shows of an engine.
#[derive(Debug, Serialize)]
pub struct EngineInfo {
    /// What to call it.
    pub name: String,
    /// What it does, for the person who chooses.
    pub description: String,
}

/// What the browser shows of the neural net with a chosen number of playouts.
#[derive(Debug, Serialize)]
pub struct NetInfo {
    /// What it does, for the person who chooses.
    pub description: &'static str,
    /// The most playouts to choose.
    pub max_playouts: u32,
}

/// The whole state of a game, as the browser shows it.
#[derive(Debug, Serialize)]
pub struct GameState {
    /// Who plays each side.
    pub players: Players,
    /// The moves so far, oldest first.
    pub moves: Vec<ChosenMove>,
    /// The pieces in each column, from the left, each column from the bottom up.
    pub board: Vec<Vec<Side>>,
    /// The cells of the lines that won the game.
    pub winning_cells: Vec<Cell>,
    /// Whose turn it is.
    pub to_move: Side,
    /// Where a human may drop a piece now.
    pub legal: Vec<Column>,
    /// Whether `undo` would succeed.
    pub can_undo: bool,
    /// What the game is waiting for, or how it ended.
    pub status: Status,
    /// What the moves are worth.
    pub analysis: Analysis,
}

/// What the browser is told about the worth of the moves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Analysis {
    /// The browser has not asked for it.
    Off,
    /// The browser has asked for it.
    On {
        /// The moves that have been solved so far, by column. Empty if none has been yet,
        /// and in a finished game, which has no moves.
        values: Vec<MoveValue>,
    },
}

/// What a move is worth to the side that makes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct MoveValue {
    /// The move.
    pub column: Column,
    /// How the game ends after it if nobody makes a mistake.
    #[serde(flatten)]
    pub result: ForcedResult,
}

/// Who plays each side.
#[derive(Debug, Serialize)]
pub struct Players {
    /// Who moves first.
    pub first: PlayerChoice,
    /// Who moves second.
    pub second: PlayerChoice,
}

/// What the game is waiting for, or how it ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Status {
    /// A human is to move.
    HumanTurn,
    /// An engine is choosing its move.
    EngineTurn,
    /// A side has four in a line, or the board is full.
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

#[cfg(test)]
mod tests {
    use c4_core::Row;
    use c4_players::{Evaluation, Percent};

    use super::*;

    #[test]
    fn the_documented_messages_from_the_browser_parse() {
        for line in [
            r#"{"type":"new_game","first":"human","second":{"engine":"greedy"}}"#,
            r#"{"type":"new_game","first":{"net":{"playouts":300}},"second":"human"}"#,
            r#"{"type":"play","column":"4"}"#,
            r#"{"type":"undo"}"#,
            r#"{"type":"analyze","on":true}"#,
        ] {
            let parsed = serde_json::from_str::<ClientMessage>(line);
            assert!(parsed.is_ok(), "{line}: {parsed:?}");
        }
    }

    #[test]
    fn the_documented_welcome_is_what_is_sent() {
        let welcome = ServerMessage::Welcome {
            engines: vec![EngineInfo {
                name: "random".to_owned(),
                description: "Plays any legal move at random.".to_owned(),
            }],
            net: Some(NetInfo {
                description: "The neural net.",
                max_playouts: Playouts::MAX,
            }),
        };
        assert_eq!(
            serde_json::to_string(&welcome).unwrap(),
            concat!(
                r#"{"type":"welcome","#,
                r#""engines":[{"name":"random","description":"Plays any legal move at random."}],"#,
                r#""net":{"description":"The neural net.","max_playouts":10000}}"#,
            )
        );
    }

    #[test]
    fn playouts_out_of_range_are_refused() {
        let parse = |number: &str| {
            let player = format!(r#"{{"net":{{"playouts":{number}}}}}"#);
            serde_json::from_str::<PlayerChoice>(&player)
        };
        for number in ["1", "10000"] {
            assert!(parse(number).is_ok(), "{number}");
        }
        for number in ["0", "10001", "-1", "1.5", "\"5\"", "99999999999"] {
            assert!(parse(number).is_err(), "{number}");
        }
    }

    #[test]
    fn a_state_is_written_as_documented() {
        let four: Column = "4".parse().unwrap();
        let mut board = vec![Vec::new(); Column::COUNT];
        board[four.index()] = vec![Side::First, Side::Second];
        let state = ServerMessage::State(GameState {
            players: Players {
                first: PlayerChoice::Human,
                second: PlayerChoice::Engine("greedy".to_owned()),
            },
            moves: vec![ChosenMove::without_evaluation(four); 2],
            board,
            winning_cells: vec![Cell {
                column: four,
                row: Row::from_index(0).unwrap(),
            }],
            to_move: Side::First,
            legal: vec![four],
            can_undo: true,
            status: Status::HumanTurn,
            analysis: Analysis::Off,
        });
        assert_eq!(
            serde_json::to_string(&state).unwrap(),
            concat!(
                r#"{"type":"state","players":{"first":"human","second":{"engine":"greedy"}},"#,
                r#""moves":[{"column":"4"},{"column":"4"}],"board":[[],[],[],["first","second"],[],[],[]],"#,
                r#""winning_cells":[{"column":"4","row":0}],"to_move":"first","legal":["4"],"#,
                r#""can_undo":true,"status":{"kind":"human_turn"},"analysis":{"kind":"off"}}"#,
            )
        );
    }

    #[test]
    fn moves_with_evaluations_are_written_as_documented() {
        let chosen = |column: &str, evaluation| ChosenMove {
            column: column.parse().unwrap(),
            evaluation,
        };
        let moves = [
            chosen("4", Evaluation::Certain(ForcedResult::Win { moves: 21 })),
            chosen(
                "4",
                Evaluation::Estimate {
                    score: -35,
                    depth: 14,
                },
            ),
            chosen(
                "4",
                Evaluation::ExpectedScore {
                    percent: Percent::from_share(0.72),
                },
            ),
            chosen("3", Evaluation::NotGiven),
        ];
        assert_eq!(
            serde_json::to_string(&moves).unwrap(),
            concat!(
                r#"[{"column":"4","evaluation":{"kind":"certain","result":"win","moves":21}},"#,
                r#"{"column":"4","evaluation":{"kind":"estimate","score":-35,"depth":14}},"#,
                r#"{"column":"4","evaluation":{"kind":"expected_score","percent":72}},"#,
                r#"{"column":"3"}]"#,
            )
        );
    }

    #[test]
    fn an_analysis_is_written_as_documented() {
        let value = |column: &str, result| MoveValue {
            column: column.parse().unwrap(),
            result,
        };
        let analysis = Analysis::On {
            values: vec![
                value("1", ForcedResult::Draw {}),
                value("2", ForcedResult::Loss { moves: 7 }),
                value("4", ForcedResult::Win { moves: 4 }),
            ],
        };
        assert_eq!(
            serde_json::to_string(&analysis).unwrap(),
            concat!(
                r#"{"kind":"on","values":[{"column":"1","result":"draw"},"#,
                r#"{"column":"2","result":"loss","moves":7},{"column":"4","result":"win","moves":4}]}"#,
            )
        );
    }
}
