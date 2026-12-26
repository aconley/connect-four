import { useEffect } from "react";
import { Board } from "./Board";
import { describeAnalysis, describeEvaluation, describeStatus } from "./descriptions";
import type { ClientMessage, GameState } from "./messages";

/** What to show on the board besides the pieces. */
export interface Extras {
  /** Which side alone can still place on a square. */
  control: boolean;
  /** What each move is worth. */
  values: boolean;
}

/** The board, with what there is to see and do around it. */
export function GameView({
  game,
  extras,
  onExtrasChange,
  isOpen,
  send,
}: {
  game: GameState;
  extras: Extras;
  onExtrasChange: (extras: Extras) => void;
  /** Whether the server can be reached. */
  isOpen: boolean;
  send: (message: ClientMessage) => void;
}) {
  // Keep the server's setting in step with the checkbox, also on a new connection.
  useEffect(() => {
    if (extras.values !== (game.analysis !== null)) {
      send({ type: "analyze", on: extras.values });
    }
  }, [game, extras.values, send]);

  const valuesHint =
    game.analysis && game.status.kind !== "finished"
      ? describeAnalysis(game, game.analysis)
      : undefined;

  return (
    <section aria-label="Game">
      <p className="status" role="status">
        {describeStatus(game)}
      </p>
      <Board
        game={game}
        showControl={extras.control}
        showValues={extras.values}
        onPlay={isOpen ? (square) => send({ type: "play", square }) : undefined}
      />
      <Score game={game} />
      <Toggle
        label="Show who controls each square"
        isOn={extras.control}
        hint="Only X can still place on the blue squares, and only O on the red ones."
        onChange={(control) => onExtrasChange({ ...extras, control })}
      />
      <Toggle
        label="Show what each move is worth"
        isOn={extras.values}
        hint={valuesHint}
        onChange={(values) => onExtrasChange({ ...extras, values })}
      />
      {/* Closed at first, because it gives away how you are doing. It
          stays as you left it while the page is open. */}
      <details>
        <summary>Engine's evaluation</summary>
        <p>{describeEvaluation(game.evaluation)}</p>
      </details>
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

/** A checkbox with its label, and a hint to show while it is on. */
function Toggle({
  label,
  isOn,
  hint,
  onChange,
}: {
  label: string;
  isOn: boolean;
  hint: string | undefined;
  onChange: (isOn: boolean) => void;
}) {
  return (
    <>
      <label className="toggle">
        <input
          type="checkbox"
          checked={isOn}
          onChange={(event) => onChange(event.target.checked)}
        />
        {label}
      </label>
      {isOn && hint && <p className="hint">{hint}</p>}
    </>
  );
}

/** The pieces each side has, with the komi if there is any. */
function Score({ game }: { game: GameState }) {
  const { pieces, komi } = game;
  const sign = komi < 0 ? "−" : "+";
  return (
    <p className="score">
      X {pieces.first.length}, O {pieces.second.length}
      {komi !== 0 && ` ${sign} ${Math.abs(komi)} komi`}
    </p>
  );
}
