//! The JSON Lines game log. The schema is documented on
//! [`GameRecord::to_json_line`].

use std::time::Duration;

use c4_core::{Move, Rules, Side, Topology};
use c4_players::SearchLimits;
use serde::{Deserialize, Serialize};

use crate::{GameRecord, Termination};

/// The log format version written in the `v` key.
const FORMAT_VERSION: u32 = 1;

/// The serialized shape of a [`GameRecord`]; see the module docs.
#[derive(Serialize, Deserialize)]
struct LogLine {
    v: u32,
    first: String,
    second: String,
    topology: Topology,
    komi: i8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    movetime_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    depth: Option<u32>,
    moves: Vec<Move>,
    winner: Option<Side>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    margin: Option<i16>,
    termination: Termination,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    move_micros: Option<Vec<u64>>,
}

/// The part of a log line that says how to read the rest.
#[derive(Deserialize)]
struct LogVersion {
    v: u32,
}

/// A log line that [`GameRecord::from_json_line`] could not read.
#[derive(Debug, thiserror::Error)]
pub enum LogParseError {
    /// It is not JSON, or not the JSON of a game.
    #[error("bad log line: {0}")]
    Json(#[from] serde_json::Error),
    /// A version of this program with another format wrote it. Holds that format's
    /// version.
    #[error("bad log line: unsupported format version {0}")]
    Version(u32),
}

impl GameRecord {
    /// The record as one JSON object without line breaks (no trailing
    /// newline), for a JSON Lines log. Per-move times are included only if
    /// `with_times` is set. The keys:
    /// | key | type | meaning |
    /// |---|---|---|
    /// | `v` | integer | format version, currently 1 |
    /// | `first`, `second` | string | player names; built-ins carry their seed (`random:9`) so the whole series can be reproduced |
    /// | `topology` | string | `plane` or `torus` |
    /// | `komi` | integer | the komi |
    /// | `movetime_ms`, `depth` | integer | the search limits; each present only if set |
    /// | `moves` | strings | legal moves played, `a1` to `e5` or `pass` |
    /// | `winner` | string or null | `first`, `second`, or `null` for a draw (always present) |
    /// | `margin` | integer | first minus second minus komi; present only for a normal ending |
    /// | `termination` | string | `normal`, `resigned`, `illegal-move` or `player-failure` |
    /// | `reason` | string | what went wrong; present only for an abnormal ending |
    /// | `move_micros` | integers | microseconds taken per move; present only if times were requested |
    pub fn to_json_line(&self, with_times: bool) -> String {
        let line = LogLine {
            v: FORMAT_VERSION,
            first: self.first.clone(),
            second: self.second.clone(),
            topology: self.rules.topology,
            komi: self.rules.komi,
            movetime_ms: self.limits.move_time.map(|t| t.as_millis() as u64),
            depth: self.limits.depth,
            moves: self.moves.clone(),
            winner: self.winner,
            margin: self.margin,
            termination: self.termination,
            reason: self.reason.clone(),
            move_micros: with_times.then(|| self.move_micros.clone()),
        };
        serde_json::to_string(&line).expect("a log line always serializes")
    }

    /// Reads a line written by [`to_json_line`](Self::to_json_line). If the
    /// line has no `move_micros`, the record's `move_micros` is empty.
    pub fn from_json_line(line: &str) -> Result<Self, LogParseError> {
        // Checked before the rest, which another version may write differently.
        let LogVersion { v } = serde_json::from_str(line)?;
        if v != FORMAT_VERSION {
            return Err(LogParseError::Version(v));
        }
        let raw: LogLine = serde_json::from_str(line)?;
        Ok(Self {
            first: raw.first,
            second: raw.second,
            rules: Rules {
                topology: raw.topology,
                komi: raw.komi,
            },
            limits: SearchLimits {
                move_time: raw.movetime_ms.map(Duration::from_millis),
                depth: raw.depth,
            },
            moves: raw.moves,
            move_micros: raw.move_micros.unwrap_or_default(),
            winner: raw.winner,
            margin: raw.margin,
            termination: raw.termination,
            reason: raw.reason,
        })
    }
}
