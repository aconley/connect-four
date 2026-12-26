import { useState } from "react";
import type { NewGame, Player, Side, Welcome } from "./messages";
import { sideName } from "./names";

/** The game to start with: a human against the first engine. */
export function defaultGame({ engines }: Welcome): NewGame {
  return {
    type: "new_game",
    first: "human",
    second: engines[0] === undefined ? "human" : { engine: engines[0] },
  };
}

/** Chooses the players of the next game. */
export function SetupForm({
  welcome,
  isEnabled,
  onStart,
}: {
  welcome: Welcome;
  isEnabled: boolean;
  onStart: (game: NewGame) => void;
}) {
  const [setup, setSetup] = useState(() => defaultGame(welcome));

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        onStart(setup);
      }}
    >
      <fieldset disabled={!isEnabled}>
        <legend>New game</legend>
        <PlayerSelect
          side="first"
          player={setup.first}
          engines={welcome.engines}
          onChange={(first) => setSetup({ ...setup, first })}
        />
        <PlayerSelect
          side="second"
          player={setup.second}
          engines={welcome.engines}
          onChange={(second) => setSetup({ ...setup, second })}
        />
        <button type="submit">Start</button>
      </fieldset>
    </form>
  );
}

/** Chooses who plays `side`. */
function PlayerSelect({
  side,
  player,
  engines,
  onChange,
}: {
  side: Side;
  player: Player;
  engines: string[];
  onChange: (player: Player) => void;
}) {
  return (
    <label>
      {sideName(side)} ({side})
      <select
        // Engine names are never empty, so the empty value can stand for a human.
        value={player === "human" ? "" : player.engine}
        onChange={({ target }) =>
          onChange(target.value === "" ? "human" : { engine: target.value })
        }
      >
        <option value="">Human</option>
        {engines.map((engine) => (
          <option key={engine} value={engine}>
            {engine}
          </option>
        ))}
      </select>
    </label>
  );
}
