/**
 * The JSON messages exchanged with c4-server. The specification is the module
 * documentation of `crates/c4-server/src/message.rs`; keep the two in step.
 */

/** `plane` is Connect 4, `torus` is British Donuts. */
export type Topology = "plane" | "torus";

export type Side = "first" | "second";

/** A square, `a1` to `e5`: the column, then the row. */
export type Square = string;

/** A square, or `pass`. */
export type Move = string;

export type Player = "human" | { engine: string };

export interface NewGame {
  type: "new_game";
  topology: Topology;
  /** Points given to the second player: a whole number. */
  komi: number;
  first: Player;
  second: Player;
}

export type ClientMessage =
  | NewGame
  | { type: "play"; square: Square }
  /** Goes back to the last time a human chose a square. */
  | { type: "undo" }
  /** Asks for an `analysis` with every state from now on, or for no more of them. */
  | { type: "analyze"; on: boolean };

/** What the server offers; sent once, on connecting. */
export interface Welcome {
  type: "welcome";
  engines: string[];
  /** The default variant is first. */
  variants: Variant[];
}

export interface Variant {
  topology: Topology;
  default_komi: number;
}

/** The whole state of the game, sent after every change. */
export interface GameState {
  type: "state";
  topology: Topology;
  komi: number;
  players: Record<Side, Player>;
  moves: Move[];
  pieces: Record<Side, Square[]>;
  /** First minus second minus komi, counting the pieces now on the board. */
  margin: number;
  to_move: Side;
  /** Where a human may place now; empty unless it is a human's turn. */
  legal: Square[];
  /** The empty squares where only that side can still place. */
  control: Record<Side, Square[]>;
  can_undo: boolean;
  /**
   * How the engine that just moved expects the game to end. `null` if an engine
   * did not place the last piece, after an undo, or if the engine did not say.
   */
  evaluation: Evaluation | null;
  /** What every move is worth; `null` unless the browser has asked for it. */
  analysis: Analysis | null;
  status: Status;
}

export interface Evaluation {
  /** The expected final `margin`; not always a whole number. */
  points: number;
  /** Whether it is certain, and not an estimate. */
  exact: boolean;
}

export type Analysis =
  /** The server is still solving the game. */
  | { kind: "solving" }
  | {
      kind: "solved";
      /** The final `margin` if both sides play perfectly from here on. */
      margin: number;
      /** Every legal placement of the side in `to_move`. */
      moves: MoveValue[];
    };

export interface MoveValue {
  square: Square;
  /** The final `margin` if both sides play perfectly after this move. */
  margin: number;
}

export type Status =
  | { kind: "human_turn" }
  | { kind: "engine_turn" }
  | { kind: "finished"; winner: Side | null }
  | { kind: "engine_resigned" }
  | { kind: "engine_failed"; reason: string };

export type ServerMessage = Welcome | GameState | { type: "error"; message: string };
