import type { Side } from "./messages";

/** The name of a side on the page, which is the color of its pieces. */
export function sideName(side: Side): string {
  return side === "first" ? "Red" : "Yellow";
}
