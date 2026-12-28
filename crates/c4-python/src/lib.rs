//! The Python module `c4_rust`: the parts of the Rust code that training a net needs.
//!
//! Python runs the net, and everything about the game stays here. So Python sees only
//! arrays of numbers: positions going out, as [`NetInput`](c4_alphazero::NetInput)
//! describes them, and the net's scores for the moves coming back.
//!
//! `c4_rust.pyi` tells Python's type checker what is in the module. It has to be changed
//! together with this file, and `mypy.stubtest` checks that they agree.

use pyo3::pymodule;

#[pymodule]
mod c4_rust {
    use c4_alphazero::{NetInput, net_input};
    use c4_core::{Column, Row};
    use c4_players::Game;
    use c4_solver::{GradedPosition, MoveGrades, graded_positions};
    use numpy::{PyArray1, PyArray4, PyArrayMethods, PyReadonlyArray2, PyUntypedArrayMethods};
    use pyo3::exceptions::PyValueError;
    use pyo3::prelude::*;
    use pyo3::types::{IntoPyDict, PyDict};

    /// How many planes the net sees of a position.
    #[pymodule_export]
    const INPUT_PLANES: usize = c4_alphazero::INPUT_PLANES;

    /// The number of rows of the board.
    #[pymodule_export]
    const ROWS: usize = Row::COUNT;

    /// The number of columns of the board, which is also the number of moves.
    #[pymodule_export]
    const COLUMNS: usize = Column::COUNT;

    /// Positions from random games in which the exact result of every move is known, to
    /// measure a net with. They are the same as for `c4-referee grade`.
    #[pyclass(frozen)]
    struct GradedPositions {
        positions: Vec<GradedPosition>,
        inputs: Vec<NetInput>,
    }

    #[pymethods]
    impl GradedPositions {
        #[new]
        fn new() -> PyResult<Self> {
            let positions = graded_positions();
            let inputs = positions
                .iter()
                .map(|graded| {
                    let game = Game::from_moves(graded.moves.iter().copied())?;
                    Ok(net_input(game.position()))
                })
                .collect::<Result<_, c4_core::IllegalMove>>()
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            Ok(Self { positions, inputs })
        }

        /// What the net sees: an array of shape (positions, INPUT_PLANES, ROWS, COLUMNS).
        fn net_inputs<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyArray4<f32>>> {
            let numbers = self.inputs.as_flattened().as_flattened().as_flattened();
            PyArray1::from_slice(py, numbers).reshape([
                self.inputs.len(),
                INPUT_PLANES,
                ROWS,
                COLUMNS,
            ])
        }

        /// Plays the legal move with the highest score in each position, and grades it.
        ///
        /// `move_scores` has the shape (positions, COLUMNS). The scores of full columns are
        /// ignored, and of equal scores the one furthest to the left counts. Raises
        /// `ValueError` if the shape is another, or any score is not a number, even that
        /// of a full column: then something is wrong with the net.
        fn grade(&self, move_scores: PyReadonlyArray2<'_, f32>) -> PyResult<Grades> {
            let expected = [self.positions.len(), COLUMNS];
            if move_scores.shape() != expected {
                return Err(PyValueError::new_err(format!(
                    "move_scores has the shape {:?} instead of {expected:?}",
                    move_scores.shape()
                )));
            }
            let mut grades = MoveGrades::default();
            for (graded, scores) in self.positions.iter().zip(move_scores.as_array().rows()) {
                // A net whose training went wrong answers "not a number" to everything.
                if scores.iter().any(|score| score.is_nan()) {
                    return Err(PyValueError::new_err(
                        "a score in move_scores is not a number",
                    ));
                }
                let best = Column::all()
                    .filter(|column| graded.scores[column.index()].is_some())
                    .reduce(|best, column| {
                        if scores[column.index()] > scores[best.index()] {
                            column
                        } else {
                            best
                        }
                    })
                    .ok_or_else(|| PyValueError::new_err("a graded position has no legal move"))?;
                grades
                    .add(graded, best)
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
            }
            Ok(Grades(grades))
        }
    }

    /// How good the moves in the graded positions were, as shares from 0 to 1.
    #[pyclass(frozen)]
    struct Grades(MoveGrades);

    #[pymethods]
    impl Grades {
        /// The share of moves that don't give away a win or a draw.
        #[getter]
        fn without_mistake(&self) -> f64 {
            self.0.total().share_without_mistake()
        }

        /// The same share for each stage of the game, in order. The keys name the stages by
        /// the number of pieces on the board, such as "4 to 15".
        #[getter]
        fn without_mistake_by_stage<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
            let shares = self
                .0
                .by_stage()
                .map(|counts| counts.share_without_mistake());
            MoveGrades::STAGES.into_iter().zip(shares).into_py_dict(py)
        }

        /// The share of moves that no other move beats: they also win as soon, or lose
        /// as late, as possible.
        #[getter]
        fn exact(&self) -> f64 {
            self.0.total().share_exact()
        }
    }
}
