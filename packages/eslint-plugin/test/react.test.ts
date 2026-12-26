import { relative } from "node:path";
import { RuleTester } from "@typescript-eslint/rule-tester";
import { afterAll, describe, it } from "vitest";
import { browser } from "@pure-program/presets";
import plugin from "../src/index.js";

RuleTester.afterAll = afterAll;
RuleTester.describe = describe;
RuleTester.it = it;

const parserOptions = { project: "./tsconfig.react.json", tsconfigRootDir: import.meta.dirname };
const filename = "component.tsx";
/** Only the command tells what is changed. */
const isChecker = process.env["CHECKER"] !== undefined;
const { effects, ...react } = plugin.configs.react.settings["pure-program"];
const settings: Record<string, unknown> = { "pure-program": { ...react, effects: { ...effects, platform: browser } } };
const tester = new RuleTester({ languageOptions: { parserOptions }, settings });

const imports = `import * as React from "react";
import { createContext, memo, use, useCallback, useContext, useEffect, useMemo, useReducer, useRef, useState } from "react";
interface Todo { text: string; done: boolean; tags: string[]; due: Date }
let clicks = 0;
const click = () => { clicks++; };
`;
const path = relative("/", import.meta.dirname).replaceAll("\\", "/");

const [, inReact] = plugin.configs.react.rules["pure-program/allowed-effects"];
const options = [inReact] as never;

const impure = (code: string, name: string, ...reasons: string[]) => ({
  code: imports + code,
  filename,
  options,
  errors: reasons.map((reason) => ({ messageId: "notAllowed" as const, data: { name: `\`${name}\``, reason: `${reason} (${path}/component.tsx:6)`, message: inReact.message } })),
});

tester.run("allowed-effects with the config for React", plugin.rules["allowed-effects"], {
  valid: [
    // Reads state, props and context.
    `const Theme = createContext("dark");
     export const App = ({ name }: { name: string }) => {
       const [count] = useState(0);
       const theme = useContext(Theme);
       return <p className={theme}>{name} {count}</p>;
     };`,
    `const Theme = createContext("dark"); const Title = memo(() => <b>1</b>);
     export const App = () => <Theme.Provider value="light"><Theme.Consumer>{(theme) => theme}</Theme.Consumer><Title /></Theme.Provider>;`,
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
    // A hook that is not part of the project.
    `declare const useQuery: () => number; export const App = () => <p>{useQuery()}</p>;`,
    // What `useCallback` returns does what it got.
    `export const App = () => { const double = useCallback((n: number) => n * 2, []); return <p>{double(2)}</p>; };`,
    `declare const useInterval: (callback: () => void) => void; export const App = () => { useInterval(() => click()); return <p />; };`,
  ].map((code) => ({ code: imports + code, filename, options })),

  invalid: [
    // The name is what counts, not what it returns.
    impure(`export const Log = () => { console.log(1); };`, "Log", "calls `console.log`"),
    impure(`export const Name = (): string => String(Math.random());`, "Name", "calls `Math.random`"),
    impure(`const icon = <i />; export const Icon = () => { console.log(1); return icon; };`, "Icon", "calls `console.log`"),
    impure(`export default memo(function Icon() { console.log(1); return null; });`, "Icon", "calls `console.log`"),
    impure(`export const App = memo(React.forwardRef<HTMLElement>(() => { console.log(1); return null; })) as React.FC;`, "App", "calls `console.log`"),
    impure(`declare const observer: <T>(f: T) => T; export const App = memo(React.forwardRef<HTMLElement>(observer((() => { console.log(1); return null; })!))) as React.FC;`, "App", "calls `console.log`"),
    impure(`export const App = (() => { console.log(1); return null; }) satisfies React.FC;`, "App", "calls `console.log`"),
    impure(`export const App = () => { const log = useCallback(() => { console.log(1); }, []); log(); return <p />; };`, "App", "calls `console.log`"),
    impure(`export const App = () => { const [, set] = useState(0); set(1); return <p />; };`, "App", "uses a function that cannot be traced: `set`"),
    // Every effect is reported, once.
    impure(`export const App = () => { console.log(1); console.log(2); return Math.random(); };`, "App", "calls `console.log`", "calls `Math.random`"),
    impure(`export const App = () => <p>{Math.random()}</p>;`, "App", "calls `Math.random`"),
    impure(`export function App() { console.log(1); return <p />; }`, "App", "calls `console.log`"),
    impure(`export const App = memo(() => <p>{Date.now()}</p>);`, "App", "calls `Date.now`"),
    impure(`export const App = ({ json }: { json: string }) => <p>{String(JSON.parse(json))}</p>;`, "App", "calls `JSON.parse`, which can throw"),
    impure(`export const App = () => <p>{clicks}</p>;`, "App", "reads `clicks`, which can change"),
    impure(`export const App = () => <p>{window.innerWidth}</p>;`, "App", "reads `window.innerWidth`, which can change"),
    impure(`export const App = () => { const box = useRef(0); return <p>{box.current}</p>; };`, "App", "reads `box.current`, which can change"),
    impure(`export const App = () => { const box = useRef(0); box.current = 1; return <p />; };`, "App", "assigns to `box.current`"),
    {
      code: `${imports}export const App = () => { useMemo(() => console.log(1), []); return <p />; };`,
      filename,
      options,
      errors: [{ messageId: "notAllowed" }, { messageId: "impure" }],
    },
    impure(`export const useRandom = () => Math.random();`, "useRandom", "calls `Math.random`"),
    impure(`export const App = () => { const go = () => { document.title = "a"; }; go(); return <p />; };`, "App", "calls `go`, which assigns to `document.title`"),
    {
      ...impure(
        `declare const translate: (key: string) => string; export const App = () => <p>{translate("a")}</p>;`,
        "App",
        "uses a function that cannot be traced: `translate`",
      ),
    },
  ],
});

const component = (code: string): string => `${imports}
export const App = () => {
  const [todos, setTodos] = useState<Todo[]>([]);
  ${code}
  return <p />;
};`;
const changesState = (code: string, callee: string, reason: string, line = 9) => ({
  code: component(code),
  filename,
  errors: [{ messageId: "impure" as const, data: { callee, needed: "a pure function", reason: `${reason} (${path}/component.tsx:${line})` } }],
});

// A pure function cannot change what it did not create, and that includes state.
tester.run("callbacks with the config for React", plugin.rules["allowed-effects"], {
  valid: [
    `useMemo(() => todos.toSorted(), [todos]);`,
    `useMemo(() => { const copy = [...todos]; copy.reverse(); return copy; }, [todos]);`,
    `const add = (todo: Todo) => setTodos((old) => [...old, todo]);`,
    `useReducer((old: Todo[], todo: Todo) => [...old, todo], []);`,
    `const [first] = useState(() => todos.map(({ text }) => text).sort());`,
    // Event handlers and effects may be impure.
    `const add = (todo: Todo) => { todos.push(todo); }; useEffect(() => { document.title = "a"; });`,
  ].map((code) => ({ code: component(code), filename })),

  invalid: [
    changesState(`useMemo(() => todos.sort(), [todos]);`, "useMemo", "calls `todos.sort`"),
    changesState(`useMemo(() => { todos[0]!.done = true; }, [todos]);`, "useMemo", "assigns to `todos[0]!.done`"),
    changesState(`useState(() => todos.pop());`, "useState", "calls `todos.pop`"),
    changesState(`const add = (todo: Todo) => setTodos((old) => { old.push(todo); return old; });`, "setTodos", "calls `old.push`"),
    changesState(`const done = () => setTodos((old) => { for (const todo of old) todo.done = true; return old; });`, "setTodos", "assigns to `todo.done`"),
    changesState(`useReducer((old: Todo[], todo: Todo) => { old.push(todo); return old; }, []);`, "useReducer", "calls `old.push`"),
    changesState(`const add = (list: Todo[], todo: Todo) => { list.push(todo); return list; };\n  useReducer(add, []);`, "useReducer", "calls `list.push`"),
    changesState(`const sort = (list: Todo[]) => list.sort();\n  useMemo(() => sort(todos), [todos]);`, "useMemo", isChecker ? "calls `sort`, which changes `todos`" : "calls `sort` → `list.sort`", isChecker ? 10 : 9),
  ],
});
