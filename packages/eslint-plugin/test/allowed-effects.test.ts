import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import parser from "@typescript-eslint/parser";
import { ESLint, type Linter } from "eslint";
import { afterAll, describe, expect, test } from "vitest";
import { browser } from "@pure-program/presets";
import plugin from "../src/index.js";
import { escapes, mutates, param, thisObject } from "@pure-program/analysis";

const directory = mkdtempSync(join(import.meta.dirname, "tmp-"));
afterAll(() => rmSync(directory, { recursive: true }));

const write = (files: Record<string, string>): void => {
  for (const [path, content] of Object.entries(files)) {
    mkdirSync(dirname(join(directory, path)), { recursive: true });
    writeFileSync(join(directory, path), content);
  }
};

write({
  "tsconfig.json": JSON.stringify({ compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2024", lib: ["ES2024", "DOM"], strict: true, types: [] }, include: ["*.ts"] }),
  "node_modules/hooks/package.json": JSON.stringify({ name: "hooks", version: "1.0.0", types: "index.d.ts" }),
  "node_modules/hooks/index.d.ts": `export declare function useState<T>(initial: T | (() => T)): T; export declare const track: () => void;`,
  // Functions of the project with names that something else has too.
  "own.ts": `export const useState = <T>(value: T): T => { document.title = "own"; return value; }; export const fetch = (): number => { document.title = "own"; return 1; };`,
});

const effects = {
  hooks: { import: { effects: [] }, functions: { useState: { effects: ["react:hook"] }, track: { effects: ["app:track"] } } },
};

type Rules = Record<string, unknown>;
const allowed = (...options: object[]): Rules => ({ "pure-program/allowed-effects": ["error", ...options] });
const every = (...allow: string[]): Rules => allowed({ selector: ":function", allow });

/** What is wrong with a module, without the place. */
const lint = async (code: string, rules: Rules, settings: object = {}): Promise<string[]> => {
  write({ "main.ts": code });
  const eslint = new ESLint({
    cwd: directory,
    overrideConfigFile: true,
    overrideConfig: {
      files: ["**/*.ts"],
      languageOptions: { parser, parserOptions: { project: "./tsconfig.json", tsconfigRootDir: directory } },
      plugins: { "pure-program": plugin },
      rules,
      settings: { "pure-program": { environment: browser, effects, ...settings } },
    } as unknown as Linter.Config,
  });
  const [result] = await eslint.lintFiles("main.ts");
  return result!.messages.map(({ message }) => message.replaceAll(/ \([\w.]+:\d+\)/g, ""));
};

const pureModules = { "pure-program/pure-modules": "error" };
const requirePure = { "pure-program/require-pure": "error" };

describe("the rule", () => {
  test("only allows what is on the list, also further down", async () => {
    const code = `import { useState } from "hooks"; const useName = () => useState("a"); export const App = () => { useName(); console.log(1); };`;
    expect(await lint(code, every("react:hook", "log"))).toEqual([]);
    expect(await lint(code, every("react:hook"))).toEqual(["`App` calls `console.log`. The effect `log` is not allowed here, only `react:hook`."]);
    expect(await lint(code, every())).toEqual([
      "`useName` calls `useState`, which has the effect `react:hook`. The effect `react:hook` is not allowed here.",
      "`App` calls `console.log`. The effect `log` is not allowed here.",
      "`App` calls `useName` → `useState`, which has the effect `react:hook`. The effect `react:hook` is not allowed here.",
    ]);
  });

  test("allows effects without a name of their own too", async () => {
    const code = `declare const other: () => void; let count = 0; export const f = () => { count++; }; export const g = () => { other(); }; export const h = () => { throw new Error("no"); }; export const i = () => count;`;
    expect(await lint(code, every())).toHaveLength(4);
    expect(await lint(code, every("sideEffect"))).toHaveLength(3);
    expect(await lint(code, every("sideEffect", "unknown", "throws", "readsMutable"))).toEqual([]);
  });

  test("only looks at the functions that a selector picks, and has to fit all that do", async () => {
    const code = `export const App = () => { console.log(Math.random()); }; export const log = () => { console.log(1); };`;
    const named = (allow: string[], message?: string) => ({ selector: "VariableDeclarator[id.name=/^[A-Z]/] > ArrowFunctionExpression", allow, ...(message && { message }) });
    expect(await lint(code, allowed(named(["log"], "Because.")))).toEqual(["`App` calls `Math.random`. Because."]);
    expect(await lint(code, allowed(named(["log"]), named(["random"])))).toHaveLength(2);
    expect(await lint(code, allowed(named(["random"]), { selector: ":function", allow: ["log"] }))).toHaveLength(2);
    expect(await lint(code, allowed(named([]), { selector: ":function", allow: ["log"] }))).toHaveLength(2);
  });

  test("a mistake in the config is an error", async () => {
    await expect(lint(`export {};`, every("react:hok"))).rejects.toThrow(`allows the effect "react:hok", but nothing in the settings has it`);
    await expect(lint(`export {};`, every("logs"))).rejects.toThrow(`allows the effect "logs"`);
  });

  // The checker without ESLint has no selectors.
  test.skipIf(process.env["CHECKER"])("a selector that picks something else than a function is an error", async () => {
    // This would check nothing.
    expect(await lint(`const count = 1;`, allowed({ selector: "VariableDeclarator", allow: [] }))).toEqual([expect.stringContaining("it is not a function. Change the selector")]);
  });
});

/** Only the command tells what is changed. */
const isChecker = process.env["CHECKER"] !== undefined;

describe("a name goes with where a function comes from", () => {
  test("not with what it is called", async () => {
    const own = `import { fetch, useState } from "./own.js"; export const f = () => useState(1); export const g = () => fetch();`;
    const messages = await lint(own, every("react:hook", "network", "throws"));
    expect(messages).toEqual([expect.stringMatching(/^`f` /), expect.stringMatching(/^`g` /)]);
    for (const message of messages) expect(message).toContain(isChecker ? 'The effect `mutates(global("document.title"))`' : "The effect `sideEffect`");
    // The same in one file, and for the methods of a global object.
    const local = `let n = 0; const Math = { random: () => n++ }; const console = { log: () => { n++; } }; const Date = { now: () => n++ };
      export const f = () => Math.random(); export const g = () => { console.log(); }; export const h = () => Date.now(); export {};`;
    const effects = (await lint(local, allowed({ selector: "ExportNamedDeclaration ArrowFunctionExpression", allow: ["random", "log", "time"] }))).map((message) => /The effect `([^`]+)`/.exec(message)?.[1]);
    expect(effects).toEqual(Array(3).fill(isChecker ? expect.stringMatching(/^mutates\(variable\("n", ".*"\)\)$/) : "sideEffect"));
    // Declared, so nobody knows what these do.
    const declared = `declare const fetch: () => void; declare const useState: () => void; interface Console { log(): void } declare const console: Console; export const f = () => fetch(); export const g = () => useState(); export const h = () => console.log();`;
    expect(await lint(declared, every("react:hook", "network", "throws"))).toHaveLength(3);
  });

  test("so another name for the same function does not matter", async () => {
    const code = `import { useState as other } from "hooks"; import * as hooks from "hooks"; const { random } = Math; const get = fetch;
      export const f = () => other(1); export const g = () => hooks.useState(1); export const h = () => random(); export const i = () => get("/"); export const j = () => globalThis.fetch("/"); export const k = () => window.fetch("/");`;
    expect(await lint(code, every("react:hook", "network", "random", "throws"))).toEqual([]);
    expect(await lint(code, every("throws"))).toHaveLength(6);
  });
});

describe("globals", () => {
  const all: [code: string, effect: string][] = [
    [`Math.random()`, "random"],
    [`Date.now()`, "time"],
    [`new Date()`, "time"],
    [`performance.now()`, "time"],
    [`console.error(1)`, "log"],
    [`fetch("/")`, "network"],
    [`localStorage.getItem("a")`, "storage"],
    [`setTimeout(() => {}, 1)`, "timer"],
    [`window.addEventListener("resize", () => {})`, "dom"],
  ];
  test.each(all)("%s has the effect %s", async (code, effect) => {
    expect(await lint(`export const f = () => { ${code}; };`, every(effect, "throws"))).toEqual([]);
    expect(await lint(`export const f = () => { ${code}; };`, every("throws"))).toEqual([expect.stringContaining(`The effect \`${effect}\` is not allowed`)]);
    // With a name, it is still an effect.
    expect(await lint(`${code};`, pureModules)).toHaveLength(1);
    expect(await lint(`/** @pure */ export const f = () => { ${code}; };`, requirePure)).toHaveLength(1);
    expect(await lint(`/** @noEffect */ export const f = () => { ${code}; };`, requirePure)).toHaveLength(1);
  });

  test("an entry changes one function", async () => {
    const settings = { effects: { ...effects, globals: { "Math.random": { effects: ["math:random"] }, "console.log": { effects: [] } } } };
    const code = `export const f = () => Math.random(); export const g = () => { console.log(1); }; export const h = () => { console.warn(1); };`;
    expect(await lint(code, every("math:random"), settings)).toEqual(["`h` calls `console.warn`. The effect `log` is not allowed here, only `math:random`."]);
    expect(await lint(code, every("random"), settings)).toHaveLength(2);
    expect(await lint(`Math.random();`, pureModules, settings)).toHaveLength(1);
    expect(await lint(`/** @pure */ const f = () => Math.random(); f;`, requirePure, settings)).toEqual(["This function must be `@pure`, but it calls `Math.random`, which has the effect `math:random`."]);
  });

  test("what it changes and that it throws can only be taken away on purpose", async () => {
    const withGlobals = (globals: object) => ({ effects: { ...effects, globals } });
    const code = `export const f = (list: number[]) => { list.push(1); }; export const g = (text: string): unknown => JSON.parse(text); export const h = (): unknown => JSON.parse("1");`;
    expect(await lint(code, every())).toHaveLength(2);
    expect(await lint(code, every(), withGlobals({ "Array.prototype.pop": { effects: [] }, "JSON.stringify": { effects: [] } }))).toHaveLength(2);
    // The list replaces the whole list that is there by default.
    expect(await lint(`export const f = () => Math.random();`, every(), withGlobals({ "Math.random": { effects: ["throws"] } }))).toEqual([expect.stringContaining("can throw")]);
    // For which text it throws is still known.
    expect(await lint(code, every(), withGlobals({ "Array.prototype.push": { effects: [mutates(thisObject)] }, "JSON.parse": { effects: ["throws"] } }))).toHaveLength(2);
    expect(await lint(code, every(), withGlobals({ "Array.prototype.push": { effects: [] }, "JSON.parse": { effects: [] } }))).toEqual([]);
    expect(await lint(`export const f = () => Math.max(1);`, every(), withGlobals({ "Math.max": { effects: ["throws"] } }))).toEqual([expect.stringContaining("can throw")]);
  });

  test.each([
    [{ "Math.randon": { effects: [] } }, `there is no function "Math.randon"`],
    [{ "Math.random": "random" }, "It has to be an object"],
    [{ "Math.random": { effects: "random" } }, "effects is missing or not valid"],
    [{ "Math.random": { effects: ["sideeffect"] } }, "effects is missing or not valid"],
    [{ fetch: {} }, "effects is missing or not valid"],
    [{ fetch: { effects: ["network"], throws: true } }, "throws is missing or not valid"],
    [{ fetch: { effects: ["mutates"] } }, "effects is missing or not valid"],
    [{ fetch: { effects: [{ kind: "mutates", target: { kind: "that" } }] } }, "effects is missing or not valid"],
    [{ fetch: { effects: ["network"], throw: true } }, "throw is missing or not valid"],
    [{ "Math.random": { effects: [], params: {} } }, "params is missing or not valid"],
  ])("%j is an error", async (globals, message) => {
    await expect(lint(`export {};`, every(), { effects: { globals } })).rejects.toThrow(message);
  });
});

test("a library can have effects with a name, and calls what it gets", async () => {
  expect(await lint(`import { track } from "hooks"; track();`, pureModules)).toEqual(["`track` runs as soon as this file is imported, and it has the effect `app:track`. Importing a file should only define things. Move this into a function, and call it where it is needed."]);
  expect(await lint(`import { useState } from "hooks"; export const f = () => useState(() => Math.random());`, allowed({ selector: "VariableDeclarator > :function", allow: ["react:hook"] }))).toEqual([expect.stringContaining("`random`")]);
  const loud = { effects: { hooks: { import: { effects: ["app:start"] }, functions: {} } } };
  expect(await lint(`import "hooks";`, pureModules, loud)).toEqual(["Importing this file also imports `hooks`, which has side effects, according to `effects` in the config. Import it in the file that starts the program instead, or accept it in the config: add `{ path: \"hooks\", effects: [\"app:start\"] }` to `allow` of `pure-modules`."]);
});

describe("arguments that may be changed or kept", () => {
  const places = (...allow: unknown[]) => allowed({ selector: "VariableDeclarator[id.name='f'] > :function, MethodDefinition > :function", allow });
  test.each<[code: string, allow: unknown[], problem?: string]>([
    [`export const f = (list: number[]) => { list.push(1); };`, [mutates(param(0))]],
    [`export const f = (list: number[]) => { list.push(1); };`, [], "`f` calls `list.push`"],
    [`export const f = (list: number[]) => { list.push(1); };`, ["sideEffect"]],
    [`export const f = (list: number[]) => { list.push(1); };`, [mutates(param(1))], "`f` changes `list`. Only `mutates(param(1))` is allowed here."],
    [`export const f = (a: number[], b: number[]) => { a.push(1); b.push(1); };`, [mutates(param(0))], "changes `b`"],
    [`export const f = (a: object[], b: object) => { a.push(b); };`, [mutates(param(0)), escapes(param(1))]],
    [`export const f = (a: object[], b: object) => { a.push(b); };`, [mutates(param(0))], "keeps `b` after the call"],
    [`export const f = (list: number[]) => { list.push(Math.random()); };`, [mutates(param(0))], "`f` calls `Math.random`"],
    [`export const f = (list: number[]) => { list.push(Math.random()); };`, ["random", mutates(param(0))]],
    [`export class A { n = 0; add() { this.n++; } }`, [mutates(thisObject)]],
    [`export class A { n = 0; add() { this.n++; } }`, [mutates(param(0))], "`this.n`"],
  ])("%s with %j", async (code, allow, problem) => {
    expect(await lint(code, places(...allow))).toEqual(problem === undefined ? [] : [expect.stringContaining(problem)]);
  });
  test.each([[mutates(param(-1))], [{ kind: "mutates", target: { kind: "that" } }], [{ kind: "changes", target: { kind: "this" } }], [{ ...mutates(param(0)), index: 0 }], ["mutates"]])("%j is an error", async (item) => {
    await expect(lint("export {};", places(item))).rejects.toThrow();
  });
});
