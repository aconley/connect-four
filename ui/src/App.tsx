import { useEffect, useState } from "react";
import { type Extras, GameView } from "./GameView";
import { MoveList } from "./MoveList";
import { VARIANT_NAMES } from "./names";
import { defaultGame, SetupForm } from "./SetupForm";
import { useServer } from "./useServer";

export function App() {
  const { status, welcome, game, error, send, reconnect } = useServer();
  const isOpen = status === "open";
  // Kept here, because a new connection starts without a game.
  const [extras, setExtras] = useState<Extras>({ control: false, values: false });

  // Start a game as soon as the server is ready.
  useEffect(() => {
    if (welcome && !game) send(defaultGame(welcome));
  }, [welcome, game, send]);

  return (
    <main>
      <h1>{VARIANT_NAMES[game?.topology ?? "plane"]}</h1>
      {error && <p role="alert">{error}</p>}
      {status === "connecting" && <p>Connecting…</p>}
      {status === "closed" && (
        <p role="alert">
          The server is not answering{game && ", and the game is lost"}.{" "}
          <button type="button" onClick={reconnect}>
            Reconnect
          </button>
        </p>
      )}
      <div className="columns">
        {game && (
          <GameView
            game={game}
            extras={extras}
            onExtrasChange={setExtras}
            isOpen={isOpen}
            send={send}
          />
        )}
        <aside>
          {/* Reconnecting resets the form, since the server may offer other engines. */}
          {welcome && <SetupForm welcome={welcome} isEnabled={isOpen} onStart={send} />}
          {game && (
            <section aria-label="Moves">
              <MoveList moves={game.moves} />
            </section>
          )}
        </aside>
      </div>
    </main>
  );
}
