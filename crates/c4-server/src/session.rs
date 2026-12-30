//! One game between any mix of humans and engines.

use std::time::Duration;

use anyhow::{Context, ensure};
use c4_core::{Cell, Column, Outcome, Position, Row, Side};
use c4_players::{ChosenMove, Evaluation, Game, PlayerError, SearchLimits};
use c4_solver::Solver;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

use crate::engine::{Answer, Engine, EngineOption, EngineThread};
use crate::message::{Analysis, GameSetup, GameState, PlayerChoice, Players, Status};
use crate::trained_net::TrainedNet;

/// The server's settings, the same for every game.
pub struct Settings {
    /// The engines the browser can choose by name.
    pub engines: Vec<EngineOption>,
    /// The neural net, which the browser can also choose with its own number of playouts.
    pub net: Option<TrainedNet>,
    /// The limits on each engine move. The net has its number of playouts instead.
    pub limits: SearchLimits,
    /// The least time an engine takes over a move that follows an engine's, so
    /// that a person can follow a game between engines.
    pub pace: Duration,
    /// Says what moves are worth.
    pub solver: &'static Solver,
}

impl Settings {
    /// The engine that `choice` asks for, or `None` for a human.
    fn engine_for(&self, choice: &PlayerChoice) -> anyhow::Result<Option<Engine>> {
        let engine = match choice {
            PlayerChoice::Human => return Ok(None),
            PlayerChoice::Engine(name) => {
                let option = self.engines.iter().find(|option| option.name == *name);
                let option =
                    option.with_context(|| format!("there is no engine named {name:?}"))?;
                option.engine.clone()
            }
            PlayerChoice::Net { playouts } => Engine::Net {
                net: self.net.clone().context("there is no neural net")?,
                playouts: playouts.get(),
            },
        };
        Ok(Some(engine))
    }
}

/// A game in progress and the players in it.
///
/// Engines think on their own threads, and [`engine_moved`](Self::engine_moved)
/// waits for them, so a human can undo or start again while one is thinking.
pub struct Session {
    game: Game,
    /// What the player of each move of `game` thought, in the same order.
    evaluations: Vec<Evaluation>,
    /// The players, indexed by `Side as usize`.
    seats: [Seat; 2],
    /// See [`Settings::pace`].
    pace: Duration,
    /// Counts the changes to the game, so that an engine's answer to a
    /// position that has since been undone can be recognized and ignored.
    revision: u64,
    /// Why the engine to move is not going to, if it resigned or failed.
    engine_error: Option<PlayerError>,
    /// Where the engines of this game answer. Each game has its own channel,
    /// so a late answer from an earlier game cannot arrive here.
    answers: UnboundedReceiver<Answer>,
    /// Keeps `answers` open even in a game without engines.
    _answers_sender: UnboundedSender<Answer>,
}

/// Who plays a side.
enum Seat {
    Human,
    Engine {
        /// The choice that put it here.
        choice: PlayerChoice,
        thread: EngineThread,
    },
}

impl Session {
    /// Starts the game described by `setup`, or fails if it asks for an engine
    /// that is not in `settings`.
    pub fn new(setup: GameSetup, settings: &Settings) -> anyhow::Result<Self> {
        // Look up both before starting either.
        let chosen = [
            (settings.engine_for(&setup.first)?, setup.first),
            (settings.engine_for(&setup.second)?, setup.second),
        ];
        let (answers_sender, answers) = mpsc::unbounded_channel();
        let seats = chosen.map(|(engine, choice)| match engine {
            None => Seat::Human,
            Some(engine) => {
                let sender = answers_sender.clone();
                Seat::Engine {
                    choice,
                    thread: EngineThread::start(engine, settings.limits, sender),
                }
            }
        });
        let mut session = Self {
            game: Game::new(),
            evaluations: Vec::new(),
            seats,
            pace: settings.pace,
            revision: 0,
            engine_error: None,
            answers,
            _answers_sender: answers_sender,
        };
        session.begin_turn();
        Ok(session)
    }

    /// Drops a piece for the human to move.
    pub fn play(&mut self, column: Column) -> anyhow::Result<()> {
        ensure!(
            self.status() == Status::HumanTurn,
            "it is not a human's turn"
        );
        self.game.play(column)?;
        self.evaluations.push(Evaluation::NotGiven);
        self.begin_turn();
        Ok(())
    }

    /// Goes back to before the last move of a human.
    pub fn undo(&mut self) -> anyhow::Result<()> {
        let index = self.last_human_move().context("nothing to undo")?;
        while self.game.moves().len() > index {
            self.game.undo();
            self.evaluations.pop();
        }
        self.begin_turn();
        Ok(())
    }

    /// Waits until the engine to move has answered, and plays its move or
    /// records why there is none. Waits forever if no engine is to move.
    /// Nothing is lost if the future is dropped before it completes.
    pub async fn engine_moved(&mut self) {
        let chosen = loop {
            let answer = self.answers.recv().await;
            let answer = answer.expect("the session holds a sender");
            if answer.revision == self.revision {
                break answer.chosen;
            }
        };
        match chosen {
            Ok(chosen) => {
                // The revision shows that the game is the one that the engine saw.
                let played = self.game.play(chosen.column);
                played.expect("the engine's thread checks that its move is legal");
                self.evaluations.push(chosen.evaluation);
                self.begin_turn();
            }
            Err(error) => self.engine_error = Some(error),
        }
    }

    /// The current position.
    pub fn position(&self) -> &Position {
        self.game.position()
    }

    /// The state to show in the browser. `analysis` is about the current position.
    pub fn state(&self, analysis: Analysis) -> GameState {
        let position = self.game.position();
        let status = self.status();
        let legal = match status {
            Status::HumanTurn => position.legal_moves().collect(),
            _ => Vec::new(),
        };
        let board = Column::all()
            .map(|column| {
                Row::all()
                    .map_while(|row| position.piece_at(Cell { column, row }))
                    .collect()
            })
            .collect();
        let moves = self.game.moves().iter().zip(&self.evaluations);
        let moves = moves.map(|(&column, &evaluation)| ChosenMove { column, evaluation });
        GameState {
            players: Players {
                first: self.seat(Side::First).choice(),
                second: self.seat(Side::Second).choice(),
            },
            moves: moves.collect(),
            board,
            winning_cells: position.winning_cells().collect(),
            to_move: position.to_move(),
            legal,
            can_undo: self.last_human_move().is_some(),
            status,
            analysis,
        }
    }

    /// Starts the turn of the side to move after any change to the game, and
    /// asks for a move if the turn is an engine's.
    fn begin_turn(&mut self) {
        self.revision += 1;
        self.engine_error = None;
        for seat in &self.seats {
            if let Seat::Engine { thread, .. } = seat {
                // It may still think about a position that has been undone.
                thread.stop();
            }
        }
        if self.game.is_over() {
            return;
        }
        let to_move = self.game.position().to_move();
        let follows_engine = !self.game.moves().is_empty()
            && matches!(self.seat(to_move.other()), Seat::Engine { .. });
        if let Seat::Engine { thread, .. } = &mut self.seats[to_move as usize] {
            let least_time = if follows_engine {
                self.pace
            } else {
                Duration::ZERO
            };
            thread.request_move(self.revision, self.game.clone(), least_time);
        }
    }

    /// The index in `moves` of the last move of a human, if any.
    fn last_human_move(&self) -> Option<usize> {
        // The sides alternate, starting with the first.
        let sides = [Side::First, Side::Second];
        (0..self.game.moves().len())
            .rev()
            .find(|index| matches!(self.seat(sides[index % 2]), Seat::Human))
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
            Some(error @ PlayerError::GameOver) => Status::EngineFailed {
                reason: error.to_string(),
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
            Self::Engine { choice, .. } => choice.clone(),
        }
    }
}
