import type { Engine, Side } from "./messages";

/** The name of a side on the page, which is the color of its pieces. */
export function sideName(side: Side): string {
  return side === "first" ? "Red" : "Yellow";
}

/** What the page calls an engine: its own name, or `net-300` for a net with 300 playouts. */
export function engineName(engine: Engine): string {
  return "engine" in engine ? engine.engine : `net-${engine.net.playouts}`;
}
