//! The Python module `c4_rust`: the parts of the Rust code that training a net needs.
//!
//! Python runs the net, and everything about the game stays here. So Python sees only
//! arrays of numbers: positions going out, as [`NetInput`](c4_alphazero::NetInput)
//! describes them, and the net's answers coming back. Where a search needs the net many
//! times, Python hands over a function that runs it, and the search calls that.
//!
//! `c4_rust.pyi` tells Python's type checker what is in the module. It has to be changed
//! together with this file, and `mypy.stubtest` checks that they agree.

use pyo3::pymodule;

#[pymodule]
mod c4_rust {
    use std::num::NonZeroU32;

    use c4_alphazero::{
        Evaluator, Judgment, NetInput, SearchMethod, SearchSettings, net_input, search_positions,
    };
    use c4_core::{Column, Position, Row};
    use c4_players::Game;
    use c4_solver::{GradedPosition, MoveGrades, graded_positions};
    use numpy::{
        PyArray1, PyArray4, PyArrayMethods, PyReadonlyArray1, PyReadonlyArray2,
        PyUntypedArrayMethods,
    };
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
        graded: Vec<GradedPosition>,
        /// The same positions, in the same order.
        positions: Vec<Position>,
    }

    #[pymethods]
    impl GradedPositions {
        #[new]
        fn new() -> PyResult<Self> {
            let graded = graded_positions();
            let positions = graded
                .iter()
                .map(|graded| {
                    let game = Game::from_moves(graded.moves.iter().copied())?;
                    Ok(*game.position())
                })
                .collect::<Result<_, c4_core::IllegalMove>>()
                .map_err(|error| PyValueError::new_err(error.to_string()))?;
            Ok(Self { graded, positions })
        }

        /// What the net sees: an array of shape (positions, INPUT_PLANES, ROWS, COLUMNS).
        fn net_inputs<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyArray4<f32>>> {
            net_inputs(py, &self.positions)
        }

        /// Plays the legal move with the highest score in each position, and grades it.
        ///
        /// `move_scores` has the shape (positions, COLUMNS). The scores of full columns are
        /// ignored, and of equal scores the one furthest to the left counts. Raises
        /// `ValueError` if the shape is another, or any score is not a number, even that
        /// of a full column: then something is wrong with the net.
        fn grade(&self, move_scores: PyReadonlyArray2<'_, f32>) -> PyResult<Grades> {
            check_shape(
                "move_scores",
                move_scores.shape(),
                &[self.graded.len(), COLUMNS],
            )?;
            let mut grades = MoveGrades::default();
            for (graded, scores) in self.graded.iter().zip(move_scores.as_array().rows()) {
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

        /// Plays the move that a tree search finds in each position, and grades it.
        ///
        /// `evaluate` runs the net on a batch of positions, given as `net_inputs` gives them.
        /// It returns the logits of the moves, of shape (batch, COLUMNS), and how each game
        /// will probably end for the player to move, from -1 for a loss to 1 for a win, of
        /// shape (batch,). `method` is "puct" or "gumbel". Each search looks at up to
        /// `simulations` positions, at least 1. Raises `ValueError` if the arrays have other
        /// shapes, or hold anything that is not a finite number.
        fn grade_search(
            &self,
            evaluate: Bound<'_, PyAny>,
            method: &str,
            simulations: NonZeroU32,
        ) -> PyResult<Grades> {
            let settings = SearchSettings {
                method: search_method(method)?,
                simulations,
            };
            let results =
                search_positions(&self.positions, &settings, &mut PythonEvaluator(evaluate))?;
            let mut grades = MoveGrades::default();
            for (graded, result) in self.graded.iter().zip(results) {
                grades
                    .add(graded, result.column)
                    .map_err(|error| PyValueError::new_err(error.to_string()))?;
            }
            Ok(Grades(grades))
        }
    }

    /// The method called `name`.
    fn search_method(name: &str) -> PyResult<SearchMethod> {
        name.parse()
            .map_err(|_| PyValueError::new_err(format!("there is no search method {name:?}")))
    }

    /// `positions` as the net sees them: an array of shape (positions, INPUT_PLANES, ROWS,
    /// COLUMNS).
    fn net_inputs<'py>(
        py: Python<'py>,
        positions: &[Position],
    ) -> PyResult<Bound<'py, PyArray4<f32>>> {
        let inputs: Vec<NetInput> = positions.iter().map(net_input).collect();
        let numbers = inputs.as_flattened().as_flattened().as_flattened();
        PyArray1::from_slice(py, numbers).reshape([positions.len(), INPUT_PLANES, ROWS, COLUMNS])
    }

    /// Fails unless the array called `name` has the shape `expected`.
    fn check_shape(name: &str, shape: &[usize], expected: &[usize]) -> PyResult<()> {
        if shape == expected {
            return Ok(());
        }
        Err(PyValueError::new_err(format!(
            "{name} has the shape {shape:?} instead of {expected:?}"
        )))
    }

    /// A net that a Python function runs. `GradedPositions.grade_search` describes the
    /// function.
    struct PythonEvaluator<'py>(Bound<'py, PyAny>);

    impl Evaluator for PythonEvaluator<'_> {
        type Error = PyErr;

        fn evaluate(&mut self, positions: &[Position]) -> PyResult<Vec<Judgment>> {
            let inputs = net_inputs(self.0.py(), positions)?;
            let answer = self.0.call1((inputs,))?;
            let (logits, values): (PyReadonlyArray2<'_, f32>, PyReadonlyArray1<'_, f32>) =
                answer.extract()?;
            check_shape("the policy", logits.shape(), &[positions.len(), COLUMNS])?;
            check_shape("the values", values.shape(), &[positions.len()])?;
            let (logits, values) = (logits.as_array(), values.as_array());
            // A net whose training went wrong answers "not a number" to everything.
            if !logits
                .iter()
                .chain(&values)
                .all(|number| number.is_finite())
            {
                return Err(PyValueError::new_err(
                    "the net's answer is not a finite number",
                ));
            }
            let judgments = logits.rows().into_iter().zip(&values);
            Ok(judgments
                .map(|(logits, &value)| Judgment {
                    policy_logits: std::array::from_fn(|column| logits[column]),
                    value,
                })
                .collect())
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
