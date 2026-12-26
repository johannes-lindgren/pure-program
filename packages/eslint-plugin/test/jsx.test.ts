/** JSX stands for a call of a function that the settings name, so what that function allows goes for what is rendered. */
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import parser from "@typescript-eslint/parser";
import { ESLint, type Linter } from "eslint";
import { afterAll, describe, expect, test } from "vitest";
import { browser } from "@pure-program/presets";
import plugin from "../src/index.js";

const directory = mkdtempSync(join(import.meta.dirname, "tmp-"));
afterAll(() => rmSync(directory, { recursive: true }));

const write = (files: Record<string, string>): void => {
  for (const [path, content] of Object.entries(files)) {
    mkdirSync(dirname(join(directory, path)), { recursive: true });
    writeFileSync(join(directory, path), content);
  }
};

const compilerOptions = { module: "ESNext", moduleResolution: "Bundler", target: "ES2024", lib: ["ES2024", "DOM"], strict: true, skipLibCheck: true, types: [], jsx: "react-jsx" };
write({
  "tsconfig.json": JSON.stringify({ compilerOptions, include: ["*.tsx"] }),
  "ui.tsx": `export const Good = () => <i />; export const Bad = () => { console.log("bad"); return <i />; }; export default Bad;`,
  "good.tsx": `import { Component } from "react"; export default class Page extends Component { override render() { return <i />; } }`,
  "node_modules/kit/package.json": JSON.stringify({ name: "kit", version: "1.0.0", types: "index.d.ts" }),
  "node_modules/kit/index.d.ts": `import type { FC } from "react"; export declare const Button: FC; export declare const Menu: { Item: FC };`,
  // Another library with JSX, that runs a component at once.
  "node_modules/eager/package.json": JSON.stringify({ name: "eager", version: "1.0.0", exports: { "./jsx-runtime": { types: "./index.d.ts" } } }),
  "node_modules/eager/index.d.ts": `export declare function jsx(type: unknown, props: unknown): object; export declare namespace JSX { type Element = object; interface IntrinsicElements { p: { title?: unknown } } }`,
});

const react = plugin.configs.react.settings["pure-program"];

/** What is wrong with a module, without the place. */
const lint = async (code: string, settings: { effects?: object } = react, rules: object = { "pure-program/allowed-effects": "error" }): Promise<string[]> => {
  write({ "main.tsx": code });
  const eslint = new ESLint({
    cwd: directory,
    overrideConfigFile: true,
    overrideConfig: {
      files: ["**/*.tsx"],
      languageOptions: { parser, parserOptions: { project: "./tsconfig.json", tsconfigRootDir: directory } },
      plugins: { "pure-program": plugin },
      rules,
      settings: { "pure-program": { ...settings, effects: { platform: browser, ...settings.effects } } },
    } as unknown as Linter.Config,
  });
  const [result] = await eslint.lintFiles("main.tsx");
  return result!.messages.map(({ message }) => message.replaceAll(/ \([\w.]+:\d+\)/g, ""));
};

const NEEDS = "needs a function with no other effects than `react:hook`, `readsReactive`, but";
const inJsx = (name: string, reason: string): string => `\`${name}\` is used in JSX here, which ${NEEDS} it ${reason}.`;
const untraced = (name: string): string => inJsx(name, `uses a function that cannot be traced: \`${name}\``);

const imports = `import * as React from "react";
import { Component, createContext, createElement, forwardRef, Fragment, lazy, memo, PureComponent, StrictMode, Suspense, useState, type ComponentType, type ElementType, type FC, type ReactNode } from "react";
import * as ui from "./ui";
import { Button, Menu } from "kit";
const Log = () => { console.log(1); return null; };
const Fine = ({ n = 0 }: { n?: number }) => { const [count] = useState(n); return <p onClick={() => console.log(count)}>{count}</p>; };
`;

describe("with the config for React", () => {
  test.each([
    ["a component that uses hooks", `export const a = <Fine n={1} />;`],
    ["with tags around something", `export const a = <Fragment><Fine /></Fragment>;`],
    ["`memo` and `forwardRef`", `const A = memo(forwardRef(() => <i />)); export const a = <A />;`],
    ["text as a tag", `const Tag = Math.PI > 3 ? "h1" : "h2"; export const a = <Tag />; export const App = ({ level: Tag }: { level: "h1" | "h2" }) => <Tag />;`],
    ["a component or text", `const Tag = Math.PI > 3 ? Fine : "h2"; export const a = <Tag />;`],
    ["tags of HTML", `export const a = <><div /><svg><font-face /></svg></>;`],
    ["a member of a module", `export const a = <ui.Good />;`],
    ["what React has", `export const a = <StrictMode><Suspense fallback={<i />}><React.Fragment /></Suspense></StrictMode>;`],
    ["context", `const Theme = createContext("a"); export const a = <Theme.Provider value="b"><Theme value="c" /><Theme.Consumer>{(theme) => theme}</Theme.Consumer></Theme.Provider>;`],
    ["one that renders itself", `const Tree: FC<{ n: number }> = ({ n }) => (n > 0 ? <Tree n={n - 1} /> : null); export const a = <Tree n={3} />;`],
    ["one with a type parameter", `const List = <T,>({ items }: { items: T[] }) => <p>{items.length}</p>; export const a = <List<number> items={[1]} />;`],
    ["`lazy`", `const A = lazy(() => import("./good")); const B = lazy(() => import("./ui").then((module) => ({ default: module.Good }))); const C = lazy(async () => { const module = await import("./ui"); return { default: module.Good }; }); export const a = [<A />, <B />, <C />];`],
    ["a call of `createElement`", `export const a = [createElement(Fine), createElement("div")];`],
    ["a parameter with a tag", `export const withBorder = (/** @effects react:hook */ Inner: ComponentType) => () => <Inner />;`],
  ])("accepts %s", async (_, code) => {
    expect(await lint(imports + code)).toEqual([]);
  });

  test.each([
    ["a component", `export const a = <Log />;`, inJsx("Log", "calls `console.log`")],
    ["one with an end tag", `export const a = <Log></Log>;`, inJsx("Log", "calls `console.log`")],
    ["one with another name", `const { log: Other } = { log: Log }; const name = Log; const Same = name; export const a = <Same />;`, inJsx("Same", "calls `console.log`")],
    ["one in another file", `export const a = <ui.Bad />;`, inJsx("ui.Bad", "calls `console.log`")],
    ["one in an object", `const all = { Log }; export const a = <all.Log />;`, inJsx("all.Log", "calls `console.log`")],
    ["one of two", `const Tag = Math.PI > 3 ? Fine : Log; export const a = <Tag />;`, inJsx("Tag", "calls `Log` → `console.log`")],
    ["one next to text", `const Tag = Math.PI > 3 ? "p" : Log; export const a = <Tag />;`, inJsx("Tag", "calls `console.log`")],
    ["`memo`", `const A = memo(Log); export const a = <A />;`, inJsx("A", "calls `Log` → `console.log`")],
    ["`memo` around `forwardRef`", `const A = memo(forwardRef(() => { console.log(1); return null; })); export const a = <A />;`, inJsx("A", "calls `A` → `console.log`")],
    ["`createElement`", `export const a = createElement(Log);`, `\`createElement\` ${NEEDS} this calls \`console.log\`.`],
    ["what cannot be followed", `declare const Other: FC; export const a = <Other />;`, inJsx("Other", "is not known to be free of side effects")],
    ["any value", `declare const Other: any; export const a = <Other />;`, untraced("Other")],
    ["a variable that changes", `let Other: FC = () => null; Other = Log; export const a = <Other />;`, untraced("Other")],
    ["one from props", `export const Card = ({ as: Tag }: { as: ElementType }) => <Tag />;`, untraced("Tag")],
    ["one from props, with text as default", `export const Card = ({ as: Tag = "div" }: { as?: ElementType }) => <Tag />;`, untraced("Tag")],
    ["a member of props", `export const Card = (props: { as: ElementType }) => <props.as />;`, untraced("props.as")],
    ["a parameter without a tag", `export const withBorder = (Inner: ComponentType) => () => <Inner />;`, untraced("Inner")],
  ])("reports %s", async (_, code, message) => {
    expect(await lint(imports + code)).toEqual([message]);
  });

  test("a component of a package needs an entry in the settings", async () => {
    const code = `${imports}export const a = [<Button />, <Menu.Item />];`;
    expect(await lint(code)).toEqual(["No effects are known for `kit`. Run `pure-program generate kit`. The code here calls `Button`."]);
    const withKit = (functions: object) => ({ ...react, effects: { packages: { ...react.effects.packages, kit: { functions } } } });
    expect(await lint(code, withKit({ "*": { effects: [] } }))).toEqual([]);
    expect(await lint(code, withKit({ Button: { effects: ["react:hook"] }, "Menu.Item": { effects: ["log"] } }))).toEqual([expect.stringContaining("`Menu.Item` is used in JSX")]);
  });

  test("what comes from `lazy` is checked where that is called", async () => {
    const reported = `\`lazy\` ${NEEDS} this calls \`console.log\`.`;
    expect(await lint(`${imports}const A = lazy(() => import("./ui")); export const a = <A />;`)).toEqual([reported]);
    expect(await lint(`${imports}const A = lazy(() => import("./ui").then((module) => ({ default: module.Bad }))); export const a = <A />;`)).toEqual([reported]);
    expect(await lint(`${imports}const A = lazy(async () => { const module = await import("./ui"); return { default: module.Bad }; }); export const a = <A />;`)).toEqual([reported]);
    expect(await lint(`${imports}const load = async (): Promise<{ default: FC }> => JSON.parse("1"); const A = lazy(load); export const a = <A />;`)).toEqual([expect.stringContaining("cannot be determined")]);
    expect(await lint(`${imports}declare const load: () => Promise<{ default: FC }>; const A = lazy(load); export const a = <A />;`)).toEqual([expect.stringContaining("cannot be determined")]);
  });

  test("a tag on a parameter is checked for its callers", async () => {
    const code = `const withBorder = (/** @effects react:hook */ Inner: ComponentType) => () => <Inner />; class A extends Component { override render() { console.log(1); return null; } } export const a = [withBorder(Fine), withBorder(Log), withBorder(A)];`;
    expect(await lint(imports + code, react, { "pure-program/require-pure": "error" })).toHaveLength(2);
  });

  test("the settings can allow more", async () => {
    const settings = { ...react, effects: { packages: { ...react.effects.packages, "react/jsx-runtime": { functions: { jsx: { params: { 0: { effects: ["react:hook", "readsReactive", "log"] } } } } } } } };
    expect(await lint(`${imports}export const a = <Log />;`, settings)).toEqual([]);
    expect(await lint(`${imports}const Random = () => Math.random(); export const a = <Random />;`, settings)).toHaveLength(1);
  });

  test("a component does not need a capital letter or a name", async () => {
    expect(await lint(`${imports}const all = { button: () => { console.log(1); return null; } }; export const a = [<all.button />, createElement(() => { console.log(1); return null; })];`)).toHaveLength(2);
  });

  test("a component is only reported where it is rendered", async () => {
    expect(await lint(`${imports}export { Log };`)).toEqual([]);
    expect(await lint(`${imports}export const a = [<Log />, <Log />];`)).toHaveLength(2);
  });
});

describe("classes with the config for React", () => {
  const rendered = (members: string, base = "Component<{ n?: number }>"): string => `${imports}class A extends ${base} { ${members} } export const a = <A />;`;

  test.each([
    ["state, props and methods that run later", `override state = { count: 1 }; go = () => { this.setState({ count: 2 }); }; override componentDidMount() { console.log(1); } override render() { return <p onClick={this.go}>{this.props.n}{this.state.count}</p>; }`],
    ["a constructor", `x: number; constructor(props: object) { super(props); this.x = 1; } override render() { return this.x; }`],
    ["`render` in a variable", `override render = () => <i />;`],
    ["an error boundary", `static getDerivedStateFromError() { return { failed: true }; } override state = { failed: false }; override componentDidCatch(error: unknown) { console.error(error); } override render() { return this.state.failed ? null : <i />; }`],
  ])("accepts %s", async (_, members) => {
    expect(await lint(rendered(members))).toEqual([]);
    expect(await lint(rendered(members, "React.PureComponent<{ n?: number }>"))).toEqual([]);
    expect(await lint(rendered(members).replace("<A />", "createElement(A)"))).toEqual([]);
  });

  test.each([
    ["`render`", `override render() { console.log(1); return null; }`, "calls `console.log`"],
    ["`render` in a variable", `override render = () => { console.log(1); return null; };`, "calls `console.log`"],
    ["a method that `render` calls", `log() { console.log(1); } override render() { this.log(); return null; }`, "calls `this.log` → `console.log`"],
    ["a change in `render`", `count = 0; override render() { this.count++; return null; }`, "assigns to `this.count`"],
    ["the constructor", `constructor(props: object) { super(props); console.log(1); } override render() { return null; }`, "calls `A` → `console.log`"],
    ["a field", `id = Math.random(); override render() { return null; }`, "calls `Math.random`"],
  ])("reports %s", async (_, members, reason) => {
    expect(await lint(rendered(members))).toEqual([inJsx("A", reason)]);
  });

  test("another method can have a rule of its own", async () => {
    expect(await lint(rendered(`override shouldComponentUpdate() { return Math.random() > 0.5; } override render() { return null; }`))).toEqual(["`A` is used in JSX here, which needs a pure function, but it calls `Math.random`."]);
  });

  test.each([
    ["is inherited", `class Base extends Component { override render() { console.log(1); return null as ReactNode; } } class A extends Base {}`],
    ["is replaced", `class A extends Component { override render() { return null as ReactNode; } } A.prototype.render = () => { console.log(1); return null; };`],
    ["is replaced in the constructor", `class A extends Component { constructor() { super({}); this.render = () => { console.log(1); return null; }; } override render() { return null as ReactNode; } }`],
    ["has a type that hides it", `class B extends Component { override render() { console.log(1); return null; } } const A: ComponentType = B;`],
    ["comes from a function", `class B extends Component { constructor(props: object) { super(props); } override render() { console.log(1); return null; } } const pick = (): ComponentType => B; const A = pick();`],
    ["is in `memo`", `class B extends PureComponent { override render() { console.log(1); return null; } } const A = memo(B);`],
    ["is in an expression", `const A = class extends Component { override render() { console.log(1); return null; } };`],
    ["extends something unknown", `declare const Base: typeof Component; class A extends Base { override render() { return null; } }`],
  ])("reports a class of which `render` %s", async (_, code) => {
    expect(await lint(`${imports}${code} export const a = <A />;`)).not.toEqual([]);
  });
});

describe("the settings", () => {
  const code = `/** @jsxImportSource eager */ const Log = () => { console.log(1); return {}; }; const Run = () => ({}); export const f = () => <Run />; export const g = () => <Log />; export const h = () => <p title={() => { console.log(1); }} />;`;
  const every = (...allow: string[]) => ({ "pure-program/allowed-effects": ["error", { selector: "ExportNamedDeclaration > VariableDeclaration > VariableDeclarator > ArrowFunctionExpression", allow }] });
  const eager = (jsx: object) => ({ jsx: "eager/jsx-runtime", effects: { packages: { "eager/jsx-runtime": { functions: { jsx } } } } });

  test("without `jsx`, nothing is known about JSX", async () => {
    expect(await lint(code, {}, every())).toEqual([]);
    expect(await lint(`${imports}export const a = <Log />;`, { ...react, jsx: undefined, effects: react.effects })).toEqual([]);
  });

  test("what the function does is what JSX does", async () => {
    expect(await lint(code, eager({ effects: [], params: { "*": { runs: "later" } } }), every())).toEqual([]);
    expect(await lint(code, eager({ effects: ["eager:create"], params: { "*": { runs: "later" } } }), every())).toHaveLength(3);
    expect(await lint(code, eager({ effects: ["eager:create"], params: { "*": { runs: "later" } } }), every("eager:create"))).toEqual([]);
  });

  test("a component that runs at once is a part of what is around it", async () => {
    expect(await lint(code, eager({ effects: [], params: { 0: { runs: "now" }, 1: { runs: "later" } } }), every())).toEqual([expect.stringMatching(/^`g` calls `Log` → `console\.log`/)]);
    expect(await lint(code, eager({ effects: [], params: { 0: { runs: "later" }, 1: { runs: "now" } } }), every())).toEqual([expect.stringMatching(/^`h` /)]);
  });

  test("without an entry, it is unknown", async () => {
    expect(await lint(code, { jsx: "eager/jsx-runtime" }, every())).toHaveLength(3);
  });

  test("a mistake is an error", async () => {
    await expect(lint(code, { jsx: true })).rejects.toThrow(".jsx must be the import path of a module");
    await expect(lint(code, eager({ effects: [], params: { 1: { runs: "later", inside: { onClick: { runs: "later", effects: [] } } } } }))).rejects.toThrow("only checked for what is rendered");
  });
});
