import { relative } from "node:path";
import { RuleTester } from "@typescript-eslint/rule-tester";
import { afterAll, describe, it } from "vitest";
import plugin from "../src/index.js";

RuleTester.afterAll = afterAll;
RuleTester.describe = describe;
RuleTester.it = it;

const parserOptions = { project: "./tsconfig.react.json", tsconfigRootDir: import.meta.dirname };
const filename = "component.tsx";
const settings = plugin.configs.react.settings as unknown as Record<string, unknown>;
const tester = new RuleTester({ languageOptions: { parserOptions }, settings });

const imports = `import * as React from "react";
import { createContext, memo, use, useCallback, useContext, useEffect, useMemo, useReducer, useRef, useState } from "react";
interface Todo { text: string; done: boolean; tags: string[]; due: Date }
let clicks = 0;
const click = () => { clicks++; };
`;
const path = relative("/", import.meta.dirname);

const impure = (code: string, name: string, kind: string, reason: string) => ({
  code: imports + code,
  filename,
  errors: [{ messageId: "notPure" as const, data: { name, kind, reason: `${reason} (${path}/component.tsx:6)` } }],
});

tester.run("pure-components", plugin.rules["pure-components"], {
  valid: [
    // Reads state, props and context.
    `const Theme = createContext("dark");
     export const App = ({ name }: { name: string }) => {
       const [count] = useState(0);
       const theme = useContext(Theme);
       return <p className={theme}>{name} {count}</p>;
     };`,
    // Event handlers and effects run later.
    `export const App = () => {
       const [count, setCount] = useState(0);
       const input = useRef<HTMLInputElement>(null);
       useEffect(() => { document.title = String(count); });
       const save = useCallback(() => { console.log(input.current); }, []);
       const add = () => { click(); setCount((old) => old + 1); };
       return <button onClick={() => { console.log(1); save(); }} onBlur={add}><input ref={input} /></button>;
     };`,
    // Changes what it created itself.
    `export const App = ({ names }: { names: string[] }) => {
       const list = [];
       for (const name of names) list.push(<li key={name}>{name}</li>);
       return <ul>{list}{[...names].sort().join()}</ul>;
     };`,
    `export const App = () => <p>{typeof window === "undefined" ? "server" : "browser"}</p>;`,
    // Neither a component nor a hook.
    `export const log = () => { console.log(1); return <p />; };`,
    `export const Log = () => { console.log(1); };`,
    // Cannot be traced, and that is not reported by default.
    // A hook that is not part of the project.
    `declare const useQuery: () => number; export const App = () => <p>{useQuery()}</p>;`,
    `declare const useInterval: (callback: () => void) => void; export const App = () => { useInterval(() => click()); return <p />; };`,
  ].map((code) => ({ code: imports + code, filename })),

  invalid: [
    impure(`export const App = () => <p>{Math.random()}</p>;`, "App", "component", "calls `Math.random`"),
    impure(`export function App() { console.log(1); return <p />; }`, "App", "component", "calls `console.log`"),
    impure(`export const App = memo(() => <p>{Date.now()}</p>);`, "App", "component", "calls `Date.now`"),
    impure(`export const App = ({ json }: { json: string }) => <p>{String(JSON.parse(json))}</p>;`, "App", "component", "calls `JSON.parse`, which can throw"),
    impure(`export const App = () => <p>{clicks}</p>;`, "App", "component", "reads `clicks`, which can change"),
    impure(`export const App = () => <p>{window.innerWidth}</p>;`, "App", "component", "reads `window.innerWidth`, which can change"),
    impure(`export const App = () => { const box = useRef(0); return <p>{box.current}</p>; };`, "App", "component", "reads `box.current`, which can change"),
    impure(`export const App = () => { const box = useRef(0); box.current = 1; return <p />; };`, "App", "component", "assigns to `box.current`"),
    impure(`export const App = () => { useMemo(() => console.log(1), []); return <p />; };`, "App", "component", "calls `console.log`"),
    impure(`export const useRandom = () => Math.random();`, "useRandom", "hook", "calls `Math.random`"),
    impure(`export const App = () => { const go = () => { document.title = "a"; }; go(); return <p />; };`, "App", "component", "calls `go`, which assigns to `document.title`"),
    {
      ...impure(
        `declare const translate: (key: string) => string; export const App = () => <p>{translate("a")}</p>;`,
        "App",
        "component",
        "uses a function that cannot be traced: `translate`",
      ),
    },
  ],
});

const [, options] = plugin.configs.react.rules["pure-program/pure-arguments"];
const component = (code: string): string => `${imports}
export const App = () => {
  const [todos, setTodos] = useState<Todo[]>([]);
  ${code}
  return <p />;
};`;
const changesState = (code: string, callee: string, reason: string, line = 9) => ({
  code: component(code),
  filename,
  options: [options] as never,
  errors: [{ messageId: "impure" as const, data: { callee, reason: `${reason} (${path}/component.tsx:${line})` } }],
});

// A pure function cannot change what it did not create, and that includes state.
tester.run("pure-arguments with the config for React", plugin.rules["pure-arguments"], {
  valid: [
    `useMemo(() => todos.toSorted(), [todos]);`,
    `useMemo(() => { const copy = [...todos]; copy.reverse(); return copy; }, [todos]);`,
    `const add = (todo: Todo) => setTodos((old) => [...old, todo]);`,
    `useReducer((old: Todo[], todo: Todo) => [...old, todo], []);`,
    `const [first] = useState(() => todos.map(({ text }) => text).sort());`,
    // Event handlers and effects may be impure.
    `const add = (todo: Todo) => { todos.push(todo); }; useEffect(() => { document.title = "a"; });`,
  ].map((code) => ({ code: component(code), filename, options: [options] as never })),

  invalid: [
    changesState(`useMemo(() => todos.sort(), [todos]);`, "useMemo", "calls `todos.sort`"),
    changesState(`useMemo(() => { todos[0]!.done = true; }, [todos]);`, "useMemo", "assigns to `todos[0]!.done`"),
    changesState(`useState(() => todos.pop());`, "useState", "calls `todos.pop`"),
    changesState(`const add = (todo: Todo) => setTodos((old) => { old.push(todo); return old; });`, "setTodos", "calls `old.push`"),
    changesState(`const done = () => setTodos((old) => { for (const todo of old) todo.done = true; return old; });`, "setTodos", "assigns to `todo.done`"),
    changesState(`useReducer((old: Todo[], todo: Todo) => { old.push(todo); return old; }, []);`, "useReducer", "calls `old.push`"),
    changesState(`const add = (list: Todo[], todo: Todo) => { list.push(todo); return list; };\n  useReducer(add, []);`, "useReducer", "calls `list.push`"),
    changesState(`const sort = (list: Todo[]) => list.sort();\n  useMemo(() => sort(todos), [todos]);`, "useMemo", "calls `sort` → `list.sort`"),
  ],
});
