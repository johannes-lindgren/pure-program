import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import parser from "@typescript-eslint/parser";
import { ESLint, type Linter } from "eslint";
import { afterAll, expect, test } from "vitest";
import { createPurityRule } from "../src/index.js";

const directory = mkdtempSync(join(import.meta.dirname, "tmp-"));
afterAll(() => rmSync(directory, { recursive: true }));

const write = (path: string, content: string): void => {
  mkdirSync(dirname(join(directory, path)), { recursive: true });
  writeFileSync(join(directory, path), content);
};

/** Reports the purity of each function that is called. */
const rule = createPurityRule({
  meta: { type: "problem", messages: { purity: "{{purity}}" }, schema: [] },
  create: (context, purity) => ({
    "CallExpression, NewExpression": (node) =>
      context.report({ node, messageId: "purity", data: { purity: purity.purityOf(node.callee) } }),
  }),
});

/** Reports the effects of each function that is passed to another one. */
const effectsRule = createPurityRule({
  meta: { type: "problem", messages: { effects: "{{effects}}" }, schema: [] },
  create: (context, purity) => ({
    "CallExpression > :function": (node) =>
      context.report({ node, messageId: "effects", data: { effects: purity.effectsOf(node).join() } }),
  }),
});

const lint = async (code: string, settings?: unknown, ruleName = "purity"): Promise<string[]> => {
  write("main.ts", code);
  const eslint = new ESLint({
    cwd: directory,
    overrideConfigFile: true,
    overrideConfig: {
      files: ["**/*.ts"],
      languageOptions: { parser, parserOptions: { project: "./tsconfig.json", tsconfigRootDir: directory } },
      plugins: { custom: { rules: { purity: rule, effects: effectsRule } } },
      rules: { [`custom/${ruleName}`]: "error" },
      ...(settings !== undefined && { settings: { "pure-program": settings } }),
    } as unknown as Linter.Config,
  });
  const [result] = await eslint.lintFiles("main.ts");
  return result!.messages.map(({ message }) => message);
};

write("tsconfig.json", `{ "compilerOptions": { "module": "ESNext", "moduleResolution": "Bundler", "types": [] } }`);
write("other.ts", `export const one = () => 1;`);

const library = `
export declare function add(a: number): number;
export declare const subtract: (a: number) => number;
export declare class Money { constructor(n: number); plus(n: number): Money; static of(n: number): Money; }
export default function main(): number;
`;
write("node_modules/library/index.d.ts", library);
write("node_modules/other-library/index.d.ts", library);
write("node_modules/@types/typed/index.d.ts", `/// <reference path="./more.d.ts" />\nexport = typed; declare const typed: typed.Static; declare namespace typed { interface Static { groupBy(): number } }`);
// Like lodash, it adds to its own module from another file.
write("node_modules/@types/typed/package.json", `{ "name": "@types/typed" }`);
write("node_modules/@types/typed/more.d.ts", `import typed = require("./index"); declare module "./index" { interface Static { sortBy(): number } }`);
write("node_modules/@types/scope__typed/index.d.ts", `export declare function f(): number;`);
write("ambient.d.ts", `declare module "ambient" { export function f(): number; }`);

test("a custom rule can ask about a function in another file", async () => {
  expect(await lint(`import { one } from "./other"; one();`)).toEqual(["pure"]);
});

const imports = `import main, { add, subtract, Money } from "library";`;

test("functions of other packages are unknown by default", async () => {
  expect(await lint(`${imports} add(1); subtract(1);`)).toEqual(["unknown", "unknown"]);
});

test("accepts the listed functions, but no others", async () => {
  const effects = { library: { functions: { add: { effects: [], throws: false, mutates: [] }, default: { effects: [], throws: false, mutates: [] }, "Money.of": { effects: [], throws: false, mutates: [] } } } };
  expect(await lint(`${imports} add(1); main(); Money.of(1); subtract(1); new Money(1);`, { effects })).toEqual([
    "pure",
    "pure",
    "pure",
    "unknown",
    "unknown",
  ]);
});

test("accepts constants, constructors and methods", async () => {
  const effects = { library: { functions: { subtract: { effects: [], throws: false, mutates: [] }, Money: { effects: [], throws: false, mutates: [] }, "Money.plus": { effects: [], throws: false, mutates: [] } } } };
  // From the outside in: the call of `plus`, then `new Money`.
  expect(await lint(`${imports} subtract(1); new Money(1).plus(2);`, { effects })).toEqual(["pure", "pure", "pure"]);
});

test("does not accept a function with the same name in another package", async () => {
  expect(await lint(`import { add } from "other-library"; add(1);`, { effects: { library: { functions: { add: { effects: [], throws: false, mutates: [] } } } } })).toEqual(["unknown"]);
});

test("accepts a whole package", async () => {
  expect(await lint(`${imports} add(1); new Money(1);`, { effects: { library: { import: { effects: [] }, functions: { "*": { effects: [], throws: false, mutates: [] } } } } })).toEqual(["pure", "pure"]);
});

test("finds packages with separate types, and ambient modules", async () => {
  const code = `import typed from "typed"; import { f } from "@scope/typed"; import { f as g } from "ambient"; typed.groupBy(); typed.sortBy(); f(); g();`;
  const effects = { typed: { functions: { groupBy: { effects: [], throws: false, mutates: [] }, "Static.sortBy": { effects: [], throws: false, mutates: [] } } }, "@scope/typed": { functions: { f: { effects: [], throws: false, mutates: [] } } }, ambient: { functions: { f: { effects: [], throws: false, mutates: [] } } } };
  expect(await lint(code, { effects })).toEqual(["pure", "pure", "pure", "pure"]);
});

test("counts a listed function as pure where it is used", async () => {
  const code = `${imports} const f = () => add(1); f(); const g = () => subtract(1); g();`;
  expect(await lint(code, { effects: { library: { functions: { add: { effects: [], throws: false, mutates: [] } } } } })).toEqual(["pure", "pure", "unknown", "unknown"]);
});

test("rejects settings that would have no effect", async () => {
  await expect(lint("", { effects: { library: "add" } })).rejects.toThrow('effects["library"]: it is missing or not valid');
  await expect(lint("", { effects: { library: { functions: { add: "impure" } } } })).rejects.toThrow("in the entry for add");
  await expect(lint("", { pures: {} })).rejects.toThrow('no option "pures"');
  await expect(lint("", { react: "yes" })).rejects.toThrow("true or false");
  await expect(lint("", { reactive: { type: {} } })).rejects.toThrow('no option "type"');
  await expect(lint("", { reactive: { types: { library: "Signal" } } })).rejects.toThrow("list of names");
});

test("recognizes reactive types and functions of a listed library", async () => {
  write(
    "node_modules/signals/index.d.ts",
    `export interface Signal<T> { value: T }
     export interface Other { value: number }
     export declare const signal: <T>(value: T) => Signal<T>;
     export declare const read: <T>(signal: Signal<T>) => T;`,
  );
  const code = `
    import { read, signal, type Other, type Signal } from "signals";
    declare const run: (f: () => unknown) => void;
    const count = signal(1);
    const useCount = (own: Signal<number>, other: Other) => {
      run(() => count.value);
      run(() => own.value);
      run(() => read(count));
      run(() => other.value);
      run(() => { count.value = 2; });
    };
  `;
  const types = { signals: ["Signal"] };
  const functions = { signals: ["read"] };
  const reads = "readsReactive";
  expect(await lint(code, { reactive: { types, functions } }, "effects")).toEqual([
    reads,
    reads,
    reads,
    "",
    "sideEffect,readsReactive",
  ]);
  expect(await lint(code, undefined, "effects")).toEqual([
    "readsMutable",
    "",
    "unknown,readsMutable",
    "",
    "sideEffect",
  ]);
});

// Libraries that have JavaScript next to their declarations.
const declarations = `
export declare function add(a: number): number;
export declare const viaHelper: (a: number) => number;
export declare function log(a: number): number;
export declare function dynamic(a: number): number;
export declare class Point { constructor(x: number); }
declare const _default: typeof add;
export default _default;
`;
write("node_modules/esm/package.json", `{ "name": "esm", "type": "module", "types": "index.d.ts", "main": "index.js" }`);
write("node_modules/esm/index.d.ts", declarations);
write(
  "node_modules/esm/index.js",
  `import { helper } from "./helper.js";
   export function add(a) { return a + 1; }
   var viaHelper = function (a) { return helper(a); };
   export { viaHelper };
   export function log(a) { console.log(a); return a; }
   export function dynamic(a) { return a.method(); }
   export class Point { constructor(x) { this.x = x; } }
   export default add;`,
);
write("node_modules/esm/helper.js", `export const helper = (a) => { let out = []; out.push(a); return out.length; };`);
write("node_modules/cjs/package.json", `{ "name": "cjs", "types": "index.d.ts", "main": "index.js" }`);
write("node_modules/cjs/index.d.ts", `export declare function add(a: number): number; export declare function log(a: number): number;`);
write(
  "node_modules/cjs/index.js",
  `"use strict"; exports.add = add; exports.log = function (a) { console.log(a); return a; }; function add(a) { return a + 1; }`,
);
write("reexport.ts", `export { add as plus } from "esm";`);

test("works out purity from the JavaScript of a library", async () => {
  const code = `import main, { add, viaHelper, log, dynamic, Point } from "esm";
    add(1); viaHelper(1); main(1); log(1); dynamic(1); const f = () => new Point(1); f();`;
  expect(await lint(code, { maxDependencyDepth: 1 })).toEqual(["pure", "pure", "pure", "impure", "unknown", "pure", "pure"]);
  // Without an effect file, a library is unknown unless the settings say to read its code.
  expect(await lint(code)).toEqual(["unknown", "unknown", "unknown", "unknown", "unknown", "unknown", "unknown"]);
});

test("reads CommonJS, namespaces and names that pass through another file", async () => {
  const code = `import { add, log } from "cjs"; import * as esm from "esm"; import { plus } from "./reexport";
    add(1); log(1); esm.add(1); esm.log(1); plus(1);`;
  expect(await lint(code, { maxDependencyDepth: 1 })).toEqual(["pure", "impure", "pure", "impure", "pure"]);
});

test("the settings win over the JavaScript of a library", async () => {
  const code = `import { log, dynamic } from "esm"; log(1); dynamic(1);`;
  expect(await lint(code, { effects: { esm: { import: { effects: [] }, functions: { "*": { effects: [], throws: false, mutates: [] } } } } })).toEqual(["pure", "pure"]);
});
