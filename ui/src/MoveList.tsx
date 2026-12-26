import type { Move } from "./messages";
import { sideName } from "./names";

/** The moves so far, one turn of each side per row. */
export function MoveList({ moves }: { moves: Move[] }) {
  const rows: Move[][] = [];
  // Passes are moves too, so the sides strictly alternate.
  for (let i = 0; i < moves.length; i += 2) rows.push(moves.slice(i, i + 2));
  return (
    <table className="moves">
      <thead>
        <tr>
          <th scope="col">Turn</th>
          <th scope="col">{sideName("first")}</th>
          <th scope="col">{sideName("second")}</th>
        </tr>
      </thead>
      <tbody>
        {rows.map(([first, second], index) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: a row's number is its identity
          <tr key={index}>
            <th scope="row">{index + 1}</th>
            <td>{first}</td>
            <td>{second}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
