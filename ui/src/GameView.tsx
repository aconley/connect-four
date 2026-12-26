import { Board } from "./Board";
import { describeStatus } from "./descriptions";
import type { ClientMessage, GameState } from "./messages";

/** The status of the game, the board and what can be done with it. */
export function GameView({
  game,
  isOpen,
  send,
}: {
  game: GameState;
  /** Whether the server can be reached. */
  isOpen: boolean;
  send: (message: ClientMessage) => void;
}) {
  return (
    <section aria-label="Game">
      <p className="status" role="status">
        {describeStatus(game)}
      </p>
      <Board
        game={game}
        onPlay={isOpen ? (column) => send({ type: "play", column }) : undefined}
      />
      <button
        type="button"
        disabled={!isOpen || !game.can_undo}
        onClick={() => send({ type: "undo" })}
      >
        Undo
      </button>
    </section>
  );
}
