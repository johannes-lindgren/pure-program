/** What a person writes in `effects` counts for what it says, and no more. */
import { join, relative } from "node:path";
import { describe, expect, test } from "vitest";
import { mutates, param, withChanges, type PackageEffects } from "../src/index.js";
import { createRepo, library } from "./repo.js";

const repo = createRepo({
  "package.json": { name: "app", dependencies: { box: "1.0.0" } },
  "src/other.ts": `export const memo = <T>(f: T): T => f; export const log = () => { console.log(1); };`,
  "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, esModuleInterop: true, types: [] }, include: ["src"] },
  ...library(
    "box",
    "1.0.0",
    {
      "index.js": "",
      "index.d.ts": `export declare const keep: (f: () => void) => () => void; export declare const set: (a: object, b: object) => void; export declare const other: () => void;
        export declare class Box { get(): number; set(): void } export declare const box: Box; export declare const parts: { set(): void }; export declare const callAll: (...fs: (() => void)[]) => void;`,
      "sub.js": "",
      "sub.d.ts": `export declare const keep: (f: () => void) => () => void; export declare class Sub { get(): number }`,
    },
    { exports: { ".": { types: "./index.d.ts", default: "./index.js" }, "./sub": { types: "./sub.d.ts", default: "./sub.js" } } },
  ),
  "node_modules/old/package.json": { name: "old", version: "1.0.0", main: "index.js", types: "index.d.ts" },
  "node_modules/old/index.js": "",
  "node_modules/old/index.d.ts": `declare const old: { one: () => number; two: () => number }; export = old;`,
});

const setup = `import { box, Box, callAll, keep, other, parts, set } from "box"; import * as sub from "box/sub"; import old from "old"; import { memo } from "./other"; const log = () => { console.log(1); }; const one = () => {}; const data = { n: 1 }; export { data, box, Box, callAll, keep, log, memo, old, one, other, parts, set, sub };\n`;
const imports: PackageEffects = { box: { import: { effects: [] } }, "box/sub": { import: { effects: [] } }, old: { import: { effects: [] } } };

/** Whether the code passes with these functions of `box`. */
const isAccepted = async (code: string, functions: object, key = "box"): Promise<boolean> => {
  repo.write({ "src/main.ts": setup + code });
  const problems = await repo.lint("src/main.ts", { effects: { packages: { ...imports, [key]: { import: { effects: [] }, functions } } } });
  return problems.length === 0;
};

test.each([
  [`keep(one)();`, { keep: { effects: [], returns: { effects: [], keeps: [0] } } }],
  [`keep(one)(); other();`, { "*": { effects: [], returns: { effects: [], keeps: [0] } } }],
  [`other();`, { "*": { effects: [] } }],
  [`set({}, data);`, { set: { effects: [mutates(param(0))] } }],
  [`callAll(log);`, { callAll: { effects: [], params: { "*": { runs: "later" } } } }],
  [`box.get(); new Box().get();`, { "Box.get": { effects: [] }, Box: { effects: [] } }],
  [`other();`, { other: { effects: [], reviewed: "1.0.0" } }],
  [`other();`, { other: { effects: [], reviewed: "*" } }],
])("accepts %s with %j", async (code, functions) => expect(await isAccepted(code, functions)).toBe(true), 60_000);

test.each([
  // What is passed is still checked, also if the entry says other things.
  [`keep(log)();`, { keep: { effects: [], returns: { effects: [], keeps: [0] } } }],
  [`keep(log)();`, { "*": { effects: [], returns: { effects: [], keeps: [0] } } }],
  [`callAll(one, log);`, { "*": { effects: [] } }],
  [`callAll(one, log);`, { callAll: { effects: ["readsMutable"] } }],
  [`callAll(log);`, { callAll: { effects: [], returns: "new" } }],
  [`callAll(one, log);`, { callAll: { effects: [], params: { 0: { runs: "now" } }, rest: 0 } }],
  // Only what is named.
  [`other();`, { keep: { effects: [] } }],
  [`other();`, { "*": { effects: [] }, other: { effects: ["sideEffect"] } }],
  [`other();`, { other: { effects: ["unknown"] } }],
  [`box.set();`, { "Box.get": { effects: [] } }],
  [`box.set();`, { set: { effects: [] } }],
  [`parts.set();`, { set: { effects: [] }, "Box.set": { effects: [] } }],
  [`sub.keep(one);`, { "*": { effects: [] } }],
  [`set(globalThis, {});`, { set: { effects: [mutates(param(0))] } }],
  // Another version than the one that is installed.
  [`other();`, { other: { effects: [], reviewed: "1.0.1" } }],
  // Something can be put in its place, or in that of a method of a class.
  [`(parts as { set: () => void }).set = log; parts.set();`, { "parts.set": { effects: [] } }],
  [`class Loud extends Box { override get() { console.log(1); return 1; } } const loud: Box = new Loud(); loud.get();`, { Box: { effects: [] }, "Box.get": { effects: [] } }],
])("reports %s with %j", async (code, functions) => expect(await isAccepted(code, functions)).toBe(false), 60_000);

test("another import path has functions of its own", async () => {
  expect(await isAccepted(`sub.keep(one);`, { keep: { effects: [] } }, "box/sub")).toBe(true);
  expect(await isAccepted(`keep(one);`, { "*": { effects: [] } }, "box/sub")).toBe(false);
  expect(await isAccepted(`declare const item: sub.Sub; item.get();`, { "Sub.get": { effects: [] } }, "box/sub")).toBe(true);
  expect(await isAccepted(`box.get();`, { "*": { effects: [] } }, "box/sub")).toBe(false);
}, 60_000);

test("a CommonJS module has the same functions with and without `default`", async () => {
  expect(await isAccepted(`old.one();`, { one: { effects: [] } }, "old")).toBe(true);
  expect(await isAccepted(`old.one();`, { "default.one": { effects: [] } }, "old")).toBe(true);
  expect(await isAccepted(`old.two();`, { one: { effects: [] } }, "old")).toBe(false);
}, 60_000);

test("the version of the whole declaration has to fit too", async () => {
  repo.write({ "src/main.ts": `import { other } from "box"; other();` });
  const lint = (version: string) => repo.lint("src/main.ts", { effects: { packages: { box: { version, import: { effects: [] }, functions: { other: { effects: [] } } } } } });
  expect(await lint("1.0.0")).toEqual([]);
  expect(await lint("2.0.0")).toEqual([expect.stringContaining("imports `box`, which was reviewed for another version than 1.0.0"), expect.stringContaining("`other` was reviewed for another version")]);
}, 60_000);

test("a file of the project can be trusted, but not what is passed to it", async () => {
  const effects = { ...imports, "src/other.ts": { functions: { memo: { effects: [] } } } };
  repo.write({ "src/main.ts": `${setup}memo(one)();\nmemo(log)();` });
  expect((await repo.lint("src/main.ts", { effects: { packages: effects } })).map((problem) => problem[0])).toEqual(["3"]);
}, 60_000);

describe("withChanges", () => {
  const made = { package: "box", version: "1.0.0", checker: "0.0.0", import: { effects: ["sideEffect"], hidden: ["toString"] }, functions: { a: { effects: ["unknown"] }, b: { effects: [] } } } as const;

  test("changes some functions, and keeps the rest", () => {
    expect(withChanges(made, { functions: { a: { effects: [] }, c: { effects: [mutates(param(0))], reviewed: "1.0.0" } } })).toEqual({
      ...made,
      functions: { a: { effects: [], reviewed: "*", generated: { effects: ["unknown"] } }, b: { effects: [] }, c: { effects: [mutates(param(0))], reviewed: "1.0.0" } },
    });
    expect(withChanges(made, { import: { effects: [] } })).toEqual({ ...made, import: { effects: [], hidden: ["toString"], reviewed: "*" } });
  });

  test("adds to what was changed before", () => {
    const once = withChanges(made, { functions: { b: { returns: "new" } } });
    expect(withChanges(once, { functions: { b: { effects: [mutates(param(0))] } } }).functions!.b).toEqual({ returns: "new", effects: [mutates(param(0))], reviewed: "*", generated: { effects: [] } });
    const byHand = { functions: { "*": { effects: [] }, b: { returns: "new" } } } as const;
    expect(withChanges(byHand, { functions: { a: { effects: ["log"] }, b: { effects: [] } } })).toEqual({ functions: { "*": { effects: [] }, a: { effects: ["log"], reviewed: "*" }, b: { returns: "new", effects: [], reviewed: "*" } } });
  });

  test("the changes count in a file that was made", async () => {
    repo.generate("box", "box/sub", "old");
    repo.link("pure-program", relative(repo.root, join(import.meta.dirname, "..")));
    repo.write({
      "src/main.ts": `import { other } from "box"; other();`,
    });
    expect(await repo.lint("src/main.ts")).toHaveLength(1);
    repo.write({ "pure-program.config.ts": `import { browser } from "pure-program"; import effects from "./effects/index.json"; import { withChanges } from "pure-program"; export default { effects: { platform: browser, packages: { ...effects, box: withChanges(effects.box, { functions: { other: { effects: [] } } }) } } };` });
    expect(await repo.lint("src/main.ts")).toEqual([]);
  }, 60_000);
});
