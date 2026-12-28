import type { PlayedMove } from "./messages";
import { sideName } from "./names";
import { describeEvaluation } from "./values";

/** The moves so far, one turn of each side per row. */
export function MoveList({
  moves,
  showEvaluations,
}: {
  moves: PlayedMove[];
  /** Whether to show next to each move what its engine thought. */
  showEvaluations: boolean;
}) {
  const rows: PlayedMove[][] = [];
  // The sides alternate, starting with the first.
  for (let i = 0; i < moves.length; i += 2) rows.push(moves.slice(i, i + 2));
  return (
    <table className={showEvaluations ? "moves with-evaluations" : "moves"}>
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
            <td>{first && <Move move={first} showEvaluation={showEvaluations} />}</td>
            <td>{second && <Move move={second} showEvaluation={showEvaluations} />}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** The column of a move, and what its engine thought, if that is to be shown. */
function Move({ move, showEvaluation }: { move: PlayedMove; showEvaluation: boolean }) {
  const { column, evaluation } = move;
  if (!showEvaluation || !evaluation) return column;
  const { short, words } = describeEvaluation(evaluation);
  const result = evaluation.kind === "certain" ? ` ${evaluation.result}` : "";
  return (
    <>
      {column}{" "}
      <span className={`evaluation${result}`} title={words}>
        <span aria-hidden="true">{short}</span>
        <span className="for-screen-readers">{words}</span>
      </span>
    </>
  );
}
