/** What the page says about a game, in words. */

import type { GameState, Side } from "./messages";
import { engineName, sideName } from "./names";
import { isComputing } from "./values";

/** What the game is waiting for, or how it ended. */
export function describeStatus(game: GameState): string {
  const { status, to_move } = game;
  const mover = describeSide(game, to_move);
  const opponent = describeSide(game, otherSide(to_move));
  switch (status.kind) {
    case "human_turn":
      return `${describeLastMove(game)}${mover} to move.`;
    case "engine_turn":
      return `${describeLastMove(game)}${mover} is thinking…`;
    case "finished":
      return status.winner
        ? `${describeSide(game, status.winner)} wins.`
        : "The game is a draw.";
    case "engine_resigned":
      return `${mover} resigned. ${opponent} wins.`;
    case "engine_failed":
      return `${mover} failed: ${status.reason}.`;
  }
}

/** What the values on the board mean. */
export function describeAnalysis(game: GameState): string {
  const meaning =
    "W4: the side to move wins with its 4th piece from now. L7: it loses to the opponent's 7th. D: draw. The best moves have a ring.";
  return isComputing(game) ? `${meaning} Early moves can take some seconds.` : meaning;
}

/** A sentence about the move just made, or nothing if a human made it. */
function describeLastMove(game: GameState): string {
  const move = game.moves.at(-1)?.column;
  const side = otherSide(game.to_move);
  if (move === undefined || game.players[side] === "human") return "";
  return `${describeSide(game, side)} played ${move}. `;
}

/** `Red`, or `Red (greedy)` if an engine plays that side. */
function describeSide({ players }: GameState, side: Side): string {
  const player = players[side];
  return player === "human"
    ? sideName(side)
    : `${sideName(side)} (${engineName(player)})`;
}

function otherSide(side: Side): Side {
  return side === "first" ? "second" : "first";
}
