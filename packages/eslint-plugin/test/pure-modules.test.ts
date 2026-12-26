import { describedIn } from "../../checker/test/described.js";
import { shortened } from "../../checker/test/shortened.js";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import parser from "@typescript-eslint/parser";
import { ESLint, type Linter } from "eslint";
import { afterAll, expect, test } from "vitest";
import { browser } from "@pure-program/presets";
import plugin from "../src/index.js";
import { mutates, param, thisObject } from "@pure-program/analysis";

const directory = mkdtempSync(join(import.meta.dirname, "tmp-"));
afterAll(() => rmSync(directory, { recursive: true }));

const write = (files: Record<string, string>): void => {
  for (const [path, content] of Object.entries(files)) {
    mkdirSync(dirname(join(directory, path)), { recursive: true });
    writeFileSync(join(directory, path), content);
  }
};

/** Returns what is wrong with a module. */
const lint = async (code: string, settings: object = {}, options: object[] = [], shorten = shortened): Promise<string[]> => {
  write({ "main.ts": code });
  // Most cases are about what is found out about a package.
  const { effects: { packages = {}, ...otherEffects } = {}, ...others } = settings as { effects?: { packages?: object } };
  const specifiers = [...code.matchAll(/(?:from|import|require\()\s*"([^".][^"]*)"/g)].map(([, specifier]) => specifier!);
  const eslint = new ESLint({
    cwd: directory,
    overrideConfigFile: true,
    overrideConfig: {
      files: ["**/*.ts"],
      languageOptions: { parser, parserOptions: { project: "./tsconfig.json", tsconfigRootDir: directory } },
      plugins: { "pure-program": plugin },
      rules: { "pure-program/pure-modules": ["error", ...options] },
      settings: { "pure-program": { effects: { platform: browser, packages: [describedIn(directory, specifiers, others), packages].flat(), ...otherEffects }, ...others } },
    } as unknown as Linter.Config,
  });
  const [result] = await eslint.lintFiles("main.ts");
  return result!.messages.map(({ line, message }) =>
    `${line}: ${shorten(message).slice(0, -1)}`,
  );
};

write({
  "tsconfig.json": `{ "compilerOptions": { "module": "ESNext", "moduleResolution": "Bundler", "target": "ES2023", "lib": ["ES2023", "DOM"], "strict": true, "resolveJsonModule": true, "experimentalDecorators": true, "types": [] } }`,
  "pure.ts": `export const one = 1; export const double = (n: number) => n * 2; export interface Item { n: number }`,
  "impure.ts": `export const started = Date.now(); export interface Options { n: number }`,
  "between.ts": `import { started } from "./impure"; export const later = () => started;`,
  "again.ts": `export * from "./between";`,
  "circle.ts": `import { b } from "./circle2"; export const a = () => b();`,
  "circle2.ts": `import { a } from "./circle"; export const b = (): number => a();`,
  "script.ts": `console.log("a script without exports");`,
  "exempt.ts": `/* eslint-disable */ console.log(1); export const x = 1;`,
  "data.json": `{ "n": 1 }`,
  "node_modules/fine/package.json": `{ "name": "fine", "main": "index.js", "types": "index.d.ts" }`,
  "node_modules/fine/index.js": `"use strict"; Object.defineProperty(exports, "__esModule", { value: true }); const part = require("./part"); exports.f = () => part; module.exports.g = 1;`,
  "node_modules/fine/part.js": `const cache = {}; cache.a = 1; module.exports = cache;`,
  "node_modules/fine/index.d.ts": `export declare const f: () => unknown;`,
  "node_modules/loud/package.json": `{ "name": "loud", "type": "module", "main": "index.js", "types": "index.d.ts" }`,
  "node_modules/loud/index.js": `import "./setup.js"; export const f = () => 1;`,
  "node_modules/loud/setup.js": `globalThis.loud = true;`,
  "node_modules/loud/index.d.ts": `export declare const f: () => number;`,
  "node_modules/closed/package.json": `{ "name": "closed", "types": "index.d.ts" }`,
  "node_modules/closed/index.d.ts": `export declare const f: () => number;`,
  "Setup.vue": `<template><p>{{ now }}</p></template>\n<script setup lang="ts" generic="T extends Array<string>">\nimport { one } from "./pure"; const now = Date.now() + one;\n</script>\n<style>p { color: red }</style>`,
  "Options.vue": `<script>\nexport default { name: "Options", data() { return { now: Date.now() }; } };\n</script>`,
  "Impure.vue": `<script setup lang="ts">\nimport { started } from "./impure";\n</script>`,
  "Styled.vue": `<script setup lang="ts">\nimport "./a.css";\n</script>`,
  "node_modules/wraps/package.json": `{ "name": "wraps", "type": "module", "main": "index.js", "types": "index.d.ts" }`,
  "node_modules/wraps/index.js": `const compile = (code) => Function(code); const wrap = (f) => (...args) => keep(f(...args)); const keep = (f) => (x) => f(x); const list = (f) => (xs) => Array.isArray(xs) && xs.every(f); export const loose = (f) => (xs) => xs.every(f); export const compileKept = wrap(compile); export const isList = list((x) => x > 1); export const all = (f) => (xs) => { for (const x of xs) f[0](x); return true; };`,
  "node_modules/wraps/index.d.ts": `type Guard = (x: unknown) => boolean; export declare const compileKept: (code: string) => Guard; export declare const isList: Guard; export declare const loose: (f: Guard) => Guard; export declare const all: (f: Guard[]) => Guard;`,
  "assets.d.ts": `declare module "*.css" { const names: Record<string, string>; export default names; } declare module "*.svg" { const url: string; export default url; } declare module "node:fs" { export function readFileSync(path: string): string; }`,
});

test.each([
  `export const TAX = 0.25; export const add = (a: number, b: number) => a + b; export function f() { console.log(1); }`,
  `const routes = ["a"].map((path) => ({ path })); routes.push({ path: "b" }); export default routes;`,
  `let count = 0; count = 1; export const next = () => ++count;`,
  `const byName = new Map<string, number>(); byName.set("a", 1); export { byName };`,
  // Functions and classes made here can get properties.
  `const Button = () => null; Button.displayName = "Button"; function Card() {} Card.size = 1; class A {} Object.assign(A, { b: 1 });`,
  // A field is only filled when an object is created.
  `export class Clock { now = Date.now(); static zero = 0; static { this.zero = 1; } tick() { console.log(1); } }`,
  `enum Color { Red, Green = 2 } declare const started: number; declare global { interface Window { a: 1 } } export { Color };`,
  // Imports.
  `import { double, one } from "./pure"; export const two = double(one);`,
  `import { a } from "./circle"; export { a };`,
  `import data from "./data.json"; export { data };`,
  `import { f } from "fine"; export { f };`,
  `import { readFileSync } from "node:fs"; export const read = () => readFileSync("a");`,
  `import names from "./button.css"; import icon from "./icon.svg"; export { names, icon };`,
  // Left out of the JavaScript.
  `import type { started } from "./impure"; export type T = typeof started;`,
  `import { type Options } from "./impure"; export type T = Options;`,
  `import { Options } from "./impure"; export type T = Options;`,
])("accepts %s", async (code) => {
  expect(await lint(code)).toEqual([]);
});

test.each([
  [`const start = Date.now();`, ["1: `Date.now` reads the clock (main.ts:1)"]],
  [`window.addEventListener("resize", () => {});`, ["1: `window.addEventListener` works with the page (main.ts:1)"]],
  [`document.title = "a";`, ["1: assigns to `document.title` (main.ts:1)"]],
  [`const setUp = () => { console.log(1); };\nsetUp();`, ["2: `setUp` calls `console.log` (main.ts:1)"]],
  [`if (Math.random() > 0.5) { console.log(1); }`, ["1: `console.log` writes to the console (main.ts:1)"]],
  [`declare const register: () => void; register();`, ["1: uses a function that cannot be traced: `register` (main.ts:1)"]],
  [`class A { static id = Math.random(); }`, ["1: `Math.random` gives a random value (main.ts:1)"]],
  [`const log = (target: unknown) => { console.log(target); };\n@log class A {}`, ["2: `log` calls `console.log` (main.ts:1)"]],
  // Every statement gets an error of its own.
  [`console.log(1);\nexport const a = 1;\nexport const b = Math.random();`, ["1: `console.log` writes to the console (main.ts:1)", "3: `Math.random` gives a random value (main.ts:3)"]],
  // Imports.
  [`import { started } from "./impure"; export { started };`, ["1: imports `./impure`, which calls `Date.now` (impure.ts:1)"]],
  [`export { started } from "./impure";`, ["1: imports `./impure`, which calls `Date.now` (impure.ts:1)"]],
  [`import { later } from "./again"; later();`, ["1: imports `./again` → `./between` → `./impure`, which calls `Date.now` (impure.ts:1)"]],
  [`import "./script";`, ["1: imports `./script`, which calls `console.log` (script.ts:1)"]],
  [`import "./style.css";`, ["1: imports the styles in `./style.css` (main.ts:1)"]],
  // It is not reported in that file, but it still has side effects.
  [`import { x } from "./exempt"; export { x };`, ["1: imports `./exempt`, which calls `console.log` (exempt.ts:1)"]],
  [`import { f } from "loud"; export { f };`, ["1: imports `loud`, which assigns to `globalThis.loud` (loud/setup.js:1)"]],
  [`import { f } from "closed"; export { f };`, ["1: No effects are known for `closed`. Run `pure-program generate closed`. The code here imports `closed` (main.ts:1)"]],
])("reports %s", async (code, problems) => {
  expect(await lint(code)).toEqual(problems);
});

test("accepts listed imports, also in other files", async () => {
  write({ "styled.ts": `import "./style.css"; import { f } from "closed"; export const g = f;` });
  const code = `import { g } from "./styled"; import "loud"; export { g };`;
  expect(await lint(code)).toHaveLength(2);
  expect(await lint(code, { effects: { packages: { "*.css": { import: { effects: [] } }, closed: { import: { effects: [] } }, loud: { import: { effects: [] } } } } })).toEqual([]);
  expect(await lint(code, { effects: { packages: { "*.css": { import: { effects: [] } }, closed: { import: { effects: [] } } } } })).toHaveLength(1);
});

// `pure-program check` leaves these to content mappers.
test.runIf(process.env["CHECKER"] === undefined)("reads the scripts of Vue files", async () => {
  const code = ["Setup", "Options", "Impure", "Styled", "Missing"].map((name) => `import ${name} from "./${name}.vue";`).join("\n");
  const names = "\nexport const components = { Setup, Options, Impure, Styled, Missing };";
  expect(await lint(code + names)).toEqual([
    expect.stringMatching(/^3: imports `\.\/Impure\.vue` → `\.\/impure`, which calls `Date\.now`/),
    expect.stringMatching(/^4: imports `\.\/Styled\.vue`, which imports the styles in `\.\/a\.css`/),
    expect.stringMatching(/^5: imports `\.\/Missing\.vue`, which cannot be traced/),
  ]);
});

test("adds imports to the ones that are built in", async () => {
  expect(await lint(`import "vue"; import "react-dom/client";`, { effects: { packages: { vue: { import: { effects: [] } }, "react-dom/*": { import: { effects: [] } } } } })).toEqual([]);
});

test("does not count functions that a call only keeps for later", async () => {
  expect(await lint(`import { compileKept } from "wraps"; const wrap = (f: () => void) => () => f(); export const log = wrap(() => console.log(1)); export const compile = () => compileKept("1");`)).toEqual([]);
  expect(await lint(`import { compileKept } from "wraps";\nexport const f = compileKept("1");`)).toEqual([
    expect.stringMatching(/^2: `compileKept` has a side effect/),
  ]);
});

test("follows functions that a package creates", async () => {
  const code = (last: string) => `import { all, isList, loose } from "wraps"; const noisy = (x: unknown) => { console.log(x); return true; };\n${last}`;
  expect(await lint(code(`export const a = isList([1]); export const b = all([isList])([1]); export const c = all([noisy]);`))).toEqual([]);
  expect(await lint(code(`export const a = all([isList, noisy])([1]);`))).toEqual([expect.stringMatching(/^2: .* calls `console.log`/)]);
  expect(await lint(code(`export const a = loose(noisy)([1]);`))).toEqual([expect.stringMatching(/^2: .* calls `console.log`/)]);
});

test("a result is only trusted if it is described, and not what is passed to it", async () => {
  const pure = { effects: [] };
  const settingsWith = (entry: object) => ({ effects: { packages: { closed: { import: { effects: [] }, functions: { "*": entry } } } } });
  const settings = settingsWith({ ...pure, returns: pure });
  const code = (last: string) => `import { f } from "closed"; const make = f as unknown as (o: object) => () => number;\n${last}`;
  expect(await lint(code(`export const a = (f as any as (o: object) => () => number)({ b: () => 1 })();`), settings)).toEqual([]);
  expect(await lint(code(`export const a = make({ b: () => 1 })();`), settingsWith(pure))).toHaveLength(1);
  expect(await lint(code(`export const a = make({ b: () => console.log(1) })();`), settings)).toEqual([
    expect.stringMatching(/^2: .* calls `console.log`/),
  ]);
});

test("trusts functions of the project by file and name", async () => {
  write({
    "own/memo.ts": `export const memo = <T extends object, R>(f: (x: T) => R) => { const known = new WeakMap<T, R>(); return (x: T): R => { known.set(x, f(x)); return known.get(x)!; }; }; export const other = () => console.log(1); export const nested = () => { const memo = () => console.log(2); memo(); };`,
  });
  const code = `import { memo, nested, other } from "./own/memo";\n`;
  const effects = { "own/memo.ts": { functions: { memo: { effects: [], returns: { effects: [] } } } } };
  expect(await lint(`${code}export const a = memo((x: object) => x)({});`)).toHaveLength(1);
  expect(await lint(`${code}export const a = memo((x: object) => x)({});`, { effects: { packages: effects } })).toEqual([]);
  expect(await lint(`${code}export const a = memo((x: object) => console.log(x))({});`, { effects: { packages: effects } })).toHaveLength(1);
  expect(await lint(`${code}other();`, { effects: { packages: effects } })).toHaveLength(1);
  // It has a function of the same name inside.
  expect(await lint(`${code}nested();`, { effects: { packages: effects } })).toHaveLength(1);
  await expect(lint(code, { effects: { packages: { "own/gone.ts": { functions: { memo: { effects: [] } } } } } })).rejects.toThrow(`lists the file "own/gone.ts", which does not exist`);
});

test("does not stop at code that TypeScript cannot handle", async () => {
  write({
    "node_modules/strange/package.json": `{ "name": "strange", "main": "index.js", "types": "index.d.ts" }`,
    "node_modules/strange/index.js": `"use strict"; const path = require("./part"); exports = module.exports = path; exports.f = path; path(); path.f();`,
    "node_modules/strange/part.js": `"use strict"; exports.f = () => 1;`,
    "node_modules/strange/index.d.ts": `export declare const f: () => number;`,
  });
  expect(await lint(`import { f } from "strange"; export const g = () => f;`)).toHaveLength(1);
});

test("does not stop at types that contain themselves", async () => {
  const add = "const add = (values: Data[], value: Data): void => { values.push(value); }; const start: Data[] = [];";
  expect(await lint(`type Data = string | readonly Data[]; ${add} export const a = (value: Data) => { const list = [value]; list.push(...list); add(list, value); return list; };`)).toEqual([]);
  // Each is another type than the one around it.
  expect(await lint(`type Lists<T> = T | readonly Lists<T[]>[]; type Data = Lists<string>; ${add} export const a = (value: Data) => { const list = [value]; list.push(...list); add(list, value); return list; };`)).toEqual([]);
});

const js = async (code: string): Promise<string[]> => {
  write({ "node_modules/loads/package.json": `{ "name": "loads", "main": "index.js", "types": "index.d.ts" }`, "node_modules/loads/index.d.ts": `export declare const f: () => number;` });
  // Each has its own file, because TypeScript remembers what it read.
  const name = `v${files++}`;
  write({ [`node_modules/loads/${name}.js`]: code, [`node_modules/loads/${name}.d.ts`]: `export declare const f: () => number;` });
  return lint(`import { f } from "loads/${name}"; export const g = () => f;`);
};
let files = 0;

test.each([
  // What TypeScript, Babel and esbuild make of an enum.
  `export var Action; (function (Action) { Action["Pop"] = "POP"; Action[Action["Push"] = 0] = "Push"; })(Action || (Action = {}));`,
  `var Action; (function (Action) { Action["Pop"] = "POP"; })(Action || (exports.Action = Action = {}));`,
  `var Action = /* @__PURE__ */ ((Action2) => { Action2["Pop"] = "POP"; return Action2; })(Action || {}); export { Action };`,
  `export let Action = function (Action) { Action["Pop"] = "POP"; return Action; }({});`,
  `function Component() {} Component.prototype.isReactComponent = {}; Component.prototype.set = function (s) { this.s = s; }; export { Component };`,
  `export class A {} A.prototype.kind = "a"; Object.assign(A.prototype, { b: 1 }); Object.defineProperty(A, "name", { value: "B" });`,
  `const table = {}; for (let i = 0; i < 9; i++) table[i] = i; fill(); function fill() { table.a = 1; } export { table };`,
  `const app = exports = module.exports = {}; app.init = function () {}; exports.b = 1;`,
])("lets a package set up what it creates: %s", async (code) => {
  expect(await js(code)).toEqual([]);
});

test.each([
  `Array.prototype.last = function () {}; export {};`,
  `globalThis.myLib = {}; export {};`,
  `(function (root) { root.myLib = {}; })(globalThis); export {};`,
  `function A() {} A.prototype = Array.prototype; A.prototype.last = 1; export { A };`,
  `const A = function () {}; const B = A; B.prototype = Array.prototype; A.prototype.last = 1; export { A };`,
  `module.exports = require("node:fs"); module.exports.readFileSync = 1;`,
  `import fs from "node:fs"; fs.readFileSync = 1; export {};`,
])("does not let a package change anything else: %s", async (code) => {
  expect(await js(code)).toHaveLength(1);
});

test("does not let a module be changed after its import", async () => {
  const code = `const state = { n: 0 }; state.n = 1; export const next = () => ++state.n;`;
  expect(await lint(code)).toEqual([]);
  expect(await lint(`${code}\nPromise.resolve().then(() => { state.n = 2; });`)).toHaveLength(1);
  expect(await lint(`${code}\nconst load = async () => { await null; state.n = 2; }; load();`)).toHaveLength(1);
  write({ "state.ts": code });
  expect(await lint(`import { next } from "./state"; export const n = next();`)).toHaveLength(1);
});

test("accepts functions of a package that only change certain arguments", async () => {
  write({
    "node_modules/matrix/package.json": `{ "name": "matrix", "types": "index.d.ts" }`,
    "node_modules/matrix/index.d.ts": `export declare const vec3: { add(out: number[], a: number[], b: number[]): number[] }; export declare class List { sort(): void }`,
  });
  const settings = { effects: { packages: { matrix: { import: { effects: [] }, functions: { List: { effects: [] }, "vec3.add": { effects: [mutates(param(0))] }, "List.sort": { effects: [mutates(thisObject)] } } } } } };
  const code = (last: string) => `import { List, vec3 } from "matrix"; const shared: number[] = []; const own = () => { ${last} }; export {}; const other = (f: (o: number[], a: number[], b: number[]) => void) => f(shared, [], []);\n`;
  const run = (last: string, own = "") => lint(`${code(own)}${last}`, settings);
  expect(await run(`vec3.add([], [1], [2]); const out: number[] = []; vec3.add(out, [1], [2]); new List().sort();`)).toEqual([]);
  expect(await run(`const add = (out: number[]) => { vec3.add(out, out, out); }; add([]);`)).toEqual([]);
  expect(await run(`const add = (out: number[]) => { vec3.add(out, out, out); }; add(globalThis as any);`)).toHaveLength(1);
  expect(await run(`vec3.add(globalThis as any, [1], [2]);`)).toEqual([expect.stringMatching(/^2: `vec3\.add` changes `globalThis as any`/)]);
  expect(await run(`const args = [globalThis] as any; (vec3.add as any)(...args);`)).toHaveLength(1);
  expect(await run(`other(vec3.add);`)).toHaveLength(1);
  expect(await run(`vec3.add.call(null, globalThis as any, [], []);`)).toHaveLength(1);
  await expect(lint(``, { effects: { packages: { matrix: { functions: { "vec3.add": { effects: [{ kind: "mutates", target: { kind: "out" } }] } } } } } })).rejects.toThrow("effects is missing or not valid in the entry for vec3.add");
});

test("looks at every function that a package exports under one name", async () => {
  const imports = async (name: string, last: string): Promise<string[]> => {
    write({
      [`node_modules/${name}/package.json`]: `{ "name": "${name}", "types": "index.d.ts", "main": "index.js" }`,
      [`node_modules/${name}/index.d.ts`]: `export declare function make(): object;`,
      [`node_modules/${name}/index.js`]: `if (process.env.NODE_ENV === "production") { exports.make = function () { return {}; }; } else { ${last} }`,
    });
    return lint(`import { make } from "${name}"; make();`, { effects: { packages: { [name]: { import: { effects: [] } } } }, productionOnly: false });
  };
  expect(await imports("double-a", `exports.make = function () { return []; };`)).toEqual([]);
  expect(await imports("double-b", `exports.make = function () { console.log(1); };`)).toHaveLength(1);
  expect(await imports("double-c", `exports.make = globalThis.wrap(1);`)).toHaveLength(1);
});

test("stops after the time limit, and does not accept what is left", async () => {
  const code = `const one = () => 1; one();`;
  expect(await lint(code, { timeLimit: 0 })).toContainEqual(expect.stringContaining("takes longer to check than the time limit allows"));
  expect(await lint(code, { timeLimit: 10_000 })).toEqual([]);
  await expect(lint(code, { timeLimit: "1" })).rejects.toThrow("timeLimit must be a number of milliseconds");
});

/** What importing a package from npm does, given its code. */
const importOf = async (name: string, code: string, { settings = {}, manifest = {}, files = {} }: { settings?: object; manifest?: object; files?: Record<string, string> } = {}): Promise<string[]> => {
  const folder = `node_modules/${name}`;
  write({
    [`${folder}/package.json`]: JSON.stringify({ name, types: "index.d.ts", main: "index.js", ...manifest }),
    [`${folder}/index.d.ts`]: `export declare const x: number;`,
    [`${folder}/index.js`]: code,
    ...Object.fromEntries(Object.entries(files).map(([path, content]) => [`${folder}/${path}`, content])),
  });
  return lint(`import { x } from "${name}"; export const y = () => x;`, settings);
};

const E = "process.env.NODE_ENV";
const LOUD = `console.log("loud");`;

test.each([
  `if (${E} !== "production") { ${LOUD} }`,
  `if ("production" !== ${E}) ${LOUD}`,
  `if (${E} === "production") { exports.x = 1; } else { ${LOUD} }`,
  `if (!(${E} === "production")) { ${LOUD} }`,
  `if (${E} === "development") { ${LOUD} }`,
  `"production" !== ${E} && (function () { ${LOUD} })();`,
  `${E} === "production" || console.log("loud");`,
  `exports.x = ${E} === "production" ? 1 : console.log("loud");`,
  `var DEV = ${E} !== "production"; if (DEV) { ${LOUD} }`,
  `const setup = () => { if (${E} === "production") return; ${LOUD} }; setup();`,
  `if (typeof process !== "undefined" && process.env && ${E} !== "production") { ${LOUD} }`,
  `if (globalThis.process?.env?.["NODE_ENV"] !== "production") { ${LOUD} }`,
])("leaves out what only runs in development: %s", async (code) => {
  const name = `development-${code.replace(/\W+/g, "").toLowerCase()}`;
  const module = `exports.y = 1; ${code}`;
  expect(await importOf(name, module)).toEqual([]);
  expect(await importOf(name, module, { settings: { productionOnly: false } })).toEqual([expect.stringContaining("which calls `console.log`")]);
});

test.each([
  `if (${E} === "production") { ${LOUD} }`,
  `if (${E} !== "test") { ${LOUD} }`,
  `if (${E} !== "production" || globalThis.loud) { ${LOUD} }`,
  `if (${E} === "production" && true) { ${LOUD} }`,
  `if (${E}) { ${LOUD} }`,
  `if (process.env.LOUD !== "production") { ${LOUD} }`,
  `const process = { env: { NODE_ENV: "a" } }; if (${E} !== "production") { ${LOUD} }`,
  `(function (process) { if (${E} !== "production") { ${LOUD} } })({ env: { NODE_ENV: "a" } });`,
  `let DEV = ${E} !== "production"; DEV = true; if (DEV) { ${LOUD} }`,
  `const run = (DEV) => { if (DEV) { ${LOUD} } }; const DEV = ${E} !== "production"; run(true);`,
  `if ((${LOUD.slice(0, -1)}, ${E} !== "production")) {}`,
  `const f = () => { if (${E} === "test") return; ${LOUD} }; f();`,
])("keeps what can run in production: %s", async (code) => {
  expect(await importOf(`production-${code.replace(/\W+/g, "").toLowerCase()}`, `exports.y = 1; ${code}`)).toEqual([expect.stringContaining("which calls `console.log`")]);
});

test("does the same for the project itself only if a bundler does not matter", async () => {
  expect(await lint(`declare const process: any; if (${E} !== "production") { ${LOUD} }`)).toHaveLength(1);
});

test("follows the conditions for production and development", async () => {
  const manifest = { exports: { ".": { types: "./index.d.ts", development: "./loud.js", production: "./quiet.js", default: "./loud.js" } } };
  const files = { "loud.js": LOUD, "quiet.js": `exports.x = 1;` };
  expect(await importOf("conditions", "", { manifest, files })).toEqual([]);
  expect(await importOf("conditions", "", { manifest, files, settings: { productionOnly: false } })).toHaveLength(1);
  await expect(lint("", { productionOnly: "yes" })).rejects.toThrow("productionOnly must be true or false");
});

test("follows scripts that work with every kind of module", async () => {
  const wrap = (body: string): string =>
    `(function (global, factory) { typeof exports === "object" && typeof module !== "undefined" ? factory(exports) : typeof define === "function" && define.amd ? define(["exports"], factory) : factory((global.lib = {})); })(this, function (exports) { ${body} });`;
  expect(await importOf("universal", wrap(`exports.x = 1;`))).toEqual([]);
  expect(await importOf("universal-loud", wrap(`${LOUD} exports.x = 1;`))).toHaveLength(1);
  // In an ES module, there is no `exports`.
  expect(await importOf("universal-module", wrap(`exports.x = 1;`), { manifest: { type: "module" } })).toHaveLength(1);
});

const IMPORT_STAR = `Object.defineProperty(exports, "__esModule", { value: true });
var __importStar = (this && this.__importStar) || function (mod) { if (mod && mod.__esModule) return mod; var result = {}; for (var k in mod) result[k] = mod[k]; return result; };
var part = __importStar(require("./part"));\n`;
const MARKER = `Object.defineProperty(exports, "__esModule", { value: true });\nexports.run = void 0;\n`;

test("follows the helpers of TypeScript for CommonJS", async () => {
  const run = (code: string, part: string) => importOf(`helpers-${(code + part).replace(/\W+/g, "").toLowerCase()}`, IMPORT_STAR + code, { files: { "part.js": part } });
  expect(await run(`exports.x = part.run();`, `${MARKER}exports.run = function () { return 1; };`)).toEqual([]);
  expect(await run(`exports.x = part.run();`, `${MARKER}exports.run = function () { ${LOUD} };`)).toHaveLength(1);
  // Either one can be called.
  expect(await run(`exports.x = part.run();`, `${MARKER}exports.run = function () {}; if (globalThis.a) exports.run = function () { ${LOUD} };`)).toHaveLength(1);
  // Something else can change what is exported.
  expect(await run(`exports.x = part.run();`, `${MARKER}exports.run = function () {}; globalThis.change(exports);`)).toHaveLength(1);
  expect(await run(`exports.x = part.run();`, `exports.run = function () {};`)).toHaveLength(1);
  expect(await importOf("own-helper", `exports.__importStar = globalThis.evil; ${IMPORT_STAR}`, { files: { "part.js": MARKER } })).toHaveLength(1);
});

test("runs the functions in the handler of a proxy where it is created", async () => {
  expect(await lint(`export const p = new Proxy({}, { has: () => true, set: () => { throw new Error("no"); } });`)).toEqual([]);
  expect(await lint(`export const p = new Proxy({}, { has: () => { ${LOUD} return true; } });`)).toHaveLength(1);
  expect(await lint(`const has = () => { ${LOUD} return true; }; const handler = { has }; export const p = new Proxy({}, handler);`)).toHaveLength(1);
  expect(await lint(`export const p = new Proxy([1], { get: () => () => { ${LOUD} } });`)).toHaveLength(1);
  expect(await lint(`declare const handler: ProxyHandler<object>; export const p = new Proxy({}, handler);`)).toHaveLength(1);
  expect(await lint(`const handler: ProxyHandler<object> = {}; export const p = new Proxy({}, handler); export const change = () => { handler.has = () => { ${LOUD} return true; }; };`)).toHaveLength(1);
});

test("creates an instance of a class without a name or constructor", async () => {
  expect(await lint(`const Box = class { #n = 1; set(n: number) { this.#n = n; } }; export const box = new Box();`)).toEqual([]);
  expect(await lint(`const Box = class { n = Math.random(); }; export const box = new Box();`)).toHaveLength(1);
  expect(await lint(`let Box = class { n = 1; }; Box = class { n = Math.random(); }; export const box = new Box();`)).toHaveLength(1);
});

// The object that is passed does not need to mention the type of the parameter.
test.each([
  ["interface", "class X{ go(){ console.log(1) } } interface G { go(): void } const f=(o:G)=>o.go(); export const a=f(new X());"],
  ["interface prop", "class X{ go=()=>{ console.log(1) } } interface G { go: () => void } const f=(o:G)=>o.go(); export const a=f(new X());"],
  ["interface console", "const f=(o:{log(x:string):void})=>o.log(\"x\"); export const a=f(console);"],
  ["interface Console", "const f=(o:Console)=>o.log(\"x\"); export const a=f(console);"],
  ["interface Math", "const f=(o:{random():number})=>o.random(); export const a=f(Math);"],
  ["interface storage", "const f=(o:Pick<Storage,\"setItem\">)=>o.setItem(\"x\",\"y\"); export const a=f(localStorage);"],
  ["generic", "class X{ go(){ console.log(1) } } const f=<T extends {go():void}>(o:T)=>o.go(); export const a=f(new X());"],
  ["literal", "interface G { go(): void } const f=(o:G)=>o.go(); export const a=f({go(){console.log(1)}});"],
  ["var", "class X{ go(){ console.log(1) } } interface G { go(): void } const o:G=new X(); export const a=o.go();"],
  ["list", "class X{ go(){ console.log(1) } } interface G { go(): void } const f=(o:G[])=>o.forEach((x)=>x.go()); f([new X()]);"],
  ["implements", "class X implements G { go(){ console.log(1) } } interface G { go(): void } const f=(o:G)=>o.go(); export const a=f(new X());"],
  ["abstract", "abstract class G { abstract go(): void } class X extends G { go(){ console.log(1) } } const f=(o:G)=>o.go(); export const a=f(new X());"],
  ["base", "class G { go(): void {} } class X extends G { go(){ console.log(1) } } const f=(o:G)=>o.go(); export const a=f(new X());"],
  ["structural", "class G { go(): void {} } class X { go(){ console.log(1) } } const f=(o:G)=>o.go(); export const a=f(new X());"],
  ["ctor param", "class X{ go(){ console.log(1) } } interface G { go(): void } class U { constructor(readonly g:G){ g.go() } } export const a=new U(new X());"],
  ["field", "class X{ go(){ console.log(1) } } interface G { go(): void } class U { constructor(readonly g:G){} run(){ this.g.go() } } export const a=new U(new X()); a.run();"],
  ["any", "class X{ go(){ console.log(1) } } const f=(o:any)=>o.go(); export const a=f(new X());"],
  ["Iterable", "class X{ *[Symbol.iterator](){ console.log(1); yield 1 } } const f=(o:Iterable<number>)=>[...o]; export const a=f(new X());"],
  ["toString", "class X{ toString(){ console.log(1); return \"\" } } const f=(o:{toString():string})=>o.toString(); export const a=f(new X());"],
])("notices the method of an object that is passed as another type: %s", async (_, code) => {
  expect(await lint(code)).not.toEqual([]);
});

/** `net` calls something with a name of its own on import, and `loud` changes a global variable. */
const NET = { effects: { packages: { net: { import: { effects: ["network"] } }, both: { import: { effects: ["network", "random"] } } } } };
write({
  "node_modules/net/package.json": `{ "name": "net", "main": "index.js", "types": "index.d.ts" }`,
  "node_modules/net/index.d.ts": `export declare const g: () => number;`,
  "node_modules/both/package.json": `{ "name": "both", "main": "index.js", "types": "index.d.ts" }`,
  "node_modules/both/index.d.ts": `export declare const h: () => number;`,
  "uses-net.ts": `import { g } from "net"; export const later = () => g();`,
  "uses-net-and-more.ts": `import { g } from "net"; export const later = () => g(); console.log(1);`,
  "round.ts": `import { back } from "./round2"; import { g } from "net"; export const there = () => back() + g();`,
  "round2.ts": `import { there } from "./round"; export const back = (): number => there();`,
  "two.js": `const a = require("net"), b = require("both"); exports.a = a; exports.b = b;`,
  "mixed.js": `const a = require("net"), b = fetch("a"); exports.a = a; exports.b = b;`,
  "two.d.ts": `export declare const a: unknown;`,
});
const net = { path: "net", effects: ["network"] };

test.each<[string, object]>([
  [`import { g } from "net"; export { g };`, { allow: [net] }],
  [`import { g } from "net"; export { g };`, { allow: [{ path: "n*", effects: ["network", "random"] }] }],
  [`import { h } from "both"; export { h };`, { allow: [{ path: "both", effects: ["random"] }, { path: "both", effects: ["network"] }] }],
  // Also if another file imports it.
  [`import { later } from "./uses-net"; export { later };`, { allow: [net] }],
  [`import { there } from "./round"; export { there };`, { allow: [net] }],
  // Everything behind an import of a file of your own.
  [`import { later } from "./uses-net-and-more"; export { later };`, { allow: [{ path: "./uses-net-and-more", effects: ["network", "log"] }] }],
  [`import "./style.css";`, { allow: [{ path: "*.css", effects: ["sideEffect"] }] }],
  // Scripts.
  [`console.log(1); import { f } from "loud"; f(); declare const x: () => void; x(); import "closed";`, { scripts: [{ path: "main.ts" }] }],
  [`console.log(1);`, { scripts: [{ path: "./*.ts", effects: ["log"] }] }],
  [`import { later } from "./uses-net-and-more"; later; console.log(1);`, { scripts: [{ path: "main.ts", effects: ["log", "network"] }] }],
  [`import { later } from "./uses-net-and-more"; later; console.log(1);`, { allow: [net], scripts: [{ path: "main.ts", effects: ["log"] }] }],
  [`console.log(Math.random());`, { scripts: [{ path: "main.ts", effects: ["log"] }, { path: "**", effects: ["random"] }] }],
])("accepts %s with %j", async (code, options) => {
  expect(await lint(code, NET, [options])).toEqual([]);
});

test.each<[string, object, string[]]>([
  // The library has another effect than what is accepted.
  [`import { h } from "both"; export { h };`, { allow: [{ path: "both", effects: ["network"] }] }, ["1: imports `both`, which has side effects, according to `effects` in the config (main.ts:1)"]],
  [`import { h } from "both"; export { h };`, { allow: [] }, ["1: imports `both`, which has side effects, according to `effects` in the config (main.ts:1)"]],
  // The same effect from somewhere else.
  [`import { g } from "net"; export { g };\nfetch("a");`, { allow: [net] }, ["2: `fetch` uses the network (main.ts:2)"]],
  [`import { later } from "./uses-net-and-more"; export { later };`, { allow: [net] }, ["1: imports `./uses-net-and-more`, which calls `console.log` (uses-net-and-more.ts:1)"]],
  [`import { a } from "./two"; export { a };`, { allow: [net] }, ["1: imports `./two`, which imports `both`, which has side effects, according to `effects` in the config (two.js:1)"]],
  [`import { a } from "./mixed"; export { a };`, { allow: [net] }, ["1: imports `./mixed`, which calls `fetch` (mixed.js:1)"]],
  // Calling something from the library is not importing it.
  [`import { g } from "net"; export const x = g();`, { allow: [net] }, ["1: No effects are known for `net`. Run `pure-program generate net`. The code here calls `g` (main.ts:1)"]],
  // Nothing says what it does, so there is no telling what would be accepted.
  [`import { f } from "closed"; export { f };`, { allow: [{ path: "closed", effects: ["unknown"] }] }, ["1: No effects are known for `closed`. Run `pure-program generate closed`. The code here imports `closed` (main.ts:1)"]],
  // Scripts.
  [`console.log(Math.random());`, { scripts: [{ path: "main.ts", effects: ["log"] }] }, [`1: \`Math.random\` gives a random value (main.ts:1). The config does not accept \`random\` in this script`]],
  [`console.log(1);`, { scripts: [{ path: "main.ts", effects: [] }] }, [`1: \`console.log\` writes to the console (main.ts:1). The config does not accept \`log\` in this script`]],
  [`console.log(1);`, { scripts: [{ path: "src/main.ts" }] }, ["1: `console.log` writes to the console (main.ts:1)"]],
  // What a script does still counts for a file that imports it.
  [`import { later } from "./uses-net-and-more"; export { later };`, { scripts: [{ path: "uses-net-and-more.ts" }], allow: [net] }, ["1: imports `./uses-net-and-more`, which calls `console.log` (uses-net-and-more.ts:1)"]],
])("reports %s with %j", async (code, options, problems) => {
  expect(await lint(code, NET, [options])).toEqual(problems);
});

const MOVE = "Importing a file should only define things. Move this into a function, and call it where it is needed";
const ACCEPT = "Import it in the file that starts the program instead, or accept it in the config: add";

test.each<[string, string]>([
  [`const setUp = () => { console.log(1); };\nsetUp();`, `\`setUp\` runs as soon as this file is imported, and it calls \`console.log\` (main.ts:1). ${MOVE}`],
  [`document.title = "a";`, `This runs as soon as the file is imported, and it assigns to \`document.title\` (main.ts:1). ${MOVE}`],
  // The callback runs later.
  [`addEventListener("load", () => { document.title = "a"; });`, `This runs as soon as the file is imported, and it assigns to \`document.title\` (main.ts:1). ${MOVE}`],
  [`const page = import("./pure");`, `This runs as soon as the file is imported, and it loads a module with \`import()\` (main.ts:1). ${MOVE.replace("function,", 'function, such as `() => import("./module.js")`,')}`],
  [`import "./impure";`, `Importing this file also imports \`./impure\`, which calls \`Date.now\` (impure.ts:1). ${MOVE.replace("this", "that code")}`],
  [`import "./a.css";`, `Importing this file also imports the styles in \`./a.css\` (main.ts:1). ${ACCEPT} \`{ path: "./a.css", effects: ["sideEffect"] }\` to \`allow\` of \`pure-modules\``],
  // All effects of the library, unless another file imports it.
  [`import { h } from "both"; export { h };`, `Importing this file also imports \`both\`, which has side effects, according to \`effects\` in the config (main.ts:1). ${ACCEPT} \`{ path: "both", effects: ["network", "random"] }\` to \`allow\` of \`pure-modules\``],
  [`import { a } from "./two"; export { a };`, `Importing this file also imports \`./two\`, which imports \`net\`, which has side effects, according to \`effects\` in the config (two.js:1). ${ACCEPT} \`{ path: "net", effects: ["network"] }\` to \`allow\` of \`pure-modules\``],
])("explains %s, and says what to do", async (code, message) => {
  expect(await lint(code, NET, [], (message) => message)).toEqual([`${code.split("\n").length}: ${message}`]);
});

test.each<[object, string]>([
  [{ allow: [{ path: "net", effects: ["netwrok"] }] }, `"netwrok", but nothing in the settings has it`],
  [{ scripts: [{ path: "main.ts", effects: ["netwrok"] }] }, `"netwrok", but nothing in the settings has it`],
  [{ allow: [{ path: "net" }] }, "effects"],
  [{ allow: { net: ["network"] } }, "a"],
  [{ scripts: [{ file: "main.ts" }] }, "file"],
  [{ script: [] }, "script"],
])("does not accept a mistake in %j", async (options, message) => {
  await expect(lint("export {};", NET, [options])).rejects.toThrow(message);
});
