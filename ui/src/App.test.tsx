import { cleanup, render, screen, within } from "@testing-library/react";
import { userEvent } from "@testing-library/user-event";
import { act, StrictMode } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { App } from "./App";
import type {
  GameState,
  MoveValue,
  PlayedMove,
  ServerMessage,
  Side,
  Welcome,
} from "./messages";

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
  engines: [
    { name: "greedy", description: "Wins if it can." },
    { name: "random", description: "Plays any move." },
  ],
  net: { description: "Searches as you say.", max_playouts: 10000 },
};

/** A board with these pieces in columns 1, 2, …, and the other columns empty. */
function board(...columns: Side[][]): Side[][] {
  return Array.from({ length: 7 }, (_, column) => columns[column] ?? []);
}

/** Moves in these columns, without evaluations. */
function played(...columns: string[]): PlayedMove[] {
  return columns.map((column) => ({ column }));
}

/** The game after 1. 4 4. */
function state(changes: Partial<GameState> = {}): GameState {
  return {
    type: "state",
    players: { first: "human", second: "human" },
    moves: played("4", "4"),
    board: board([], [], [], ["first", "second"]),
    winning_cells: [],
    to_move: "first",
    legal: ["1", "2", "3", "4", "5", "6", "7"],
    can_undo: true,
    status: { kind: "human_turn" },
    analysis: { kind: "off" },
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
    { type: "new_game", first: "human", second: { engine: "greedy" } },
  ]);
});

test("the form starts the game that was set up", async () => {
  const socket = renderGame(state());
  await userEvent.selectOptions(screen.getByLabelText("Red (first)"), "random");
  await userEvent.selectOptions(screen.getByLabelText("Yellow (second)"), "Human");
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  expect(socket.sent.at(-1)).toEqual({
    type: "new_game",
    first: { engine: "random" },
    second: "human",
  });
});

test("the form says what the chosen player does", async () => {
  renderGame(state());
  await userEvent.selectOptions(
    screen.getByRole("combobox", {
      name: "Yellow (second)",
      description: "Wins if it can.",
    }),
    "random",
  );
  screen.getByRole("combobox", {
    name: "Yellow (second)",
    description: "Plays any move.",
  });
  screen.getByRole("combobox", { name: "Red (first)", description: "" });
  expect(screen.queryByText("Wins if it can.")).toBeNull();
});

test("the net can play with a chosen number of playouts", async () => {
  const socket = renderGame(state());
  await userEvent.selectOptions(screen.getByLabelText("Yellow (second)"), "net-custom");
  screen.getByRole("combobox", { description: "Searches as you say." });
  const playouts = screen.getByLabelText("Playouts");
  await userEvent.clear(playouts);
  await userEvent.type(playouts, "25");
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  expect(socket.sent.at(-1)).toMatchObject({ second: { net: { playouts: 25 } } });
});

test.each(["", "0", "10001", "1.5"])(
  "no game starts with %j playouts",
  async (number) => {
    const socket = renderGame(state());
    await userEvent.selectOptions(screen.getByLabelText("Red (first)"), "net-custom");
    const playouts = screen.getByLabelText("Playouts");
    await userEvent.clear(playouts);
    if (number) await userEvent.type(playouts, number);
    const sent = socket.sent.length;
    await userEvent.click(screen.getByRole("button", { name: "Start" }));
    expect(socket.sent).toHaveLength(sent);
  },
);

test("without a net on the server, the form does not offer it", () => {
  render(<App />);
  lastSocket().receive({ ...WELCOME, net: null });
  expect(screen.queryByRole("option", { name: "net-custom" })).toBeNull();
});

test("a net is called by its number of playouts", () => {
  renderGame(state({ players: { first: "human", second: { net: { playouts: 300 } } } }));
  expect(screen.getByRole("status").textContent).toBe(
    "Yellow (net-300) played 4. Red to move.",
  );
});

test("moves are listed by turn", () => {
  renderGame(state({ moves: played("4", "4", "3") }));
  const rows = within(screen.getByRole("table")).getAllByRole("row");
  expect(rows.map((row) => row.textContent)).toEqual(["TurnRedYellow", "144", "23"]);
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
  lastSocket().receive({
    ...WELCOME,
    engines: [{ name: "my  engine", description: "" }],
  });
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  expect(lastSocket().sent.at(-1)).toMatchObject({ second: { engine: "my  engine" } });
  await userEvent.selectOptions(screen.getByLabelText("Red (first)"), "my  engine");
  await userEvent.click(screen.getByRole("button", { name: "Start" }));
  expect(lastSocket().sent.at(-1)).toMatchObject({ first: { engine: "my  engine" } });
});

test.each<[string, Partial<GameState>]>([
  ["Yellow (greedy) played 4. Red to move.", {}],
  [
    "Yellow (greedy) is thinking…",
    { moves: played("4"), to_move: "second", status: { kind: "engine_turn" } },
  ],
])("against an engine the status line says: %s", (text, changes) => {
  renderGame(
    state({ players: { first: "human", second: { engine: "greedy" } }, ...changes }),
  );
  expect(screen.getByRole("status").textContent).toBe(text);
});

test("clicking a column plays it", async () => {
  const socket = renderGame(state());
  await userEvent.click(screen.getByRole("button", { name: /^Play column 4/ }));
  expect(socket.sent.at(-1)).toEqual({ type: "play", column: "4" });
});

test.each(["{Enter}", " "])("a column can be played with %j", async (key) => {
  const socket = renderGame(state());
  screen.getByRole("button", { name: "Play column 2: empty" }).focus();
  await userEvent.keyboard(key);
  expect(socket.sent.at(-1)).toEqual({ type: "play", column: "2" });
});

test("a double-click plays once", async () => {
  const socket = renderGame(state());
  const sentBefore = socket.sent.length;
  await userEvent.dblClick(screen.getByRole("button", { name: /^Play column 4/ }));
  expect(socket.sent).toHaveLength(sentBefore + 1);
});

test("holding a key down plays once", async () => {
  const socket = renderGame(state());
  const sentBefore = socket.sent.length;
  screen.getByRole("button", { name: /^Play column 4/ }).focus();
  await userEvent.keyboard("{Enter>5/}");
  expect(socket.sent).toHaveLength(sentBefore + 1);
});

test("a full column is not a button", async () => {
  const full: Side[] = ["first", "second", "first", "second", "first", "second"];
  const socket = renderGame(
    state({ board: board(full), legal: ["2", "3", "4", "5", "6", "7"] }),
  );
  expect(screen.getAllByRole("button", { name: /^Play/ })).toHaveLength(6);
  const column = screen.getByRole("img", { name: /^Column 1: Red, Yellow/ });
  expect(column.getAttribute("tabindex")).toBe("-1");
  const sentBefore = socket.sent.length;
  await userEvent.click(column);
  expect(socket.sent).toHaveLength(sentBefore);
});

/** The pieces drawn, each as its side and where its middle is. */
function drawnPieces(): string[] {
  return [...document.querySelectorAll("circle.piece")].map(
    (piece) =>
      `${piece.classList[1]} ${piece.getAttribute("cx")} ${piece.getAttribute("cy")}`,
  );
}

test("pieces are drawn in their cells, row 0 at the bottom", () => {
  renderGame(state({ board: board(["second"], [], [], ["first", "second"]) }));
  expect(drawnPieces()).toEqual(["second 50 550", "first 350 550", "second 350 450"]);
});

test("a column says what is in it, from the bottom up", () => {
  renderGame(state());
  expect(
    screen.getByRole("button", { name: "Play column 4: Red, Yellow, last move" }),
  ).toBeDefined();
  expect(screen.getByRole("button", { name: "Play column 1: empty" })).toBeDefined();
});

test("the last piece is marked", () => {
  renderGame(state());
  const marks = document.querySelectorAll(".last-move");
  expect(marks).toHaveLength(1);
  expect(marks[0]?.getAttribute("cy")).toBe("450");
});

test("the winning cells are marked", () => {
  const cells = [0, 1, 2, 3].map((row) => ({ column: "1", row }));
  renderGame(
    state({
      moves: played("1", "2", "1", "2", "1", "2", "1"),
      board: board(["first", "first", "first", "first"], ["second", "second", "second"]),
      winning_cells: cells,
      legal: [],
      status: { kind: "finished", winner: "first" },
    }),
  );
  const column = screen.getByRole("img", { name: /^Column 1: Red \(winning\), Red/ });
  const rings = [...column.querySelectorAll(".winning")];
  expect(rings.map((ring) => ring.getAttribute("cy"))).toEqual([
    "550",
    "450",
    "350",
    "250",
  ]);
  expect(document.querySelectorAll(".winning")).toHaveLength(4);
});

test("a legal column shows where the piece of the side to move would land", () => {
  renderGame(state({ to_move: "second" }));
  const landing = screen
    .getByRole("button", { name: /^Play column 4/ })
    .querySelector(".landing");
  expect(landing?.classList.contains("second")).toBe(true);
  expect(landing?.getAttribute("cy")).toBe("350");
});

test("only a new piece gets a new element", () => {
  const socket = renderGame(state());
  const before = [...document.querySelectorAll("circle.piece")];
  socket.receive(
    state({
      moves: played("4", "4", "1"),
      board: board(["first"], [], [], ["first", "second"]),
    }),
  );
  const after = [...document.querySelectorAll("circle.piece")];
  expect(after).toHaveLength(3);
  expect(after.slice(1)).toEqual(before);
  expect(after[1]).toBe(before[0]);
});

test("a column keeps the keyboard focus after it is played", async () => {
  const socket = renderGame(state());
  const column = screen.getByRole("button", { name: "Play column 2: empty" });
  column.focus();
  await userEvent.keyboard("{Enter}");
  socket.receive(
    state({
      moves: played("4", "4", "2"),
      board: board([], ["first"], [], ["first", "second"]),
      legal: [],
      status: { kind: "engine_turn" },
    }),
  );
  expect(document.activeElement).toBe(column);
  expect(column.getAttribute("aria-label")).toBe("Column 2: Red, last move");
  expect(column.getAttribute("role")).toBe("img");
});

test.each<[string, Partial<GameState>]>([
  ["Red to move.", {}],
  ["Yellow is thinking…", { to_move: "second", status: { kind: "engine_turn" } }],
  ["Yellow wins.", { status: { kind: "finished", winner: "second" } }],
  ["The game is a draw.", { status: { kind: "finished", winner: null } }],
  [
    "Yellow resigned. Red wins.",
    { to_move: "second", status: { kind: "engine_resigned" } },
  ],
  [
    "Yellow failed: it crashed.",
    { to_move: "second", status: { kind: "engine_failed", reason: "it crashed" } },
  ],
])("the status line says: %s", (text, changes) => {
  renderGame(state(changes));
  expect(screen.getByRole("status").textContent).toBe(text);
});

test("an error is shown until the next action", async () => {
  const socket = renderGame(state());
  socket.receive({ type: "error", message: "illegal move: 1" });
  // A state can arrive at any time, for example with another result of the analysis.
  socket.receive(state());
  expect(screen.getByRole("alert").textContent).toBe("illegal move: 1");
  await userEvent.click(screen.getByRole("button", { name: /^Play column 4/ }));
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

/** A value for every column of `state()`. */
const VALUES: MoveValue[] = [
  { column: "1", result: "draw" },
  { column: "2", result: "loss", moves: 7 },
  { column: "3", result: "win", moves: 9 },
  { column: "4", result: "win", moves: 4 },
  { column: "5", result: "win", moves: 4 },
  { column: "6", result: "draw" },
  { column: "7", result: "loss", moves: 2 },
];

function checkbox(): HTMLInputElement {
  return screen.getByRole<HTMLInputElement>("checkbox", {
    name: "Show what each move is worth",
  });
}

/** The values drawn on the board, the best ones marked with `*`. */
function drawnValues(): string[] {
  return [...document.querySelectorAll(".value")].map(
    (value) => value.textContent + (value.querySelector(".best") ? "*" : ""),
  );
}

test("the checkbox asks the server and shows what it says", async () => {
  const socket = renderGame(state());
  expect(checkbox().checked).toBe(false);
  await userEvent.click(checkbox());
  expect(socket.sent.at(-1)).toEqual({ type: "analyze", on: true });
  socket.receive(state({ analysis: { kind: "on", values: [] } }));
  expect(checkbox().checked).toBe(true);
  await userEvent.click(checkbox());
  expect(socket.sent.at(-1)).toEqual({ type: "analyze", on: false });
});

test("the values are shown, with the best ones marked", () => {
  renderGame(state({ analysis: { kind: "on", values: VALUES } }));
  expect(drawnValues()).toEqual(["D", "L7", "W9", "W4*", "W4*", "D", "L2"]);
  expect(
    screen.getByRole("button", { name: /^Play column 4: .*, win in 4 \(best\)$/ }),
  ).toBeDefined();
  expect(
    screen.getByRole("button", { name: "Play column 2: empty, loss in 7" }),
  ).toBeDefined();
  expect(screen.getByText(/the side to move wins/).textContent).not.toContain("seconds");
});

test("wins, losses and draws have colors of their own", () => {
  renderGame(state({ analysis: { kind: "on", values: VALUES } }));
  const drawnWith = (result: string) =>
    [...document.querySelectorAll(`.value.${result}`)].map((value) => value.textContent);
  expect(drawnWith("win")).toEqual(["W9", "W4", "W4"]);
  expect(drawnWith("loss")).toEqual(["L7", "L2"]);
  expect(drawnWith("draw")).toEqual(["D", "D"]);
});

test("resting the mouse on a column shows its value in words", () => {
  renderGame(state({ analysis: { kind: "on", values: VALUES } }));
  const titles = [...document.querySelectorAll(".column title")];
  expect(titles.map((title) => title.textContent).slice(1, 4)).toEqual([
    "loss in 7",
    "win in 9",
    "win in 4 (best)",
  ]);
});

test("a draw is best when every other move loses", () => {
  const values: MoveValue[] = VALUES.map(({ column }) =>
    column === "3" ? { column, result: "draw" } : { column, result: "loss", moves: 5 },
  );
  renderGame(state({ analysis: { kind: "on", values } }));
  expect(drawnValues()).toEqual(["L5", "L5", "D*", "L5", "L5", "L5", "L5"]);
});

test("a later loss is better than a sooner one", () => {
  const values: MoveValue[] = VALUES.map(({ column }) => ({
    column,
    result: "loss",
    moves: column === "3" ? 6 : 1,
  }));
  renderGame(state({ analysis: { kind: "on", values } }));
  expect(drawnValues()).toEqual(["L1", "L1", "L6*", "L1", "L1", "L1", "L1"]);
});

test("a value that is still being computed is shown as such", () => {
  renderGame(state({ analysis: { kind: "on", values: VALUES.slice(0, 2) } }));
  expect(drawnValues()).toEqual(["D", "L7", "…", "…", "…", "…", "…"]);
  expect(screen.getByText(/the side to move wins/).textContent).toContain("seconds");
});

test("a full column and a finished game have no values", () => {
  const full: Side[] = ["first", "second", "first", "second", "first", "second"];
  const socket = renderGame(
    state({ board: board(full), analysis: { kind: "on", values: [] } }),
  );
  expect(drawnValues()).toHaveLength(6);
  socket.receive(
    state({
      analysis: { kind: "on", values: [] },
      status: { kind: "finished", winner: null },
      legal: [],
    }),
  );
  expect(drawnValues()).toEqual([]);
  expect(screen.queryByText(/the side to move wins/)).toBeNull();
});

/** A game against an engine with each kind of evaluation. */
function evaluatedGame(): GameState {
  const evaluations: PlayedMove["evaluation"][] = [
    { kind: "estimate", score: 35, depth: 14 },
    { kind: "estimate", score: -35, depth: 1 },
    { kind: "estimate", score: 0, depth: 14 },
    { kind: "expected_score", percent: 72 },
    { kind: "certain", result: "win", moves: 4 },
    { kind: "certain", result: "loss", moves: 7 },
    { kind: "certain", result: "draw" },
  ];
  // Every second move is the human's, which has no evaluation.
  const moves = evaluations.flatMap((evaluation) => [
    { column: "1" },
    { column: "2", evaluation },
  ]);
  return state({ players: { first: "human", second: { engine: "hard" } }, moves });
}

function enginesCheckbox(): HTMLInputElement {
  return screen.getByRole<HTMLInputElement>("checkbox", {
    name: "Show what the engines think",
  });
}

function drawnEvaluations(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>(".evaluation")];
}

test("two humans are not offered what engines think", () => {
  renderGame(state());
  expect(
    screen.queryByRole("checkbox", { name: "Show what the engines think" }),
  ).toBeNull();
});

test("what the engines think is hidden until asked for", async () => {
  const socket = renderGame(evaluatedGame());
  expect(enginesCheckbox().checked).toBe(false);
  expect(drawnEvaluations()).toEqual([]);
  const sentBefore = socket.sent.length;
  await userEvent.click(enginesCheckbox());
  expect(
    drawnEvaluations().map((drawn) => drawn.querySelector("[aria-hidden]")?.textContent),
  ).toEqual(["+35/14", "\u221235/1", "0/14", "72%", "W4", "L7", "D"]);
  expect(screen.getByText(/the engine is certain to win/)).toBeDefined();
  // Only the page needs to know.
  expect(socket.sent).toHaveLength(sentBefore);
  await userEvent.click(enginesCheckbox());
  expect(drawnEvaluations()).toEqual([]);
  expect(screen.queryByText(/the engine is certain to win/)).toBeNull();
});

test("an evaluation says in words what it means, and has its color", async () => {
  renderGame(evaluatedGame());
  await userEvent.click(enginesCheckbox());
  expect(drawnEvaluations().map((drawn) => drawn.title)).toEqual([
    "estimated at +35, looking 14 moves ahead",
    "estimated at \u221235, looking 1 move ahead",
    "estimated at 0, looking 14 moves ahead",
    "expects a score of 72%",
    "win in 4",
    "loss in 7",
    "draw",
  ]);
  expect(drawnEvaluations().map((drawn) => drawn.className)).toEqual([
    "evaluation",
    "evaluation",
    "evaluation",
    "evaluation",
    "evaluation win",
    "evaluation loss",
    "evaluation draw",
  ]);
});

test("what the engines think is still shown in the next game", async () => {
  const socket = renderGame(evaluatedGame());
  await userEvent.click(enginesCheckbox());
  socket.receive(state({ moves: [], can_undo: false }));
  // Two people play, so nothing about engines is left.
  expect(document.querySelector(".with-evaluations")).toBeNull();
  socket.receive(evaluatedGame());
  expect(enginesCheckbox().checked).toBe(true);
  expect(drawnEvaluations()).toHaveLength(7);
});
