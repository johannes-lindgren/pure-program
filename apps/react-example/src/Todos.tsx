import { useEffect, useMemo, useReducer, useState } from "react";
import { parseTodos, reducer, sortTodos } from "./todoList.js";

/** Everything here is fine: the rule reports nothing. */
export const Todos = () => {
  const [todos, dispatch] = useReducer(reducer, "Buy milk, Walk the dog", parseTodos);
  const [text, setText] = useState("");
  const [added, setAdded] = useState(0);
  const sorted = useMemo(() => sortTodos(todos), [todos]);

  // Effects and event handlers may have side effects.
  useEffect(() => {
    document.title = `${todos.length} todos`;
  }, [todos]);

  const add = () => {
    console.log("Adding", text);
    dispatch({ type: "add", text });
    setAdded((count) => count + 1);
    setText("");
  };

  return (
    <section>
      <h1>Todos</h1>
      <input aria-label="New todo" value={text} onChange={(event) => setText(event.target.value)} />
      <button disabled={text === ""} onClick={add}>
        Add
      </button>
      <ul>
        {sorted.map(({ id, text, done }) => (
          <li key={id}>
            <label>
              <input type="checkbox" checked={done} onChange={() => dispatch({ type: "toggle", id })} />
              {text}
            </label>
          </li>
        ))}
      </ul>
      <p>Added: {added}</p>
    </section>
  );
};
