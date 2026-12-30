/**
 * The JSON messages exchanged with c4-server. The specification is the module
 * documentation of `crates/c4-server/src/message.rs`; keep the two in step.
 */

export type Side = "first" | "second";

/** A column, `"1"` to `"7"` from the left, which is also what a move is. */
export type Column = string;

/** A cell of the board. */
export interface Cell {
  column: Column;
  /** Counted from 0 at the bottom. */
  row: number;
}

/**
 * Someone at the page, an engine from `welcome`, or the neural net with a number of
 * playouts.
 */
export type Player = "human" | Engine;

export type Engine = { engine: string } | { net: { playouts: number } };

export interface NewGame {
  type: "new_game";
  first: Player;
  second: Player;
}

export type ClientMessage =
  | NewGame
  | { type: "play"; column: Column }
  /** Goes back to before the last move of a human. */
  | { type: "undo" }
  /** Asks for an `analysis` with every state from now on, or for no more of them. */
  | { type: "analyze"; on: boolean };

/** What the server offers; sent once, on connecting. */
export interface Welcome {
  type: "welcome";
  engines: EngineInfo[];
  /** Set if the neural net can be chosen with its own number of playouts. */
  net: NetInfo | null;
}

export interface EngineInfo {
  name: string;
  /** What it does, for the person who chooses. */
  description: string;
}

export interface NetInfo {
  /** What it does, for the person who chooses. */
  description: string;
  max_playouts: number;
}

/** The whole state of the game, sent after every change. */
export interface GameState {
  type: "state";
  players: Record<Side, Player>;
  moves: PlayedMove[];
  /** For each column, from the left, whose pieces are in it, from the bottom up. */
  board: Side[][];
  /** The cells of the lines that won; empty while nobody has won. */
  winning_cells: Cell[];
  to_move: Side;
  /** Where a human may drop a piece now; empty unless it is a human's turn. */
  legal: Column[];
  can_undo: boolean;
  status: Status;
  analysis: Analysis;
}

/**
 * What the moves of the side to move are worth under perfect play. `values` has only
 * the moves whose worth is known yet; it stays empty in a finished game.
 */
export type Analysis = { kind: "off" } | { kind: "on"; values: MoveValue[] };

/** What a move is worth to the side that makes it. */
export type MoveValue = { column: Column } & ForcedResult;

/**
 * How a game ends for one side if nobody makes a mistake. `moves` is how many more
 * pieces the winner drops, including the winning one.
 */
export type ForcedResult =
  | { result: "win"; moves: number }
  | { result: "draw" }
  | { result: "loss"; moves: number };

/**
 * What an engine thought of the position it moved in, for its own side. An estimate's
 * `score` is higher the better, in no particular unit, and `depth` is how many moves of
 * either side the engine looked ahead. `percent` is the share of the points that the
 * engine expects on average, from 0 to 100, where a win counts as one point, a draw as
 * half and a loss as none.
 */
export type Evaluation =
  | ({ kind: "certain" } & ForcedResult)
  | { kind: "estimate"; score: number; depth: number }
  | { kind: "expected_score"; percent: number };

/** A move of the game, with what its engine thought, if it said. */
export interface PlayedMove {
  column: Column;
  evaluation?: Evaluation;
}

export type Status =
  | { kind: "human_turn" }
  | { kind: "engine_turn" }
  | { kind: "finished"; winner: Side | null }
  | { kind: "engine_resigned" }
  | { kind: "engine_failed"; reason: string };

export type ServerMessage = Welcome | GameState | { type: "error"; message: string };
