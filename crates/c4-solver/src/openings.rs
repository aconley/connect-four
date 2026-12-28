//! The openings: the scores of the positions of the first moves, which take the longest
//! to solve.
//!
//! They are in the file `openings.bin`, which is built into the programs.
//!
//! # The file
//!
//! It has 8 bytes for each position, and nothing else: a 64-bit number, lowest byte
//! first.
//!
//! | Bits | Content |
//! | --- | --- |
//! | 0 to 48 | the [`key`](Position::key) of the [canonical](Position::canonical) position |
//! | 49 to 63 | the [`Score`], as [`Score::to_index`] |
//!
//! They are in the order of the keys. Any part of the openings is a valid file.
//!
//! # Making it
//!
//! Only the latest positions, those with N pieces, have to be searched. The score of an
//! earlier one follows from the positions after its moves: it is the best of their
//! scores, each negated because it is the opponent's. So the file is made from N pieces
//! down to the empty board. It is saved as it grows, so making it can be stopped and
//! taken up again.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use c4_core::Position;

use crate::solver::for_each_on_all_cores;
use crate::transposition_table::{KEY_BITS, KEY_MASK};
use crate::{Score, Solver};

/// The scores by the key of the canonical position.
pub(crate) type Openings = BTreeMap<u64, Score>;

/// The openings that are part of the program.
pub(crate) fn built_in() -> Openings {
    decode(include_bytes!("../openings.bin")).expect("the tests read the file")
}

/// The content of a file with `openings`.
fn encode(openings: &Openings) -> Vec<u8> {
    openings
        .iter()
        .flat_map(|(key, score)| (key | score.to_index() << KEY_BITS).to_le_bytes())
        .collect()
}

/// The openings in the content of a file, or `None` if it holds something else.
fn decode(bytes: &[u8]) -> Option<Openings> {
    let (entries, rest) = bytes.as_chunks();
    if !rest.is_empty() {
        return None;
    }
    entries
        .iter()
        .map(|&entry| {
            let bits = u64::from_le_bytes(entry);
            let index = bits >> KEY_BITS;
            (index < Score::INDEX_COUNT).then(|| (bits & KEY_MASK, Score::from_index(index)))
        })
        .collect()
}

/// Why the openings file could not be used.
#[derive(Debug, thiserror::Error)]
pub enum OpeningsError {
    /// The file is there but cannot be read.
    #[error("cannot read the openings file {}: {error}", path.display())]
    Read {
        /// The file.
        path: PathBuf,
        /// What went wrong.
        error: io::Error,
    },
    /// The file does not hold openings.
    #[error("{} is not an openings file", path.display())]
    Malformed {
        /// The file.
        path: PathBuf,
    },
    /// The file cannot be written.
    #[error("cannot write the openings file {}: {error}", path.display())]
    Write {
        /// The file.
        path: PathBuf,
        /// What went wrong.
        error: io::Error,
    },
}

/// How far [`generate_openings`] is with the positions that it has to search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpeningsProgress {
    /// The positions with a score so far, including those the file already had.
    pub solved: usize,
    /// All the positions to search.
    pub total: usize,
}

/// Adds to the openings file at `path` the scores of all positions with up to `pieces`
/// pieces, keeping what it has. Those with exactly `pieces` pieces are searched, on all
/// cores, which takes long; `report` is called at the start and after each of them.
pub fn generate_openings(
    path: &Path,
    pieces: usize,
    mut report: impl FnMut(OpeningsProgress) + Send,
) -> Result<(), OpeningsError> {
    let openings = read(path)?;
    // Shows before the long search whether the file can be written.
    write(path, &openings)?;
    let mut levels = positions_by_pieces(pieces);
    let latest = levels.pop().unwrap_or_default();
    let missing: Vec<Position> = latest
        .iter()
        .filter(|position| !openings.contains_key(&position.key()))
        .copied()
        .collect();
    let progress = OpeningsProgress {
        solved: latest.len() - missing.len(),
        total: latest.len(),
    };
    report(progress);

    let work = Mutex::new(Work {
        openings,
        progress,
        report,
        saved_at: Instant::now(),
        result: Ok(()),
    });
    let solver = Solver::new(Openings::new());
    // Becomes true when the file cannot be written, which ends the work.
    let cancel = AtomicBool::new(false);
    for_each_on_all_cores(&missing, |position| {
        let Ok(score) = solver.solve_unless(&cancel, position) else {
            return;
        };
        let mut work = work.lock().expect("no thread panics");
        work.openings.insert(position.key(), score);
        work.progress.solved += 1;
        let progress = work.progress;
        (work.report)(progress);
        if work.result.is_ok() && work.saved_at.elapsed() > TIME_BETWEEN_SAVES {
            work.result = write(path, &work.openings);
            work.saved_at = Instant::now();
            cancel.store(work.result.is_err(), Ordering::Relaxed);
        }
    });
    let work = work.into_inner().expect("no thread panics");
    work.result?;

    let mut openings = work.openings;
    for position in levels.iter().rev().flatten() {
        if !openings.contains_key(&position.key()) {
            let score = from_moves(position, &openings);
            openings.insert(position.key(), score);
        }
    }
    write(path, &openings)
}

/// What the threads of [`generate_openings`] share.
struct Work<R> {
    openings: Openings,
    progress: OpeningsProgress,
    report: R,
    /// When the file was last written.
    saved_at: Instant,
    /// The error if the file could not be written.
    result: Result<(), OpeningsError>,
}

/// How long [`generate_openings`] waits after saving the file before it saves it again.
/// Stopping it loses at most the results of this time. Saving after every result would
/// slow the threads down, because they wait for each other to save.
const TIME_BETWEEN_SAVES: Duration = Duration::from_secs(5);

/// The openings in the file at `path`, none if there is no file.
fn read(path: &Path) -> Result<Openings, OpeningsError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Openings::new()),
        Err(error) => {
            let path = path.to_owned();
            return Err(OpeningsError::Read { path, error });
        }
    };
    decode(&bytes).ok_or_else(|| OpeningsError::Malformed {
        path: path.to_owned(),
    })
}

/// Replaces the file at `path`. It is written beside it first, so that stopping the
/// program never leaves half a file.
fn write(path: &Path, openings: &Openings) -> Result<(), OpeningsError> {
    let beside = path.with_extension("bin.tmp");
    fs::write(&beside, encode(openings))
        .and_then(|()| fs::rename(&beside, path))
        .map_err(|error| OpeningsError::Write {
            path: path.to_owned(),
            error,
        })
}

/// The score of the unfinished `position`, from the openings that hold every unfinished
/// position one move later.
fn from_moves(position: &Position, openings: &Openings) -> Score {
    position
        .legal_moves()
        .map(|column| {
            let after = position.after(column);
            // The score for the opponent, who moves next.
            let theirs =
                Score::of_finished(&after).unwrap_or_else(|| openings[&after.canonical().key()]);
            -theirs
        })
        .max()
        .expect("an unfinished position has a move")
}

/// All unfinished canonical positions with up to `pieces` pieces, one list for each
/// number of pieces from 0.
fn positions_by_pieces(pieces: usize) -> Vec<Vec<Position>> {
    let mut levels = Vec::new();
    let mut level = vec![Position::new()];
    for _ in 0..=pieces {
        let next: BTreeMap<u64, Position> = level
            .iter()
            .flat_map(|position| {
                position
                    .legal_moves()
                    .map(|column| position.after(column).canonical())
            })
            .filter(|after| !after.is_over())
            .map(|after| (after.key(), after))
            .collect();
        levels.push(std::mem::replace(&mut level, next.into_values().collect()));
    }
    levels
}

#[cfg(test)]
mod tests {
    use c4_test_positions::position;
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn the_positions_of_the_first_moves_are_listed_once_for_each_mirror_pair() {
        let counts: Vec<_> = positions_by_pieces(4).iter().map(Vec::len).collect();
        assert_eq!(counts.len(), 5);
        assert_eq!((counts[0], counts[1], counts[4]), (1, 4, 568));
    }

    #[test]
    fn the_built_in_openings_are_complete_and_agree_with_each_other() {
        let openings = built_in();
        let levels = positions_by_pieces(6);
        assert_eq!(openings.len(), levels.iter().map(Vec::len).sum::<usize>());
        for position in levels[6].iter() {
            assert!(openings.contains_key(&position.key()), "{position}");
        }
        for position in levels[..6].iter().flatten() {
            let expected = from_moves(position, &openings);
            assert_eq!(openings[&position.key()], expected, "{position}");
        }
    }

    #[test]
    fn the_file_has_the_key_and_the_score_of_each_position() {
        let openings = Openings::from([(5, Score::win(7)), (3, Score::DRAW)]);
        // Draws are in the middle of the 73 scores, and the soonest win is the last one.
        let numbers: [u64; 2] = [3 | 36 << 49, 5 | 72 << 49];
        let bytes = numbers.map(u64::to_le_bytes).concat();
        assert_eq!(encode(&openings), bytes);
        assert_eq!(decode(&bytes), Some(openings));
    }

    #[test]
    fn without_a_file_there_are_no_openings() {
        let directory = tempdir().unwrap();
        assert!(
            read(&directory.path().join("openings.bin"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn a_bad_file_is_an_error_that_names_it() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("openings.bin");
        let score_beyond_the_best = Score::INDEX_COUNT << KEY_BITS;
        for bytes in [&b"half"[..], &score_beyond_the_best.to_le_bytes()] {
            fs::write(&path, bytes).unwrap();
            let error = read(&path).unwrap_err();
            assert!(
                matches!(error, OpeningsError::Malformed { .. }),
                "{error:?}"
            );
            assert!(error.to_string().contains("openings.bin"), "{error}");
        }
    }

    /// Made-up scores for all positions with `pieces` pieces.
    fn made_up(pieces: usize) -> Openings {
        let positions = positions_by_pieces(pieces).pop().unwrap();
        let scores = (0..positions.len()).map(|index| Score::win(15 + index % 28));
        let keys = positions.iter().map(Position::key);
        keys.zip(scores).collect()
    }

    #[test]
    fn earlier_scores_follow_from_the_latest_and_nothing_known_is_searched() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("openings.bin");
        let mut openings = made_up(1);
        write(&path, &openings).unwrap();
        let mut reports = Vec::new();
        generate_openings(&path, 1, |progress| reports.push(progress)).unwrap();
        let all_known = OpeningsProgress {
            solved: 4,
            total: 4,
        };
        assert_eq!(reports, [all_known]);

        // The best first move is the one that is worst for the opponent.
        let best = -*openings.values().min().unwrap();
        openings.insert(Position::new().key(), best);
        assert_eq!(read(&path).unwrap(), openings);
    }

    #[test]
    fn a_missing_position_is_searched() {
        // . . . . . . .
        // O . . . . . .   X to move: a third piece beside its two leaves two ways to
        // O . X X . . .   make four, so it wins with the 7th. That is found quickly.
        let missing = position("3141").canonical();
        let mut openings = made_up(4);
        openings.remove(&missing.key()).unwrap();
        let directory = tempdir().unwrap();
        let path = directory.path().join("openings.bin");
        write(&path, &openings).unwrap();
        let mut reports = Vec::new();
        generate_openings(&path, 4, |progress| reports.push(progress.solved)).unwrap();
        assert_eq!(reports, [567, 568]);

        let generated = read(&path).unwrap();
        assert_eq!(generated[&missing.key()], Score::win(7));
        for (key, score) in &openings {
            assert_eq!(&generated[key], score);
        }
    }

    #[test]
    fn a_place_that_cannot_be_written_is_an_error_before_the_search() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("missing/openings.bin");
        let result = generate_openings(&path, 4, |_| panic!("the search has begun"));
        assert!(
            matches!(result, Err(OpeningsError::Write { .. })),
            "{result:?}"
        );
    }
}
