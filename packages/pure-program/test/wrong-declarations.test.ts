/** Finds what the `.d.ts` files of libraries say and that is not true, where code uses it. */
import { expect, test as testAlways } from "vitest";
import { createRepo as create, library, type Files } from "./repo.js";

// TypeScript 7 is needed for this, which the other half of the tests does not have.
const isChecker = process.env["CHECKER"] !== undefined;
const { check: checkFolder } = isChecker ? await import("../src/check.js") : { check: undefined };
const test = testAlways.runIf(isChecker);

const createRepo = (files: Files) => {
  const repo = create(files);
  const check = (...args: string[]): { code: number; output: string } => {
    let output = "";
    const code = checkFolder!(args, repo.root, (text) => (output += text));
    return { code, output };
  };
  return { ...repo, check };
};

const RULE = "no-wrong-declaration";
const FOUND = "node_modules/.cache/pure-program/declarations/lib.json";
const only = { "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, check: [{ rules: { correctness: false, "${RULE}": true } }] };` };

interface Mistake {
  name: string;
  problem: string;
}

/** Everything that is wrong in a library with this code and these declarations. */
const mistakesIn = (code: string, declarations: string, files: Files = {}, extra: object = {}): string[] => {
  const repo = createRepo({
    ...only,
    "src/index.ts": `import * as lib from "lib"; export const all = "no use of it";`,
    ...library("lib", "1.0.0", { "index.js": code, "index.d.ts": declarations, ...files }, extra),
  });
  repo.check();
  return (repo.json(FOUND).mistakes as Mistake[]).map(({ name, problem }) => `\`${name}\` ${problem}`);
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

/** What a check reports about code. */
const errorsIn = (code: string, files: Files, args: string[] = []): string[] => {
  const { output } = createRepo({ ...only, "src/index.ts": code, ...files }).check(...args);
  return output.split("\n").filter((line) => line.startsWith("src/"));
};
/** The names and places of those errors. */
const usesIn = (code: string, files: Files): string[] =>
  errorsIn(code, files).map((line) => line.replace(/^src\/index\.ts:(\S+) The declarations of \S+ are wrong: `(.*?)` .*/, "$1 $2"));

const wrong = library("lib", "1.0.0", {
  "index.js": `export const a = 1; export const size = "1"; export class Box { open() {} } export const make = () => ({ x: 1 }); export default () => "1";`,
  "index.d.ts": `export declare const a: number;
export declare const size: number;
export declare class Box { open(): void; close(): void }
export declare const make: () => { x: number; y: number };
export declare class Gone { a: 1 }
export default function count(): number;`,
});

test.each<[name: string, code: string, uses: string[]]>([
  ["a named import", `import { a, size } from "lib"; export const all = [a, size];`, ["1:55 size"]],
  ["another name", `import { size as width } from "lib"; export const all = [width];`, ["1:58 size"]],
  ["a default import", `import number from "lib"; export const all = number();`, ["1:46 default()"]],
  ["a namespace", `import * as lib from "lib"; export const all = lib.size;`, ["1:52 size"]],
  ["a destructured namespace", `import * as lib from "lib"; export const { size: width } = lib;`, ["1:44 size"]],
  ["a dynamic import", `export const load = async () => (await import("lib")).size;`, ["1:55 size"]],
  ["a method", `import { Box } from "lib"; const box = new Box(); box.open(); box.close();`, ["1:67 new Box().close"]],
  ["a member of a result", `import { make } from "lib"; export const all = [make().x, make().y];`, ["1:66 make().y"]],
  ["a class", `import { Gone } from "lib"; export class Own extends Gone {}`, ["1:54 Gone"]],
  ["the first of several uses", `import { size } from "lib"; export const all = [size, size];`, ["1:49 size"]],
])("reports the use of %s", (_, code, uses) => {
  expect(usesIn(code, wrong)).toEqual(uses);
});

test("reports a use in a file that does not import the library", () => {
  const files = { ...wrong, "src/box.ts": `import { Box } from "lib"; export const box = new Box();` };
  expect(usesIn(`import { box } from "./box"; box.close();`, files)).toEqual(["1:34 new Box().close"]);
});

test.each([
  ["what is right", `import { a, Box, make } from "lib"; new Box().open(); export const all = [a, make().x];`],
  ["an import that nothing uses", `import { size } from "lib"; export {};`],
  ["a type", `import { Gone } from "lib"; export type Own = Gone; export const read = (gone: Gone): 1 => gone.a;`],
  ["an import of types", `import type { Gone } from "lib"; export interface Own extends Gone { b: 1 }`],
  ["something else with the same name", `import { a } from "lib"; const size = 1; export const all = { a, size, close: size };`],
])("does not report %s", (_, code) => {
  expect(usesIn(code, wrong)).toEqual([]);
});

const use = `import { size } from "lib"; export const all = size;`;
const message = "The declarations of lib are wrong: `size` is declared as `number`, but the code gives a string. This is about the production build for the platform browser. See lib/index.d.ts:2:22 and lib/index.js:1:34.";

test("says what is wrong, and where", () => {
  expect(errorsIn(use, wrong)).toEqual([`src/index.ts:1:48 ${message} [${RULE}]`]);
});

test("gives the same answer with the official TypeScript", () => {
  expect(errorsIn(use, wrong, ["--tsc"])).toEqual(errorsIn(use, wrong));
});

test("can be turned off", () => {
  const off = { "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, check: [{ rules: { "${RULE}": false } }] };` };
  const repo = createRepo({ "src/index.ts": use, ...wrong, ...off });
  expect(repo.check()).toMatchObject({ code: 0 });
  expect(() => repo.read(FOUND)).toThrow();
});

test("reads types from DefinitelyTyped", () => {
  const files = library("@scope/lib", "1.0.0", { "index.js": "export const size = 1;" }, { types: undefined });
  const types = library("@types/scope__lib", "1.0.0", { "index.d.ts": "export declare const size: string;" });
  expect(errorsIn(use.replace("lib", "@scope/lib"), { ...files, ...types })).toEqual([expect.stringContaining("See @types/scope__lib/index.d.ts:1:22 and @scope/lib/index.js:1:14.")]);
});

test("compares a library again when its files change", () => {
  const repo = createRepo({ ...only, "src/index.ts": use, ...wrong });
  const check = (): number => repo.check().code;
  expect(check()).toBe(1);
  // With another answer in the file, one can see that it counts.
  repo.write({ [FOUND]: { ...repo.json(FOUND), mistakes: [] } });
  expect(check()).toBe(0);
  repo.write({ "node_modules/lib/index.d.ts": "\nexport declare const size: number;" });
  expect(check()).toBe(1);
  repo.write({ "node_modules/lib/index.d.ts": "export declare const size: string;" });
  expect(check()).toBe(0);
});

test("shows the declaration and the code of the library", () => {
  const repo = createRepo({ ...only, "src/index.ts": use, ...wrong });
  const { output } = repo.check("--pretty");
  const plain = output.replace(/\x1b\[\d+m/g, "");
  expect(plain).toContain("error no-wrong-declaration: The declarations of lib are wrong: `size` is declared as `number`, but the code gives a string.\n");
  expect(plain).toMatch(/node_modules\/lib\/index\.d\.ts:2:22\n.*size.*\n +~+\n +The declaration is here\./);
  expect(plain).toMatch(/node_modules\/lib\/index\.js:1:34\n.*\n +~+\n +The code is here\./);
});

test("with a folder in the config and `--frozen`, someone has to commit the results", () => {
  const config = { "pure-program.config.ts": only["pure-program.config.ts"].replace("{ effects", `{ effectsFolder: "./effects", effects`) };
  const repo = createRepo({ ...config, "src/index.ts": use, ...wrong });
  const advice = "The declarations of `lib` were not compared with its code. Run `pure-program check` without `--frozen`, and commit what it writes.";
  expect(repo.check("--frozen").output).toContain(`src/index.ts:1:22 ${advice} [${RULE}]`);
  repo.check();
  expect(repo.json("effects/declarations/lib.json").files).toEqual(["index.d.ts", "index.js"]);
  expect(repo.check("--frozen").output).toContain(message);
});

test("without a folder, `--frozen` compares but writes nothing", () => {
  const repo = createRepo({ ...only, "src/index.ts": use, ...wrong });
  expect(repo.check("--frozen").output).toContain(message);
  expect(() => repo.read(FOUND)).toThrow();
});

test.each([`throw new Error("only for tests"); export const a = 1;`, `(() => { throw new Error("only for tests"); module.exports = { a: 1 }; })();`])("skips a library that cannot be imported: %s", (code) => {
  expect(mistakesIn(code, "export declare const b: number;", {}, code.startsWith("(") ? commonJs : {})).toEqual([]);
});
