import { useState } from "react";
import type { NewGame, Player, Side, Topology, Welcome } from "./messages";
import { sideName, VARIANT_NAMES } from "./names";

/** The most komi the form accepts: more than the board has squares is pointless. */
const MAX_KOMI = 25;

/** The game to start with: a human against the first engine. */
export function defaultGame({ variants, engines }: Welcome): NewGame {
  return {
    type: "new_game",
    topology: variants[0]?.topology ?? "plane",
    komi: variants[0]?.default_komi ?? 0,
    first: "human",
    second: engines[0] === undefined ? "human" : { engine: engines[0] },
  };
}

/** Chooses the variant, the players and the komi of the next game. */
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
  // The text of the komi field, which need not be a number while editing. It
  // replaces `setup.komi`, which is only its initial value.
  const [komi, setKomi] = useState(String(setup.komi));

  function chooseVariant(topology: Topology) {
    setSetup({ ...setup, topology });
    const variant = welcome.variants.find((variant) => variant.topology === topology);
    if (variant) setKomi(String(variant.default_komi));
  }

  return (
    <form
      onSubmit={(event) => {
        event.preventDefault();
        onStart({ ...setup, komi: Number(komi) });
      }}
    >
      <fieldset disabled={!isEnabled}>
        <legend>New game</legend>
        <label>
          Variant
          <select
            value={setup.topology}
            onChange={(event) => chooseVariant(event.target.value as Topology)}
          >
            {welcome.variants.map(({ topology }) => (
              <option key={topology} value={topology}>
                {VARIANT_NAMES[topology]}
              </option>
            ))}
          </select>
        </label>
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
        <label>
          Komi for {sideName("second")}
          <input
            type="number"
            required
            min={-MAX_KOMI}
            max={MAX_KOMI}
            value={komi}
            onChange={(event) => setKomi(event.target.value)}
          />
        </label>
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
