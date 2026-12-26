//! One game between any mix of humans and engines.

use std::time::Duration;

use c4_core::{Bitboard, Move, Outcome, Position, Rules, Side, Square};
use c4_players::{Game, PlayerError, Score, SearchLimits};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use crate::engine::{Answer, EngineOption, EngineThread};
use crate::message::{Analysis, BySide, Evaluation, GameSetup, GameState, PlayerChoice, Status};

/// The server's settings, the same for every game.
pub struct Settings {
    /// The engines the browser can choose from.
    pub engines: Vec<EngineOption>,
    /// The limits on each engine move.
    pub limits: SearchLimits,
    /// The least time an engine takes over a move that does not follow a
    /// human's, so that a person can follow the game: when two engines play
    /// each other, or when the human can only pass.
    pub pace: Duration,
}

impl Settings {
    /// The engine that `choice` names, or `None` for a human.
    fn engine_for(&self, choice: &PlayerChoice) -> Result<Option<&EngineOption>, String> {
        let PlayerChoice::Engine(name) = choice else {
            return Ok(None);
        };
        let engine = self.engines.iter().find(|engine| engine.name == *name);
        engine
            .map(Some)
            .ok_or_else(|| format!("there is no engine named {name:?}"))
    }
}

/// A game in progress and the players in it.
///
/// Engines think on their own threads, and [`engine_moved`](Self::engine_moved)
/// waits for them, so a human can undo or start again while one is thinking.
pub struct Session {
    game: Game,
    /// The players, indexed by `Side as usize`.
    seats: [Seat; 2],
    /// See [`Settings::pace`].
    pace: Duration,
    /// Counts the changes to the game, so that an engine's answer to a
    /// position that has since been undone can be recognized and ignored.
    revision: u64,
    /// Why the engine to move is not going to, if it resigned or failed.
    engine_error: Option<PlayerError>,
    /// How the engine that placed the last piece expects the game to end, if it
    /// said so.
    evaluation: Option<Score>,
    /// Where the engines of this game answer. Each game has its own channel,
    /// so a late answer from an earlier game cannot arrive here.
    answers: UnboundedReceiver<Answer>,
    /// Keeps `answers` open even in a game without engines.
    _answers_sender: UnboundedSender<Answer>,
}

/// Who plays a side.
enum Seat {
    Human,
    Engine { name: String, thread: EngineThread },
}

impl Session {
    /// Starts the game described by `setup`, or fails if it names an engine
    /// that is not in `settings`.
    pub fn new(setup: GameSetup, settings: &Settings) -> Result<Self, String> {
        let rules = Rules {
            topology: setup.topology,
            komi: setup.komi,
        };
        // Look up both before starting either.
        let chosen = [
            settings.engine_for(&setup.first)?,
            settings.engine_for(&setup.second)?,
        ];
        let (answers_sender, answers) = mpsc::unbounded_channel();
        let seats = chosen.map(|engine| match engine {
            None => Seat::Human,
            Some(engine) => {
                let sender = answers_sender.clone();
                Seat::Engine {
                    name: engine.name.clone(),
                    thread: EngineThread::start(engine.clone(), rules, settings.limits, sender),
                }
            }
        });
        let mut session = Self {
            game: Game::new(rules),
            seats,
            pace: settings.pace,
            revision: 0,
            engine_error: None,
            evaluation: None,
            answers,
            _answers_sender: answers_sender,
        };
        session.begin_turn();
        Ok(session)
    }

    /// Places a piece for the human to move.
    pub fn play(&mut self, square: Square) -> Result<(), String> {
        if self.status() != Status::HumanTurn {
            return Err("it is not a human's turn".to_owned());
        }
        self.game
            .play(Move::Place(square))
            .map_err(|e| e.to_string())?;
        self.begin_turn();
        Ok(())
    }

    /// Goes back to the last time a human chose a square.
    pub fn undo(&mut self) -> Result<(), String> {
        let index = self.last_human_choice().ok_or("nothing to undo")?;
        while self.game.moves().len() > index {
            self.game.undo();
        }
        self.begin_turn();
        Ok(())
    }

    /// Waits until the engine to move has answered, and plays its move or
    /// records why there is none. Waits forever if no engine is to move.
    /// Nothing is lost if the future is dropped before it completes.
    pub async fn engine_moved(&mut self) {
        let choice = loop {
            let answer = self.answers.recv().await;
            let answer = answer.expect("the session holds a sender");
            if answer.revision == self.revision {
                break answer.choice;
            }
        };
        let played = choice.and_then(|choice| {
            let mv = choice
                .mv
                .ok_or_else(|| PlayerError::Failed("chose no move".to_owned()))?;
            self.game
                .play(mv)
                .map_err(|e| PlayerError::Failed(e.to_string()))?;
            Ok(choice.evaluation)
        });
        match played {
            Ok(evaluation) => {
                self.begin_turn();
                self.evaluation = evaluation;
            }
            Err(error) => self.engine_error = Some(error),
        }
    }

    /// The position now on the board.
    pub fn position(&self) -> &Position {
        self.game.position()
    }

    /// The state to show in the browser, with `analysis` of its position.
    pub fn state(&self, analysis: Option<Analysis>) -> GameState {
        let position = self.game.position();
        let status = self.status();
        let legal = match status {
            Status::HumanTurn => position.legal_placements(),
            _ => Bitboard::EMPTY,
        };
        let squares = |board: Bitboard| board.iter().collect();
        let open_to_first = position.open_squares(Side::First);
        let open_to_second = position.open_squares(Side::Second);
        let rules = self.game.rules();
        GameState {
            topology: rules.topology,
            komi: rules.komi,
            players: BySide {
                first: self.seat(Side::First).choice(),
                second: self.seat(Side::Second).choice(),
            },
            moves: self.game.moves().to_vec(),
            pieces: BySide {
                first: squares(position.pieces(Side::First)),
                second: squares(position.pieces(Side::Second)),
            },
            margin: position.margin(),
            to_move: position.to_move(),
            legal: squares(legal),
            control: BySide {
                first: squares(open_to_first - open_to_second),
                second: squares(open_to_second - open_to_first),
            },
            can_undo: self.last_human_choice().is_some(),
            evaluation: self.evaluation.map(|score| Evaluation {
                points: score.points,
                exact: score.exact,
            }),
            analysis,
            status,
        }
    }

    /// Starts the turn of the side to move after any change to the game:
    /// passes if that is the only move, and asks for a move if the turn is an
    /// engine's.
    fn begin_turn(&mut self) {
        self.revision += 1;
        self.engine_error = None;
        self.evaluation = None;
        // Passing is legal only when it is the only move. The other side can
        // then place, or the game would be over, so one pass is enough.
        if self.game.position().is_legal(Move::Pass) {
            self.game.play(Move::Pass).expect("the pass is legal");
        }
        if self.game.is_over() {
            return;
        }
        if let Seat::Engine { thread, .. } = self.seat(self.game.position().to_move()) {
            let last_placement = self.game.moves().iter().rposition(|&mv| mv != Move::Pass);
            let follows_engine = last_placement > self.last_human_choice();
            let least_time = if follows_engine {
                self.pace
            } else {
                Duration::ZERO
            };
            thread.request_move(self.revision, self.game.clone(), least_time);
        }
    }

    /// The index in `moves` of the last square a human chose, if any.
    fn last_human_choice(&self) -> Option<usize> {
        self.game
            .moves()
            .iter()
            .enumerate()
            .rposition(|(index, &mv)| {
                // Passes are moves too, so the sides strictly alternate.
                let side = if index % 2 == 0 {
                    Side::First
                } else {
                    Side::Second
                };
                mv != Move::Pass && matches!(self.seat(side), Seat::Human)
            })
    }

    fn status(&self) -> Status {
        if let Some(outcome) = self.game.outcome() {
            let winner = match outcome {
                Outcome::Win(side) => Some(side),
                Outcome::Draw => None,
            };
            return Status::Finished { winner };
        }
        match &self.engine_error {
            Some(PlayerError::Resigned) => Status::EngineResigned,
            Some(PlayerError::Failed(reason)) => Status::EngineFailed {
                reason: reason.clone(),
            },
            None => match self.seat(self.game.position().to_move()) {
                Seat::Human => Status::HumanTurn,
                Seat::Engine { .. } => Status::EngineTurn,
            },
        }
    }

    fn seat(&self, side: Side) -> &Seat {
        &self.seats[side as usize]
    }
}

impl Seat {
    /// The choice that put this player here.
    fn choice(&self) -> PlayerChoice {
        match self {
            Self::Human => PlayerChoice::Human,
            Self::Engine { name, .. } => PlayerChoice::Engine(name.clone()),
        }
    }
}
