/** What the analysis and the engines say about moves. */

import type { Evaluation, ForcedResult, GameState, MoveValue } from "./messages";

const ROWS = 6;

/** What is shown about the move into a column. */
export type ShownValue =
  | { kind: "computing" }
  | {
      kind: "known";
      result: MoveValue["result"];
      /** `W4` for a win in 4, `L7` for a loss in 7, or `D` for a draw. */
      short: string;
      /** The same in words, such as `win in 4`. */
      words: string;
      isBest: boolean;
    };

/**
 * What to show in a column, numbered from 1, or null if there is nothing: analysis is
 * off, the game is over or the column is full.
 */
export function shownValue(game: GameState, column: string): ShownValue | null {
  if (!isOpen(game, column) || game.analysis.kind === "off") return null;
  const { values } = game.analysis;
  const value = values.find((value) => value.column === column);
  if (!value) return { kind: "computing" };
  return {
    kind: "known",
    result: value.result,
    ...describe(value),
    // Which is best is only known once all of them are.
    isBest: !isComputing(game) && rank(value) === Math.max(...values.map(rank)),
  };
}

/** Whether a move that can be made has no value yet. */
export function isComputing(game: GameState): boolean {
  const columns = game.board.map((_, index) => String(index + 1));
  const open = columns.filter((column) => isOpen(game, column));
  return game.analysis.kind === "on" && game.analysis.values.length < open.length;
}

function isOpen(game: GameState, column: string): boolean {
  const pieces = game.board[Number(column) - 1] ?? [];
  return game.status.kind !== "finished" && pieces.length < ROWS;
}

/** Higher for a better move: a sooner win, and a later loss. */
function rank(value: MoveValue): number {
  // More than any number of moves.
  const DECIDED = 100;
  switch (value.result) {
    case "win":
      return DECIDED - value.moves;
    case "draw":
      return 0;
    case "loss":
      return value.moves - DECIDED;
  }
}

/** A result in a few characters, and in words. */
function describe(value: ForcedResult): { short: string; words: string } {
  switch (value.result) {
    case "win":
      return { short: `W${value.moves}`, words: `win in ${value.moves}` };
    case "draw":
      return { short: "D", words: "draw" };
    case "loss":
      return { short: `L${value.moves}`, words: `loss in ${value.moves}` };
  }
}

/** Whether an engine plays either side. */
export function hasEngine(game: GameState): boolean {
  return Object.values(game.players).some((player) => player !== "human");
}

/** An engine's evaluation in a few characters, and in words. */
export function describeEvaluation(evaluation: Evaluation): {
  short: string;
  words: string;
} {
  switch (evaluation.kind) {
    case "certain":
      return describe(evaluation);
    case "estimate": {
      const { score, depth } = evaluation;
      // With a minus sign, which is as wide as a plus.
      const signed = score > 0 ? `+${score}` : String(score).replace("-", "\u2212");
      const moves = depth === 1 ? "move" : "moves";
      return {
        short: `${signed}/${depth}`,
        words: `estimated at ${signed}, looking ${depth} ${moves} ahead`,
      };
    }
    case "expected_score": {
      const short = `${evaluation.percent}%`;
      return { short, words: `expects a score of ${short}` };
    }
  }
}
