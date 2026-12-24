/** What a person writes in `effects` counts for what it says, and no more. */
import { join, relative } from "node:path";
import { describe, expect, test } from "vitest";
import { withChanges, type Effects } from "../src/index.js";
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
const imports: Effects = { box: { import: "pure" }, "box/sub": { import: "pure" }, old: { import: "pure" } };

/** Whether the code passes with these functions of `box`. */
const isAccepted = async (code: string, functions: object | "pure", key = "box"): Promise<boolean> => {
  repo.write({ "src/main.ts": setup + code });
  const problems = await repo.lint("src/main.ts", { effects: { ...imports, [key]: { import: "pure", functions } } });
  return problems.length === 0;
};

test.each([
  [`keep(one)();`, { keep: "pure" }],
  [`keep(one)(); other();`, "pure"],
  [`other();`, { "*": "pure" }],
  [`set({}, data);`, { set: { effects: [], mutates: [0] } }],
  [`callAll(log);`, { callAll: { effects: [], calls: [] } }],
  [`box.get(); new Box().get();`, { "Box.get": "pure", Box: "pure" }],
  [`other();`, { other: { effects: [], reviewed: "1.0.0" } }],
  [`other();`, { other: { effects: [], reviewed: "*" } }],
])("accepts %s with %j", async (code, functions) => expect(await isAccepted(code, functions)).toBe(true), 60_000);

test.each([
  // What is passed is still checked, also if the entry says other things.
  [`keep(log)();`, { keep: "pure" }],
  [`keep(log)();`, "pure"],
  [`callAll(one, log);`, "pure"],
  [`callAll(one, log);`, { callAll: { effects: ["readsMutable"] } }],
  [`callAll(log);`, { callAll: { effects: [], returns: "new" } }],
  [`callAll(one, log);`, { callAll: { effects: [], calls: [0], rest: 0 } }],
  // Only what is named.
  [`other();`, { keep: "pure" }],
  [`other();`, { "*": "pure", other: { effects: ["sideEffect"] } }],
  [`other();`, { other: { effects: ["unknown"] } }],
  [`box.set();`, { "Box.get": "pure" }],
  [`box.set();`, { set: "pure" }],
  [`parts.set();`, { set: "pure", "Box.set": "pure" }],
  [`sub.keep(one);`, "pure"],
  [`set(globalThis, {});`, { set: { effects: [], mutates: [0] } }],
  // Another version than the one that is installed.
  [`other();`, { other: { effects: [], reviewed: "1.0.1" } }],
  // Something can be put in its place, or in that of a method of a class.
  [`(parts as { set: () => void }).set = log; parts.set();`, { "parts.set": "pure" }],
  [`class Loud extends Box { override get() { console.log(1); return 1; } } const loud: Box = new Loud(); loud.get();`, { Box: "pure", "Box.get": "pure" }],
])("reports %s with %j", async (code, functions) => expect(await isAccepted(code, functions)).toBe(false), 60_000);

test("another import path has functions of its own", async () => {
  expect(await isAccepted(`sub.keep(one);`, { keep: "pure" }, "box/sub")).toBe(true);
  expect(await isAccepted(`keep(one);`, "pure", "box/sub")).toBe(false);
  expect(await isAccepted(`declare const item: sub.Sub; item.get();`, { "Sub.get": "pure" }, "box/sub")).toBe(true);
  expect(await isAccepted(`box.get();`, "pure", "box/sub")).toBe(false);
}, 60_000);

test("a CommonJS module has the same functions with and without `default`", async () => {
  expect(await isAccepted(`old.one();`, { one: "pure" }, "old")).toBe(true);
  expect(await isAccepted(`old.one();`, { "default.one": "pure" }, "old")).toBe(true);
  expect(await isAccepted(`old.two();`, { one: "pure" }, "old")).toBe(false);
}, 60_000);

test("the version of the whole declaration has to fit too", async () => {
  repo.write({ "src/main.ts": `import { other } from "box"; other();` });
  const lint = (version: string) => repo.lint("src/main.ts", { effects: { box: { version, import: "pure", functions: { other: "pure" } } } });
  expect(await lint("1.0.0")).toEqual([]);
  expect(await lint("2.0.0")).toEqual([expect.stringContaining("imports `box`, which was reviewed for another version than 1.0.0"), expect.stringContaining("calls `other`, which was reviewed for another version")]);
}, 60_000);

test("a file of the project can be trusted, but not what is passed to it", async () => {
  const effects = { ...imports, "src/other.ts": { functions: { memo: "pure" } } };
  repo.write({ "src/main.ts": `${setup}memo(one)();\nmemo(log)();` });
  expect((await repo.lint("src/main.ts", { effects })).map((problem) => problem[0])).toEqual(["3"]);
}, 60_000);

describe("withChanges", () => {
  const made = { package: "box", version: "1.0.0", import: { effects: ["sideEffect"], hidden: ["toString"] }, functions: { a: { effects: ["unknown"] }, b: "pure" } } as const;

  test("changes some functions, and keeps the rest", () => {
    expect(withChanges(made, { functions: { a: "pure", c: { effects: [], mutates: [0], reviewed: "1.0.0" } } })).toEqual({
      ...made,
      functions: { a: { effects: [], reviewed: "*" }, b: "pure", c: { effects: [], mutates: [0], reviewed: "1.0.0" } },
    });
    expect(withChanges(made, { import: "pure" })).toEqual({ ...made, import: { effects: [], hidden: ["toString"], reviewed: "*" } });
    expect(withChanges("pure", { functions: { a: { effects: ["sideEffect"] } } })).toEqual({ import: "pure", functions: { "*": "pure", a: { effects: ["sideEffect"], reviewed: "*" } } });
  });

  test("the changes count in a file that was made", async () => {
    repo.generate("box", "box/sub", "old");
    repo.link("pure-program", relative(repo.root, join(import.meta.dirname, "..")));
    repo.write({
      "src/main.ts": `import { other } from "box"; other();`,
    });
    expect(await repo.lint("src/main.ts")).toHaveLength(1);
    repo.write({ "pure-program.config.ts": `import effects from "./effects/index.js"; import { withChanges } from "pure-program"; export default { effects: { ...effects, box: withChanges(effects.box, { functions: { other: "pure" } }) } };` });
    expect(await repo.lint("src/main.ts")).toEqual([]);
  }, 60_000);
});
