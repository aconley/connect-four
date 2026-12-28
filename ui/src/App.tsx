import { useEffect, useState } from "react";
import { GameView } from "./GameView";
import { MoveList } from "./MoveList";
import { defaultGame, SetupForm } from "./SetupForm";
import { useServer } from "./useServer";
import { hasEngine } from "./values";

export function App() {
  const { status, welcome, game, error, send, reconnect } = useServer();
  const isOpen = status === "open";
  // Only the page needs to know, and it holds for later games too.
  const [showEvaluations, setShowEvaluations] = useState(false);

  // Start a game as soon as the server is ready.
  useEffect(() => {
    if (welcome && !game) send(defaultGame(welcome));
  }, [welcome, game, send]);

  return (
    <main>
      <h1>Connect 4</h1>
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
            isOpen={isOpen}
            send={send}
            showEvaluations={showEvaluations}
            onShowEvaluations={setShowEvaluations}
          />
        )}
        <aside>
          {/* Reconnecting resets the form, since the server may offer other engines. */}
          {welcome && <SetupForm welcome={welcome} isEnabled={isOpen} onStart={send} />}
          {game && (
            <section aria-label="Moves">
              <MoveList
                moves={game.moves}
                showEvaluations={showEvaluations && hasEngine(game)}
              />
            </section>
          )}
        </aside>
      </div>
    </main>
  );
}
