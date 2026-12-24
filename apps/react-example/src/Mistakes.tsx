import * as React from "react";
import { useMemo, useReducer, useState } from "react";

let renders = 0;

const withTimestamp = (text: string): string => `${text} at ${new Date().toLocaleTimeString()}`;

const countingReducer = (state: number, step: number): number => {
  renders++; // In strict mode, React runs reducers twice, so this counts too much.
  return state + step;
};

/** The rule reports each of these. */
export const Mistakes = () => {
  const [names, setNames] = useState(["Bo", "Al"]);

  // Sorts the state itself, not a copy.
  const sorted = useMemo(() => names.sort(), [names]);
  // The side effect is one call down, and `useMemo` is reached in another way.
  const label = React.useMemo(() => withTimestamp("Rendered"), []);
  const [id] = useState(() => Math.random());
  const [total, addToTotal] = useReducer(countingReducer, 0);

  const addName = () => {
    // Changes the old state, so React does not see a difference.
    setNames((old) => {
      old.push("Cy");
      return old;
    });
  };

  return (
    <section>
      <h1>Mistakes</h1>
      <p>
        {label}: {sorted.join(", ")} ({id})
      </p>
      <button onClick={addName}>Add Cy</button>
      <button onClick={() => addToTotal(1)}>
        Total {total}, counted {renders}
      </button>
    </section>
  );
};
