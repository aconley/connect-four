import { useId, useState } from "react";
import type { NewGame, Player, Side, Welcome } from "./messages";
import { sideName } from "./names";

/** The game to start with: a human against the first engine. */
export function defaultGame({ engines }: Welcome): NewGame {
  return {
    type: "new_game",
    first: "human",
    second: engines[0] === undefined ? "human" : { engine: engines[0].name },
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
          welcome={welcome}
          onChange={(first) => setSetup({ ...setup, first })}
        />
        <PlayerSelect
          side="second"
          player={setup.second}
          welcome={welcome}
          onChange={(second) => setSetup({ ...setup, second })}
        />
        <button type="submit">Start</button>
      </fieldset>
    </form>
  );
}

/** The choice of a net with its own playouts. No engine from the server has an `=` in its name. */
const OWN_PLAYOUTS = "=net";

/** How many playouts to suggest: between those of the engines with fixed numbers. */
const SUGGESTED_PLAYOUTS = 300;

/** Chooses who plays `side`, and says what that player does. */
function PlayerSelect({
  side,
  player,
  welcome: { engines, net },
  onChange,
}: {
  side: Side;
  player: Player;
  welcome: Welcome;
  onChange: (player: Player) => void;
}) {
  const descriptionId = useId();
  const playouts =
    player !== "human" && "net" in player ? player.net.playouts : undefined;

  function choose(value: string) {
    // Engine names are never empty, so the empty value can stand for a human.
    if (value === "") onChange("human");
    else if (value === OWN_PLAYOUTS) onChange({ net: { playouts: SUGGESTED_PLAYOUTS } });
    else onChange({ engine: value });
  }

  let value = "";
  let description: string | undefined;
  if (playouts !== undefined) {
    value = OWN_PLAYOUTS;
    description = net?.description;
  } else if (player !== "human" && "engine" in player) {
    value = player.engine;
    description = engines.find(({ name }) => name === value)?.description;
  }

  return (
    <div className="player">
      <label>
        {sideName(side)} ({side})
        <select
          value={value}
          aria-describedby={description && descriptionId}
          onChange={({ target }) => choose(target.value)}
        >
          <option value="">Human</option>
          {engines.map(({ name }) => (
            <option key={name} value={name}>
              {name}
            </option>
          ))}
          {net && <option value={OWN_PLAYOUTS}>net-custom</option>}
        </select>
      </label>
      {net && playouts !== undefined && (
        <label>
          Playouts
          <input
            type="number"
            required
            min={1}
            max={net.max_playouts}
            // While the field is empty, there is no number to show.
            value={Number.isNaN(playouts) ? "" : playouts}
            onChange={({ target }) =>
              onChange({ net: { playouts: target.valueAsNumber } })
            }
          />
        </label>
      )}
      {description && (
        <p id={descriptionId} className="hint">
          {description}
        </p>
      )}
    </div>
  );
}
