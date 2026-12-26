import { useCallback, useEffect, useRef, useState } from "react";
import type { ClientMessage, GameState, ServerMessage, Welcome } from "./messages";

/** What the server has said so far on the current connection. */
interface Connection {
  status: "connecting" | "open" | "closed";
  welcome: Welcome | null;
  game: GameState | null;
  /** Why the last action was refused, until the next action. */
  error: string | null;
}

const CONNECTING: Connection = {
  status: "connecting",
  welcome: null,
  game: null,
  error: null,
};

/** Connects to the server that served the page. */
export function useServer() {
  const [connection, setConnection] = useState(CONNECTING);
  // Changing this opens a new connection.
  const [attempt, setAttempt] = useState(0);
  const socketRef = useRef<WebSocket | null>(null);

  // biome-ignore lint/correctness/useExhaustiveDependencies: `attempt` is a trigger
  useEffect(() => {
    const scheme = location.protocol === "https:" ? "wss" : "ws";
    const socket = new WebSocket(`${scheme}://${location.host}/ws`);
    socketRef.current = socket;
    setConnection(CONNECTING);
    // Ends the listeners along with the effect, so that a socket which is
    // being replaced cannot change the state of the new one.
    const listeners = new AbortController();
    const { signal } = listeners;
    socket.addEventListener(
      "message",
      (event) => {
        const message: ServerMessage = JSON.parse(event.data);
        setConnection((previous) => receive(previous, message));
      },
      { signal },
    );
    socket.addEventListener(
      "close",
      () => setConnection((previous) => ({ ...previous, status: "closed" })),
      { signal },
    );
    return () => {
      listeners.abort();
      socket.close();
    };
  }, [attempt]);

  // `useCallback` returns the same function on every render, so that effects can
  // depend on it without running again each time.
  const send = useCallback((message: ClientMessage) => {
    socketRef.current?.send(JSON.stringify(message));
    setConnection((previous) => ({ ...previous, error: null }));
  }, []);
  const reconnect = useCallback(() => setAttempt((count) => count + 1), []);

  return { ...connection, send, reconnect };
}

function receive(previous: Connection, message: ServerMessage): Connection {
  switch (message.type) {
    case "welcome":
      return { status: "open", welcome: message, game: null, error: null };
    case "state":
      return { ...previous, game: message };
    case "error":
      return { ...previous, error: message.message };
  }
}
