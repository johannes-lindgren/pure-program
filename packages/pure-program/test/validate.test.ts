/** What `pure-program validate` says about the declarations of libraries. */
import { expect, test } from "vitest";
import { createRepo, library, type Files } from "./repo.js";

/** Validates a library with this code and these declarations, and returns what is wrong. */
const mistakesIn = (code: string, declarations: string, files: Files = {}, extra: object = {}): string[] => {
  const repo = createRepo({
    "package.json": { name: "app", dependencies: { lib: "1.0.0" } },
    "src/index.ts": `import * as lib from "lib"; console.log(lib);`,
    ...library("lib", "1.0.0", { "index.js": code, "index.d.ts": declarations, ...files }, extra),
  });
  const { code: exit, output } = repo.run(["validate"]);
  const mistakes = output.split("\n").filter((line) => line.startsWith("  `"));
  expect(output).toMatch(/^lib 1\.0\.0: \d+ mistake/);
  expect(exit, output).toBe(mistakes.length > 0 ? 1 : 0);
  return mistakes.map((line) => line.trim());
};
const commonJs = { type: "commonjs" };

test.each<[name: string, code: string, declarations: string, mistake: string, files?: Files, extra?: object]>([
  ["a missing export", `export const add = (a, b) => a + b;`, `export declare const add: (a: number, b: number) => number; export declare const subtract: typeof add;`, "`subtract` is declared, but the code does not export it"],
  ["a missing export behind `export *`", `export * from "./more.js";`, `export * from "./more.js";`, "`b` is declared, but the code does not export it", { "more.js": "export const a = 1;", "more.d.ts": "export declare const a: number; export declare const b: number;" }],
  ["a missing export of CommonJS", `exports.a = 1;`, `export declare const a: number; export declare const b: number;`, "`b` is declared, but the code does not export it", {}, commonJs],
  ["a missing export of an object", `module.exports = { a: 1 };`, `export declare const a: number; export declare const b: number;`, "`b` is declared, but the code does not export it", {}, commonJs],
  ["a class that is only a type in the code", `export {}; export const a = 1;`, `export declare const a: number; export declare class Store { open(): void }`, "`Store` is declared, but the code does not export it"],
  ["another kind of value", `export const size = "10";`, `export declare const size: number;`, "`size` is declared as `number`, but the code gives a string"],
  ["an object with `toString` for a string", `export const id = { toString() { console.log("called"); return "1"; } };`, `export declare const id: string;`, "`id` is declared as `string`, but the code gives an object"],
  ["another constant", `export const VERSION = "2.0.0";`, `export declare const VERSION: "1.0.0";`, "`VERSION` is declared as `\"1.0.0\"`, but the code gives `\"2.0.0\"`"],
  ["another result", `export const count = (list) => String(list.length);`, `export declare const count: (list: string[]) => number;`, "`count()` is declared as `number`, but the code gives a string"],
  ["a result in a promise", `export const load = async () => ({ id: "1" });`, `export declare const load: () => { id: string };`, "`load()` is declared as `{ id: string; }`, but the code gives a promise"],
  ["no promise", `export const load = () => ({ id: "1" });`, `export declare const load: () => Promise<{ id: string }>;`, "`load()` is declared as `Promise<{ id: string; }>`, but the code gives no promise"],
  ["items of a list", `export const codes = () => ["1", "2"];`, `export declare const codes: () => number[];`, "`codes()[number]` is declared as `number`, but the code gives a string"],
  ["a result that is always null", `export const find = () => null;`, `export declare const find: () => string;`, "`find()` is declared as `string`, but the code gives null"],
  ["a function without a result", `export const set = (box, value) => { box.value = value; };`, `export declare const set: (box: { value: number }, value: number) => { value: number };`, "`set()` is declared as `{ value: number; }`, but the code gives undefined"],
  ["a missing method", `export class Store { open() {} }`, `export declare class Store { open(): void; close(): void }`, "`new Store().close` is declared, but the code never sets it"],
  ["a missing static method", `export class Store { open() {} }`, `export declare class Store { static of(): Store; open(): void }`, "`Store.of` is declared, but the code never sets it"],
  ["a missing member of an object", `export const api = { open() {} };`, `export declare const api: { open(): void; close(): void };`, "`api.close` is declared, but the code never sets it"],
  ["a missing member of a result", `export const point = (x) => ({ x });`, `export declare const point: (x: number) => { x: number; y: number };`, "`point().y` is declared, but the code never sets it"],
  ["a class that is declared as a function", `export class Store {}`, `export declare function Store(): object;`, "`Store` is declared as a function, but it is a class, so calling it without `new` throws an error"],
  ["a function that is declared as a class", `export const Store = () => ({});`, `export declare class Store {}`, "`Store` is declared as a class, but the code has a function that `new` cannot call"],
  ["a comment that repeats the mistake", `/** @returns {number} */\nexport const size = () => "1";`, `export declare const size: () => number;`, "`size()` is declared as `number`, but the code gives a string"],
])("finds %s", (_, code, declarations, mistake, files, extra) => {
  expect(mistakesIn(code, declarations, files, extra)).toEqual([mistake]);
});

test.each<[name: string, code: string, declarations: string, files?: Files, extra?: object]>([
  ["correct declarations", `export const add = (a, b) => a + b; export class Store { #a = 1; open() { return this; } }`, `export declare const add: (a: number, b: number) => number; export declare class Store { private a; open(): this }`],
  ["what the code does not tell", `export const get = (box) => box.value; export const parse = (text) => JSON.parse(text);`, `export declare const get: (box: { value: string }) => string; export declare const parse: (text: string) => number;`],
  ["exports of types", `export const a = 1;`, `declare class Store {} export type { Store }; export interface Options { a: 1 } export declare const a: number;`],
  ["a const enum", `export const a = 1;`, `export declare const enum Color { Red } export declare const a: number;`],
  ["a namespace with only types", `export const a = 1;`, `export declare namespace Types { interface A { a: 1 } } export declare const a: number;`],
  ["a brand", `export const a = 1;`, `export declare const brand: unique symbol; export declare const a: number;`],
  ["exports that a loop sets", `for (const name of ["a", "b"]) exports[name] = 1;\nexports.c = 1;`, `export declare const a: number; export declare const c: number;`, {}, commonJs],
  ["a script for all kinds of modules", `(function (root, make) { if (typeof define === "function" && define.amd) define([], make); else root.lib = make(); })(this, () => ({ a: 1 }));`, `export declare const a: number;`, {}, commonJs],
  ["exports of a function", `module.exports = open; function open() {}\nmodule.exports.close = () => {};`, `declare function open(): void; declare namespace open { function close(): void } export = open;`, {}, commonJs],
  ["methods that a function adds", `export class Store {} Object.assign(Store.prototype, { open() {} });`, `export declare class Store { open(): void }`],
  ["methods that another file adds", `import { Store } from "./store.js"; import { mix } from "./mix.js"; mix(Store, { open() {} }); export { Store };`, `export declare class Store { open(): void }`, { "store.js": "export class Store {}", "mix.js": "export const mix = (to, methods) => Object.assign(to.prototype, methods);" }],
  ["methods of a base that is not known", `import { Base } from "missing"; export class Store extends Base {}`, `export declare class Store { open(): void }`],
  ["members that are set by name", `export const api = {}; for (const name of ["open"]) api[name] = () => {};`, `export declare const api: { open(): void };`],
  ["a proxy", `export const api = new Proxy({}, { get: () => () => 1 });`, `export declare const api: { open(): number };`],
  ["an object that gets its functions later", `export const api = { open: null }; api.open = () => {};`, `export declare const api: { open: () => void };`],
  ["a field that starts as null", `export class Store { element = null; }`, `export declare class Store { element: { id: string } }`],
  ["a variable that a function inside sets", `export const last = (list) => { let found = null; list.forEach((each) => { found = each; }); return found; };`, `export declare const last: (list: string[]) => string;`],
  ["a constructor that returns something else", `export class Tool { constructor() { return () => 1; } }`, `export declare const Tool: new () => () => number;`],
  ["a method that only throws an error", `export class Shape { area() { throw new Error("abstract"); } name() {} }`, `export declare class Shape { area(): number; name(): string }`],
  ["a parameter with a default", `export const list = (names = "a") => { if (typeof names === "string") names = [names]; return names; }; export const first = ({ size = 1 }) => size;`, `export declare const list: (names?: string | string[]) => string[]; export declare const first: (options: { size?: string }) => string;`],
  ["an optional member", `export const point = (x) => ({ x });`, `export declare const point: (x: number) => { x: number; y?: number };`],
  ["a component of React", `const type = Symbol.for("react.memo"); export const Button = { $$typeof: type, render: () => null };`, `export declare const Button: (props: object) => object;`],
  ["another class with the name `Promise`", `module.exports = Promise; function Promise(run) { this.run = run; }\nPromise.prototype.then = function () {};`, `interface Later { then(): void } declare const Later: { new (run: () => void): Later; prototype: Later }; export = Later;`, {}, commonJs],
  ["the property `default` of an old script", `exports.a = 1; Object.defineProperty(exports, "default", { get() { return { b: 1 }; } });`, `declare const all: { a: number }; export declare const a: number; export default all;`, {}, commonJs],
  ["the property `default` next to `export =`", `exports.a = 1; Object.defineProperty(exports, "default", { get() { return { b: 1 }; } });`, `declare const all: { a: number }; export = all;`, {}, commonJs],
  ["a string with a brand", `export const id = "a";`, `export declare const id: string & { readonly __brand: "Id" };`],
])("accepts %s", (_, code, declarations, files, extra) => {
  expect(mistakesIn(code, declarations, files, extra)).toEqual([]);
});

const wrong = library("lib", "1.0.0", { "index.js": "export const a = 1;\nexport const size = '1';", "index.d.ts": "export declare const a: number;\nexport declare const size: number;" });

test("tells where the mistake is", () => {
  const repo = createRepo({ "package.json": { name: "app" }, ...wrong });
  expect(repo.run(["validate", "lib"])).toEqual({
    code: 1,
    output: ["lib 1.0.0: 1 mistake, and the code says what 2 of 2 exports are", "  `size` is declared as `number`, but the code gives a string", "    declared: lib/index.d.ts:2:22", "    code: lib/index.js:2:14"].join("\n"),
  });
});

test("gives the same answer with the official TypeScript", () => {
  const repo = createRepo({ "package.json": { name: "app" }, ...wrong });
  expect(repo.run(["validate", "lib", "--tsc"])).toEqual(repo.run(["validate", "lib"]));
});

test("reads types from DefinitelyTyped", () => {
  const files = library("@scope/lib", "1.0.0", { "index.js": "export const a = 1;" }, { types: undefined });
  const types = library("@types/scope__lib", "1.0.0", { "index.d.ts": "export declare const a: string;" });
  const { output } = createRepo({ "package.json": { name: "app" }, ...files, ...types }).run(["validate", "@scope/lib"]);
  expect(output).toContain("declared: @types/scope__lib/index.d.ts:1:22");
});

test.each([`throw new Error("only for tests"); export const a = 1;`, `(() => { throw new Error("only for tests"); module.exports = { a: 1 }; })();`])("skips a library that cannot be imported: %s", (code) => {
  const repo = createRepo({ "package.json": { name: "app" }, ...library("lib", "1.0.0", { "index.js": code, "index.d.ts": "export declare const b: number;" }, code.startsWith("(") ? commonJs : {}) });
  expect(repo.run(["validate", "lib"])).toEqual({ code: 0, output: "lib 1.0.0: not compared, because importing it always throws an error" });
});

test("says what it cannot compare", () => {
  const repo = createRepo({ "package.json": { name: "app" }, ...library("lib", "1.0.0", { "index.js": "export const a = 1;" }, { types: undefined }) });
  expect(repo.run(["validate", "lib"])).toEqual({ code: 0, output: "lib 1.0.0: not compared, because it has no declarations" });
  expect(repo.run(["validate", "other"])).toEqual({ code: 1, output: "Error: The JavaScript of other was not found. Is it installed?" });
});
