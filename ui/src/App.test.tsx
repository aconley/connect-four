import { cleanup, render, screen, within } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { act, StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App";
import type { Analysis, GameState, ServerMessage, Welcome } from "./messages";

/** Stands in for the browser's WebSocket, with the test as the server. */
class FakeSocket extends EventTarget {
  static opened: FakeSocket[] = [];
  sent: unknown[] = [];

  constructor(readonly url: string) {
    super();
    FakeSocket.opened.push(this);
  }

  send(text: string) {
    this.sent.push(JSON.parse(text));
  }

  isClosed = false;

  close() {
    this.isClosed = true;
  }

  receive(message: ServerMessage) {
    const event = new MessageEvent("message", { data: JSON.stringify(message) });
    act(() => void this.dispatchEvent(event));
  }

  drop() {
    act(() => void this.dispatchEvent(new Event("close")));
  }
}

const WELCOME: Welcome = {
  type: "welcome",
  engines: ["greedy", "random"],
  variants: [
    { topology: "plane", default_komi: 2 },
    // Not the real default, so that tests can tell the two variants apart.
    { topology: "torus", default_komi: 0 },
  ],
};

/** The game after 1. a1 c3, with a shortened `legal` unless overridden. */
function state(changes: Partial<GameState> = {}): GameState {
  return {
    type: "state",
    topology: "plane",
    komi: 2,
    players: { first: "human", second: "human" },
    moves: ["a1", "c3"],
    pieces: { first: ["a1"], second: ["c3"] },
    margin: -2,
    to_move: "first",
    legal: ["b1", "e5"],
    control: {
      first: ["b1", "a2"],
      second: ["c2", "b3", "d3", "c4"],
    },
    can_undo: true,
    evaluation: null,
    analysis: null,
    status: { kind: "human_turn" },
    ...changes,
  };
}

/** Renders the app connected to a server that has sent `game`. */
function renderGame(game: GameState): FakeSocket {
  render(<App />);
  const socket = lastSocket();
  socket.receive(WELCOME);
  socket.receive(game);
  return socket;
}

function lastSocket(): FakeSocket {
  const socket = FakeSocket.opened.at(-1);
  if (!socket) throw new Error("the app has not connected");
  return socket;
}

beforeEach(() => {
  FakeSocket.opened = [];
  vi.stubGlobal("WebSocket", FakeSocket);
});

afterEach(cleanup);

test("connecting starts a game against the first engine", () => {
  render(<App />);
  lastSocket().receive(WELCOME);
  expect(lastSocket().url).toBe(`ws://${location.host}/ws`);
  expect(lastSocket().sent).toEqual([
    {
      type: "new_game",
      topology: "plane",
      komi: 2,
      first: "human",
      second: { engine: "greedy" },
    },
  ]);
});

test("the form starts the game that was set up", async () => {
  const socket = renderGame(state());
  await userEvent.selectOptions(screen.getByLabelText("X (first)"), "random");
  await userEvent.selectOptions(screen.getByLabelText("O (second)"), "Human");
  await userEvent.clear(screen.getByLabelText("Komi for O"));
  await userEvent.type(screen.getByLabelText("Komi for O"), "-3");
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  expect(socket.sent.at(-1)).toEqual({
    type: "new_game",
    topology: "plane",
    komi: -3,
    first: { engine: "random" },
    second: "human",
  });
});

test("choosing a variant sets its usual komi", async () => {
  const socket = renderGame(state());
  await userEvent.selectOptions(screen.getByLabelText("Variant"), "British Donuts");
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  expect(socket.sent.at(-1)).toMatchObject({ topology: "torus", komi: 0 });
});

test.each(["", "1.5", "26"])("a komi of %j does not start a game", async (komi) => {
  const socket = renderGame(state());
  const sentBefore = socket.sent.length;
  await userEvent.clear(screen.getByLabelText("Komi for O"));
  if (komi) await userEvent.type(screen.getByLabelText("Komi for O"), komi);
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  expect(socket.sent).toHaveLength(sentBefore);
});

test("moves are listed by turn, passes included", () => {
  renderGame(state({ moves: ["a1", "c3", "e5", "pass", "e4"] }));
  const rows = within(screen.getByRole("table")).getAllByRole("row");
  expect(rows.map((row) => row.textContent)).toEqual([
    "TurnXO",
    "1a1c3",
    "2e5pass",
    "3e4",
  ]);
});

test("undo is sent to the server", async () => {
  const socket = renderGame(state());
  await userEvent.click(screen.getByRole("button", { name: "Undo" }));
  expect(socket.sent.at(-1)).toEqual({ type: "undo" });
});

test("undo is disabled when there is nothing to undo", () => {
  renderGame(state({ moves: [], can_undo: false }));
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Undo" }).disabled).toBe(
    true,
  );
});

test("an engine whose name has odd spacing can be chosen", async () => {
  render(<App />);
  lastSocket().receive({ ...WELCOME, engines: ["my  engine"] });
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  expect(lastSocket().sent.at(-1)).toMatchObject({ second: { engine: "my  engine" } });
  await userEvent.selectOptions(screen.getByLabelText("X (first)"), "my  engine");
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  expect(lastSocket().sent.at(-1)).toMatchObject({ first: { engine: "my  engine" } });
});

test.each<[string, Partial<GameState>]>([
  ["O (greedy) played c3. X to move.", {}],
  [
    "O (greedy) is thinking…",
    { moves: ["a1"], to_move: "second", status: { kind: "engine_turn" } },
  ],
  [
    "X has no legal square and passes. O (greedy) is thinking…",
    { moves: ["a1", "c3", "pass"], to_move: "second", status: { kind: "engine_turn" } },
  ],
])("against an engine the status line says: %s", (text, changes) => {
  renderGame(
    state({ players: { first: "human", second: { engine: "greedy" } }, ...changes }),
  );
  expect(screen.getByRole("status").textContent).toBe(text);
});

test("clicking a legal square plays it", async () => {
  const socket = renderGame(state());
  await userEvent.click(screen.getByRole("button", { name: "Play e5" }));
  expect(socket.sent.at(-1)).toEqual({ type: "play", square: "e5" });
});

test("a legal square can be played from the keyboard", async () => {
  const socket = renderGame(state());
  screen.getByRole("button", { name: "Play b1" }).focus();
  await userEvent.keyboard("{Enter}");
  expect(socket.sent.at(-1)).toEqual({ type: "play", square: "b1" });
});

test("only legal squares can be played", () => {
  renderGame(state());
  const playable = screen.getAllByRole("button", { name: /^Play/ });
  expect(playable.map((square) => square.getAttribute("aria-label"))).toEqual([
    "Play b1",
    "Play e5",
  ]);
});

test("each side's pieces are shown on their squares", () => {
  renderGame(state());
  expect(screen.getByRole("img", { name: "a1: X" })).toBeDefined();
  expect(screen.getByRole("img", { name: "c3: O, last move" })).toBeDefined();
  expect(screen.getByRole("img", { name: "c4: empty" })).toBeDefined();
});

test("the plane board has 25 squares, with a1 at the bottom left", () => {
  renderGame(state());
  const board = within(screen.getByRole("group", { name: "Board" }));
  expect(board.getAllByText(/^[a-e][1-5]$/)).toHaveLength(25);
  const a1 = screen.getByRole("img", { name: "a1: X" });
  expect(a1.getAttribute("transform")).toBe("translate(0 400)");
});

test("the torus board repeats each edge square beyond the opposite edge", () => {
  renderGame(state({ topology: "torus" }));
  const board = within(screen.getByRole("group", { name: "Board" }));
  const placesOf = (square: string) =>
    board
      .getAllByText(square)
      .map((label) => label.parentElement?.getAttribute("transform"))
      .sort();
  expect(placesOf("c3")).toEqual(["translate(200 200)"]);
  expect(placesOf("a3")).toEqual(["translate(0 200)", "translate(500 200)"]);
  expect(placesOf("c1")).toEqual(["translate(200 -100)", "translate(200 400)"]);
  expect(placesOf("a1")).toHaveLength(3);
});

test("a torus square drawn more than once is one button", () => {
  renderGame(state({ topology: "torus", legal: ["b1", "e5"] }));
  expect(screen.getAllByRole("button", { name: /^Play/ })).toHaveLength(2);
  expect(screen.getAllByRole("img", { name: /^a1/ })).toHaveLength(1);
});

test("a square keeps the keyboard focus after it is played", async () => {
  const socket = renderGame(state());
  screen.getByRole("button", { name: "Play b1" }).focus();
  await userEvent.keyboard("{Enter}");
  const pieces = { first: ["a1", "b1"], second: ["c3"] };
  socket.receive(state({ moves: ["a1", "c3", "b1"], pieces, legal: ["e5"] }));
  expect(document.activeElement).toBe(
    screen.getByRole("img", { name: "b1: X, last move" }),
  );
});

test.each<[string, Partial<GameState>]>([
  ["X to move.", {}],
  [
    "O has no legal square and passes. X to move.",
    { moves: ["a1", "c3", "e5", "pass"], to_move: "first" },
  ],
  ["O is thinking…", { to_move: "second", status: { kind: "engine_turn" } }],
  ["O wins by 3.", { margin: -3, status: { kind: "finished", winner: "second" } }],
  ["The game is a draw.", { margin: 0, status: { kind: "finished", winner: null } }],
  ["O resigned. X wins.", { to_move: "second", status: { kind: "engine_resigned" } }],
  [
    "O failed: it crashed.",
    { to_move: "second", status: { kind: "engine_failed", reason: "it crashed" } },
  ],
])("the status line says: %s", (text, changes) => {
  renderGame(state(changes));
  expect(screen.getByRole("status").textContent).toBe(text);
});

test.each([
  [2, "X 1, O 1 + 2 komi"],
  [-1, "X 1, O 1 − 1 komi"],
  [0, "X 1, O 1"],
])("with a komi of %i the score is: %s", (komi, text) => {
  renderGame(state({ komi }));
  expect(screen.getByText(text)).toBeDefined();
});

test("an error is shown until the next state", () => {
  const socket = renderGame(state());
  socket.receive({ type: "error", message: "illegal move: c3" });
  expect(screen.getByRole("alert").textContent).toBe("illegal move: c3");
  socket.receive(state());
  expect(screen.queryByRole("alert")).toBeNull();
});

test("nothing can be played after losing the server", () => {
  renderGame(state()).drop();
  expect(screen.queryByRole("button", { name: /^Play/ })).toBeNull();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Undo" }).disabled).toBe(
    true,
  );
  expect(
    screen.getByRole<HTMLFieldSetElement>("group", { name: "New game" }).disabled,
  ).toBe(true);
});

test("a connection that has been replaced is closed and ignored", () => {
  // StrictMode replaces the first connection at once.
  render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
  const [replaced, current] = FakeSocket.opened;
  expect(FakeSocket.opened).toHaveLength(2);
  expect(replaced?.isClosed).toBe(true);
  current?.receive(WELCOME);
  current?.receive(state());
  replaced?.drop();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(current?.sent).toHaveLength(1);
});

test("after losing the server, reconnecting starts a new game", async () => {
  const lost = renderGame(state());
  lost.drop();
  await userEvent.click(screen.getByRole("button", { name: "Reconnect" }));
  expect(lastSocket()).not.toBe(lost);
  expect(screen.queryByRole("alert")).toBeNull();
  lastSocket().receive(WELCOME);
  expect(lastSocket().sent).toHaveLength(1);
});

test.each([
  [{ points: 2, exact: true }, "With best play, X wins by 2."],
  [{ points: -1, exact: true }, "With best play, O wins by 1."],
  [{ points: 0, exact: true }, "With best play, the game is a draw."],
  [{ points: -1.5, exact: false }, "O seems to be ahead by about 1.5."],
  [{ points: 0, exact: false }, "The game looks even."],
  [null, "The engine has not given one."],
])("the evaluation %j is put into words", (evaluation, words) => {
  renderGame(state({ evaluation }));
  expect(screen.getByText(words)).toBeDefined();
});

test("the evaluation is hidden until it is opened, and then stays open", async () => {
  const socket = renderGame(state({ evaluation: { points: 2, exact: true } }));
  const details = screen.getByText("Engine's evaluation").closest("details");
  expect(details?.open).toBe(false);
  await userEvent.click(screen.getByText("Engine's evaluation"));
  expect(details?.open).toBe(true);
  socket.receive(state({ evaluation: { points: 0, exact: true } }));
  expect(details?.open).toBe(true);
});

test("the squares each side controls are colored on request", async () => {
  const socket = renderGame(state());
  const classesOf = (name: string) => [...screen.getByLabelText(name).classList];
  expect(classesOf("a2: empty")).not.toContain("only-first");
  const toggle = screen.getByLabelText("Show who controls each square");
  await userEvent.click(toggle);
  expect(classesOf("a2: empty, only X can play")).toContain("only-first");
  expect(classesOf("c2: empty, only O can play")).toContain("only-second");
  expect(screen.queryByLabelText("Play e5")).not.toBeNull();
  // It stays on in the next game.
  socket.receive(state({ moves: [] }));
  expect(classesOf("c2: empty, only O can play")).toContain("only-second");
  await userEvent.click(toggle);
  expect(classesOf("c2: empty")).not.toContain("only-second");
});

test("a colored square can still be played", async () => {
  const socket = renderGame(state());
  await userEvent.click(screen.getByLabelText("Show who controls each square"));
  await userEvent.click(screen.getByRole("button", { name: "Play b1, only X can play" }));
  expect(socket.sent.at(-1)).toEqual({ type: "play", square: "b1" });
});

/** An analysis of `state()`: X can win by 1 with b1, and only draw with e5. */
const SOLVED: Analysis = {
  kind: "solved",
  margin: 1,
  moves: [
    { square: "b1", margin: 1 },
    { square: "e5", margin: 0 },
  ],
};

test("the value of each move is asked for and shown on request", async () => {
  const socket = renderGame(state());
  const sentBefore = socket.sent.length;
  const toggle = screen.getByLabelText("Show what each move is worth");
  await userEvent.click(toggle);
  expect(socket.sent.slice(sentBefore)).toEqual([{ type: "analyze", on: true }]);
  socket.receive(state({ analysis: { kind: "solving" } }));
  expect(screen.getByText(/^Solving the game/)).toBeDefined();
  socket.receive(state({ analysis: SOLVED }));
  expect(screen.getByRole("button", { name: "Play b1, worth +1, best" })).toBeDefined();
  expect(screen.getByRole("button", { name: "Play e5, worth 0" })).toBeDefined();
  expect(screen.getByText(/^With best play, X wins by 1\. Each number/)).toBeDefined();
  // Turning it off hides the values at once.
  await userEvent.click(toggle);
  expect(socket.sent.at(-1)).toEqual({ type: "analyze", on: false });
  expect(screen.getByRole("button", { name: "Play b1" })).toBeDefined();
});

test("the checkbox wins over an answer that comes late", async () => {
  const socket = renderGame(state());
  const toggle = screen.getByLabelText("Show what each move is worth");
  await userEvent.click(toggle);
  await userEvent.click(toggle);
  // The answer to the first click arrives after the second.
  socket.receive(state({ analysis: SOLVED }));
  expect(socket.sent.at(-1)).toEqual({ type: "analyze", on: false });
  expect(screen.queryByText(/Each number/)).toBeNull();
});

test("values are from the point of view of the side to move", async () => {
  const socket = renderGame(state());
  await userEvent.click(screen.getByLabelText("Show what each move is worth"));
  const moves = [
    { square: "b1", margin: 3 },
    { square: "e5", margin: -2 },
  ];
  socket.receive(
    state({ to_move: "second", analysis: { kind: "solved", margin: -2, moves } }),
  );
  expect(screen.getByRole("button", { name: "Play b1, worth −3" })).toBeDefined();
  expect(screen.getByRole("button", { name: "Play e5, worth +2, best" })).toBeDefined();
});

test("a new connection is asked for the values again", async () => {
  const lost = renderGame(state());
  await userEvent.click(screen.getByLabelText("Show what each move is worth"));
  lost.drop();
  await userEvent.click(screen.getByRole("button", { name: "Reconnect" }));
  lastSocket().receive(WELCOME);
  lastSocket().receive(state());
  expect(lastSocket().sent.at(-1)).toEqual({ type: "analyze", on: true });
});
