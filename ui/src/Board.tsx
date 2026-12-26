import type { GameState, Side, Square } from "./messages";
import { sideName } from "./names";

const SIZE = 5;
/** The width of a square in SVG units. */
const CELL = 100;

/** One square as drawn; on the torus some squares are drawn twice. */
interface Cell {
  square: Square;
  /** Where to draw it: columns from the left and rows from the bottom, from 0. */
  col: number;
  row: number;
  /** Whether this is a second copy, beyond the edge where the board wraps. */
  isCopy: boolean;
}

function squareName(col: number, row: number): Square {
  return `${"abcde"[col]}${row + 1}`;
}

function boardCells(): Cell[] {
  const cells: Cell[] = [];
  for (let row = 0; row < SIZE; row++) {
    for (let col = 0; col < SIZE; col++) {
      cells.push({ square: squareName(col, row), col, row, isCopy: false });
    }
  }
  return cells;
}

/**
 * The copies around the edge of the torus: each edge square again beyond the
 * opposite edge, next to the squares it touches there.
 */
function copiedCells(): Cell[] {
  const last = SIZE - 1;
  const cells: Cell[] = [];
  for (let i = 0; i < SIZE; i++) {
    cells.push(
      { square: squareName(last, i), col: -1, row: i, isCopy: true },
      { square: squareName(0, i), col: SIZE, row: i, isCopy: true },
      { square: squareName(i, last), col: i, row: -1, isCopy: true },
      { square: squareName(i, 0), col: i, row: SIZE, isCopy: true },
    );
  }
  return cells;
}

const PLANE_CELLS = boardCells();
const TORUS_CELLS = [...copiedCells(), ...PLANE_CELLS];

/**
 * The board, with row 5 at the top. Calls `onPlay` with a legal square; without
 * `onPlay` it only shows the game. With `showControl` it also colors the empty
 * squares where only one side can still place. With `showValues` it shows what each
 * move is worth, once the server has said so.
 */
export function Board({
  game,
  showControl,
  showValues,
  onPlay,
}: {
  game: GameState;
  showControl: boolean;
  showValues: boolean;
  onPlay: ((square: Square) => void) | undefined;
}) {
  const isTorus = game.topology === "torus";
  const cells = isTorus ? TORUS_CELLS : PLANE_CELLS;
  // The torus needs room for the copies on every side.
  const margin = isTorus ? CELL : 0;
  const width = SIZE * CELL + 2 * margin;
  const lastMove = game.moves.findLast((move) => move !== "pass");
  const legal = new Set(game.legal);
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset cannot hold SVG shapes
    <svg
      className="board"
      viewBox={`${-margin} ${-margin} ${width} ${width}`}
      role="group"
      aria-label="Board"
    >
      {cells.map((cell) => (
        <BoardSquare
          key={`${cell.col},${cell.row}`}
          cell={cell}
          piece={pieceOn(game, cell.square)}
          controller={showControl ? controllerOf(game, cell.square) : null}
          value={showValues ? moveValue(game, cell.square) : null}
          isLastMove={cell.square === lastMove}
          isBlocked={game.status.kind === "human_turn" && !legal.has(cell.square)}
          onPlay={
            onPlay && legal.has(cell.square) && !cell.isCopy
              ? () => onPlay(cell.square)
              : undefined
          }
        />
      ))}
    </svg>
  );
}

function pieceOn(game: GameState, square: Square): Side | null {
  if (game.pieces.first.includes(square)) return "first";
  if (game.pieces.second.includes(square)) return "second";
  return null;
}

/** The side that alone can still place on a square, if there is one. */
function controllerOf(game: GameState, square: Square): Side | null {
  if (game.control.first.includes(square)) return "first";
  if (game.control.second.includes(square)) return "second";
  return null;
}

/** What a move is worth to the side that makes it. */
interface Value {
  /** How many points ahead that side ends up, or behind if negative. */
  lead: number;
  /** Whether no other move is better. */
  isBest: boolean;
}

/** What placing on a square is worth, if that is legal and known. */
function moveValue({ analysis, to_move }: GameState, square: Square): Value | null {
  if (analysis?.kind !== "solved") return null;
  const move = analysis.moves.find((move) => move.square === square);
  if (!move) return null;
  return {
    // Subtracting from 0 avoids a negative zero.
    lead: to_move === "first" ? move.margin : 0 - move.margin,
    isBest: move.margin === analysis.margin,
  };
}

/** A lead with its sign: `+1`, `0` or `−2`. */
function formatLead(lead: number): string {
  if (lead === 0) return "0";
  return lead > 0 ? `+${lead}` : `−${-lead}`;
}

interface SquareProps {
  cell: Cell;
  piece: Side | null;
  /** Whose color to show, or null for neither. */
  controller: Side | null;
  /** The value to show, or null for none. */
  value: Value | null;
  isLastMove: boolean;
  /** Whether the human to move may not place here. */
  isBlocked: boolean;
  /** Places a piece here, or undefined if that is not possible now. */
  onPlay: (() => void) | undefined;
}

function BoardSquare(props: SquareProps) {
  const { cell, piece, value, onPlay } = props;
  const shared = {
    className: squareClasses(props),
    transform: `translate(${cell.col * CELL} ${(SIZE - 1 - cell.row) * CELL})`,
    "aria-label": squareLabel(props),
  };
  const contents = (
    <>
      <rect x={2} y={2} width={CELL - 4} height={CELL - 4} rx={8} />
      <text x={10} y={25}>
        {cell.square}
      </text>
      {piece && <Piece side={piece} />}
      {value && (
        <text x={50} y={66} className={value.isBest ? "value best" : "value"}>
          {formatLead(value.lead)}
        </text>
      )}
    </>
  );
  if (!onPlay) {
    return (
      // biome-ignore lint/a11y/noInteractiveElementToNoninteractiveRole: <g> is not interactive
      <g
        {...shared}
        role="img"
        // Keeps the keyboard focus on a square that has just been played.
        tabIndex={cell.isCopy ? undefined : -1}
        aria-hidden={cell.isCopy}
      >
        {contents}
      </g>
    );
  }
  return (
    // biome-ignore lint/a11y/useSemanticElements: SVG has no button element
    <g
      {...shared}
      role="button"
      tabIndex={0}
      onClick={onPlay}
      onKeyDown={(event) => {
        if (event.key !== "Enter" && event.key !== " ") return;
        event.preventDefault();
        onPlay();
      }}
    >
      {contents}
    </g>
  );
}

function squareClasses(props: SquareProps): string {
  const { cell, piece, controller, isLastMove, isBlocked, onPlay } = props;
  const classes = ["square"];
  if (cell.isCopy) classes.push("copy");
  if (isLastMove) classes.push("last-move");
  if (isBlocked && !piece) classes.push("blocked");
  if (onPlay) classes.push("playable");
  if (controller) classes.push(`only-${controller}`);
  return classes.join(" ");
}

/** What a screen reader says for a square. */
function squareLabel(props: SquareProps): string {
  const { cell, piece, controller, value, isLastMove, onPlay } = props;
  const parts = [
    onPlay
      ? `Play ${cell.square}`
      : `${cell.square}: ${piece ? sideName(piece) : "empty"}`,
  ];
  if (controller) parts.push(`only ${sideName(controller)} can play`);
  if (value) parts.push(`worth ${formatLead(value.lead)}`);
  if (value?.isBest) parts.push("best");
  if (isLastMove) parts.push("last move");
  return parts.join(", ");
}

function Piece({ side }: { side: Side }) {
  if (side === "first") {
    return <path className="piece first" d="M32 34 L68 70 M68 34 L32 70" />;
  }
  return <circle className="piece second" cx={50} cy={52} r={20} />;
}
