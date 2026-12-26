import type { Side, Topology } from "./messages";

export const VARIANT_NAMES: Record<Topology, string> = {
  plane: "Connect 4",
  torus: "British Donuts",
};

/** The name of a side, as the terminal game also calls it. */
export function sideName(side: Side): string {
  return side === "first" ? "X" : "O";
}
