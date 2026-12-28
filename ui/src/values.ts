/** What the analysis says about the columns of the board. */

import type { GameState, MoveValue } from "./messages";

const ROWS = 6;

/** What is shown about the move into a column. */
export type ShownValue =
  | { kind: "computing" }
  /** Such as `+4`, `0` or `−7`. */
  | { kind: "known"; text: string; isBest: boolean };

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
    text: format(value),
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

function format(value: MoveValue): string {
  switch (value.result) {
    case "win":
      return `+${value.moves}`;
    case "draw":
      return "0";
    case "loss":
      return `−${value.moves}`;
  }
}
