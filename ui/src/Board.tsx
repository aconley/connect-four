import type { CSSProperties } from "react";
import type { Column, GameState, Side } from "./messages";
import { sideName } from "./names";
import { type ShownValue, shownValue } from "./values";

const COLUMNS = 7;
const ROWS = 6;
/** The width and height of a cell in SVG units. */
const CELL = 100;
/** The radius of a hole in the panel. */
const HOLE = 40;
const WIDTH = COLUMNS * CELL;
const BOARD_HEIGHT = ROWS * CELL;
/** The height of the strip below the board with the column numbers. */
const LABELS = 60;

/** Where the middle of a row is, from the top. Row 0 is the bottom one. */
function middleOf(row: number): number {
  return (ROWS - 1 - row) * CELL + CELL / 2;
}

/** A circle as part of a path. */
function circlePath(x: number, y: number, r: number): string {
  return `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0Z`;
}

/** The front of the board: a rectangle with a hole for each cell. */
const PANEL = [
  `M16 0H${WIDTH - 16}Q${WIDTH} 0 ${WIDTH} 16V${BOARD_HEIGHT - 16}`,
  `Q${WIDTH} ${BOARD_HEIGHT} ${WIDTH - 16} ${BOARD_HEIGHT}H16`,
  `Q0 ${BOARD_HEIGHT} 0 ${BOARD_HEIGHT - 16}V16Q0 0 16 0Z`,
  ...Array.from({ length: COLUMNS * ROWS }, (_, i) =>
    circlePath((i % COLUMNS) * CELL + CELL / 2, middleOf(Math.floor(i / COLUMNS)), HOLE),
  ),
].join("");

/**
 * The board, with the columns numbered below it. Calls `onPlay` with a legal
 * column; without `onPlay` it only shows the game.
 */
export function Board({
  game,
  onPlay,
}: {
  game: GameState;
  onPlay: ((column: Column) => void) | undefined;
}) {
  const lastMove = game.moves.at(-1)?.column;
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset cannot hold SVG shapes
    <svg
      className="board"
      viewBox={`0 0 ${WIDTH} ${BOARD_HEIGHT + LABELS}`}
      role="group"
      aria-label="Board"
    >
      {/* Behind the panel, so that a falling piece is seen through the holes. */}
      <g>
        {game.board.map((pieces, column) =>
          pieces.map((side, row) => (
            <circle
              // A piece keeps its element while it stays where it is, so only a
              // new one falls.
              // biome-ignore lint/suspicious/noArrayIndexKey: the cell is the identity
              key={`${column},${row}`}
              className={`piece ${side}`}
              cx={column * CELL + CELL / 2}
              cy={middleOf(row)}
              // A little larger than the hole, so that no gap shows.
              r={HOLE + 3}
              // It starts just above the board.
              style={{ "--drop": `${-(ROWS - row) * CELL}px` } as CSSProperties}
            />
          )),
        )}
      </g>
      <path className="panel" d={PANEL} fillRule="evenodd" />
      {game.board.map((pieces, index) => {
        const column = String(index + 1);
        return (
          <BoardColumn
            key={column}
            column={column}
            pieces={pieces}
            winningRows={game.winning_cells
              .filter((cell) => cell.column === column)
              .map((cell) => cell.row)}
            isLastMove={column === lastMove}
            toMove={game.to_move}
            value={shownValue(game, column)}
            onPlay={
              onPlay && game.legal.includes(column) ? () => onPlay(column) : undefined
            }
          />
        );
      })}
    </svg>
  );
}

/**
 * What lies in front of the panel in one column: the marks on its pieces, what a move
 * into it is worth, its number, and the area that is clicked.
 */
function BoardColumn({
  column,
  pieces,
  winningRows,
  isLastMove,
  toMove,
  value,
  onPlay,
}: {
  column: Column;
  pieces: Side[];
  winningRows: number[];
  isLastMove: boolean;
  toMove: Side;
  /** What to show in the cell where the next piece would land, or null for none. */
  value: ShownValue | null;
  /** Drops a piece here, or undefined if that is not possible now. */
  onPlay: (() => void) | undefined;
}) {
  const names = pieces.map(
    (side, row) => sideName(side) + (winningRows.includes(row) ? " (winning)" : ""),
  );
  const contents = [names.join(", ") || "empty"];
  if (isLastMove) contents.push("last move");
  if (value?.kind === "computing") contents.push("worth not yet known");
  const worth =
    value?.kind === "known" ? value.words + (value.isBest ? " (best)" : "") : null;
  if (worth) contents.push(worth);
  const label = `${onPlay ? "Play column" : "Column"} ${column}: ${contents.join(", ")}`;
  return (
    // The same element whether or not it is a button, so that the keyboard
    // focus stays on a column after a move.
    // biome-ignore lint/a11y/noStaticElementInteractions: it has handlers only as a button
    <g
      className={onPlay ? "column playable" : "column"}
      transform={`translate(${(Number(column) - 1) * CELL} 0)`}
      role={onPlay ? "button" : "img"}
      tabIndex={onPlay ? 0 : -1}
      aria-label={label}
      onClick={(event) => {
        // An engine can answer between the clicks of a double-click, so the
        // second one would play another turn. `detail` counts them.
        if (event.detail <= 1) onPlay?.();
      }}
      onKeyDown={(event) => {
        if (!onPlay || (event.key !== "Enter" && event.key !== " ")) return;
        event.preventDefault();
        // A key that is held down plays only once.
        if (!event.repeat) onPlay();
      }}
    >
      {/* Shown when the mouse rests on the column. */}
      {worth && <title>{worth}</title>}
      {/* Set in from the edges, so that the focus ring is not cut off. */}
      <rect
        className="hit"
        x={3}
        y={3}
        width={CELL - 6}
        height={BOARD_HEIGHT + LABELS - 6}
        rx={8}
      />
      {onPlay && (
        <circle
          className={`landing ${toMove}`}
          cx={CELL / 2}
          cy={middleOf(pieces.length)}
          r={HOLE - 4}
        />
      )}
      {value && (
        <g
          className={value.kind === "known" ? `value ${value.result}` : "value"}
          transform={`translate(${CELL / 2} ${middleOf(pieces.length)})`}
        >
          {value.kind === "known" && value.isBest && (
            <circle className="best" r={HOLE - 4} />
          )}
          <text dy="0.35em">{value.kind === "known" ? value.short : "…"}</text>
        </g>
      )}
      {winningRows.map((row) => (
        <circle
          key={row}
          className="winning"
          cx={CELL / 2}
          cy={middleOf(row)}
          r={HOLE + 3}
        />
      ))}
      {isLastMove && pieces.length > 0 && (
        <circle
          // A new element for each piece, so that the mark waits for it to fall.
          key={pieces.length}
          className="last-move"
          cx={CELL / 2}
          cy={middleOf(pieces.length - 1)}
          r={11}
        />
      )}
      <text x={CELL / 2} y={BOARD_HEIGHT + 42}>
        {column}
      </text>
    </g>
  );
}
