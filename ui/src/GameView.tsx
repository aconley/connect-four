import { Board } from "./Board";
import { describeAnalysis, describeStatus } from "./descriptions";
import type { ClientMessage, GameState } from "./messages";
import { hasEngine } from "./values";

/** The status of the game, the board and what can be done with it. */
export function GameView({
  game,
  isOpen,
  send,
  showEvaluations,
  onShowEvaluations,
}: {
  game: GameState;
  /** Whether the server can be reached. */
  isOpen: boolean;
  send: (message: ClientMessage) => void;
  /** Whether the list of moves shows what the engines thought. */
  showEvaluations: boolean;
  onShowEvaluations: (show: boolean) => void;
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
      <label className="toggle">
        <input
          type="checkbox"
          disabled={!isOpen}
          checked={game.analysis.kind === "on"}
          onChange={(event) => send({ type: "analyze", on: event.target.checked })}
        />
        Show what each move is worth
      </label>
      {game.analysis.kind === "on" && game.status.kind !== "finished" && (
        <p className="hint">{describeAnalysis(game)}</p>
      )}
      {hasEngine(game) && (
        <label className="toggle">
          <input
            type="checkbox"
            checked={showEvaluations}
            onChange={(event) => onShowEvaluations(event.target.checked)}
          />
          Show what the engines think
        </label>
      )}
      {hasEngine(game) && showEvaluations && (
        <p className="hint">
          W4: the engine is certain to win with its 4th piece, counting this move. L7: it
          loses to the opponent's 7th. D: draw. +35/14: an estimate, higher being better
          for the engine, after looking 14 moves ahead. 72%: the score that it expects,
          where a win counts 100%, a draw 50% and a loss nothing. Some engines do not say.
        </p>
      )}
    </section>
  );
}
