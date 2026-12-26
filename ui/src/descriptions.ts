/** What the page says about a game, in words. */

import type { Analysis, Evaluation, GameState, Side } from "./messages";
import { sideName } from "./names";

/** What the game is waiting for, or how it ended. */
export function describeStatus(game: GameState): string {
  const { status, to_move, margin } = game;
  const mover = describeSide(game, to_move);
  const opponent = describeSide(game, otherSide(to_move));
  switch (status.kind) {
    case "human_turn":
      return `${describeLastMove(game)}${mover} to move.`;
    case "engine_turn":
      return `${describeLastMove(game)}${mover} is thinking…`;
    case "finished":
      return status.winner
        ? `${describeSide(game, status.winner)} wins by ${Math.abs(margin)}.`
        : "The game is a draw.";
    case "engine_resigned":
      return `${mover} resigned. ${opponent} wins.`;
    case "engine_failed":
      return `${mover} failed: ${status.reason}.`;
  }
}

/** What an engine expects, in words. */
export function describeEvaluation(evaluation: Evaluation | null): string {
  if (!evaluation) return "The engine has not given one.";
  const { points, exact } = evaluation;
  const size = Math.abs(points);
  const leader = sideName(points > 0 ? "first" : "second");
  if (exact) return describePerfectPlay(points);
  return points === 0
    ? "The game looks even."
    : `${leader} seems to be ahead by about ${size}.`;
}

/** How the game ends with this final margin if nobody makes a mistake. */
function describePerfectPlay(margin: number): string {
  if (margin === 0) return "With best play, the game is a draw.";
  const winner = sideName(margin > 0 ? "first" : "second");
  return `With best play, ${winner} wins by ${Math.abs(margin)}.`;
}

/** What the numbers on the board mean. */
export function describeAnalysis(game: GameState, analysis: Analysis): string {
  if (analysis.kind === "solving") {
    return "Solving the game. This can take about ten seconds, but only once.";
  }
  const mover = sideName(game.to_move);
  return `${describePerfectPlay(analysis.margin)} Each number is how many points ${mover} wins by after that move, if both sides then play perfectly. A minus means that ${mover} loses. The best moves are green.`;
}

/** A sentence about the move just made, or nothing if a human placed a piece. */
function describeLastMove(game: GameState): string {
  const move = game.moves.at(-1);
  const side = otherSide(game.to_move);
  if (move === "pass") {
    return `${describeSide(game, side)} has no legal square and passes. `;
  }
  if (move === undefined || game.players[side] === "human") return "";
  return `${describeSide(game, side)} played ${move}. `;
}

/** `X`, or `X (greedy)` if an engine plays that side. */
function describeSide({ players }: GameState, side: Side): string {
  const player = players[side];
  return player === "human" ? sideName(side) : `${sideName(side)} (${player.engine})`;
}

function otherSide(side: Side): Side {
  return side === "first" ? "second" : "first";
}
