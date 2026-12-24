/** `effects` can name a `.d.pts` file, which counts as much as the same declarations in the config. */
import { describe, expect, test } from "vitest";
import { createRepo, library } from "./repo.js";

const setup = `import { each, load, withLock } from "box"; const log = () => { console.log(1); }; const data = { n: 1 }; export { data, each, load, log, withLock };\n`;
const createBox = () =>
  createRepo({
    "package.json": { name: "app", dependencies: { box: "1.0.0" } },
    ...library("box", "1.0.0", {
      "index.js": "export const load = () => 1; export const each = (f) => f(); export const withLock = (f) => f(() => {});",
      "index.d.ts": `export declare const load: (id: object) => number; export declare const each: (visit: () => void) => void; export declare const withLock: (run: (release: () => void) => void) => void;`,
    }),
  });

/** A complete description of a function without effects. */
const NONE = "effects: [], throws: false, mutates: []";

const repo = createBox();

/** What is reported for code that uses `box` with these effects. */
const problems = (code: string, effects: unknown): Promise<string[]> => {
  repo.write({ "src/main.ts": setup + code });
  return repo.lint("src/main.ts", { effects });
};
const box = (functions: string): string => `module "box" ⊨ { import: { effects: [] } } {\n${functions}\n}\n`;

describe("a file", () => {
  test.each<[string, string, string | undefined]>([
    [`load({});`, `load(id) ⊨ { ${NONE} }`, undefined],
    [`load({});`, `load(id) ⊨ { effects: ["network"], throws: false, mutates: [] }`, "load"],
    [`load({});`, `load(id) ⊨ { effects: [], throws: false, mutates: [0] }`, undefined],
    [`load(globalThis);`, `load(id) ⊨ { effects: [], throws: false, mutates: [0] }`, "load"],
    // What is not described stays unknown.
    [`load({});`, `each() ⊨ { ${NONE} }`, "load"],
    [`load({});`, `load(id) ⊨ { effects: [] }`, "load"],
    [`each(log);`, `each(visit ⊨ { runs: "later" }) ⊨ { ${NONE} }`, undefined],
    [`each(log);`, `each(visit ⊨ { runs: "now" }) ⊨ { ${NONE} }`, "console.log"],
    [`each(log);`, `each(visit) ⊨ { ${NONE} }`, "console.log"],
    [`withLock((release) => release());`, `withLock(run: (release: () ⊨ { ${NONE} }) ⊨ { runs: "now" }) ⊨ { ${NONE} }`, undefined],
    [`withLock((release) => release());`, `withLock(run: (release: () ⊨ { effects: ["lock"], throws: false, mutates: [] }) ⊨ { runs: "now" }) ⊨ { ${NONE} }`, "lock"],
    [`withLock((release) => release());`, `withLock(run: (release) ⊨ { runs: "now" }) ⊨ { ${NONE} }`, "release"],
  ])("for %s with %s", async (code, functions, expected) => {
    repo.write({ "box.d.pts": box(functions) });
    const found = await problems(code, "box.d.pts");
    if (expected === undefined) expect(found).toEqual([]);
    else expect(found.join("\n")).toContain(expected);
  }, 60_000);

  test.each([
    [`load() ⊨ { effect: [] }`, "effect is missing or not valid in the entry for load"],
    [`load() ⊨ { effects: [], total: true }`, "total is missing or not valid in the entry for load"],
    [`load() ⊨ { effects: ["unknow"] }`, "effects is missing or not valid"],
    [`load() => ()`, "returns is missing or not valid"],
    [`other() ⊨ { effects: [] }`, "does not exist"],
    [`load(a, b ⊨ { runs: "now" }) ⊨ { effects: [] }`, "`params.1` does not exist"],
    [`load() ⊨ { effects: [ }`, "box.d.pts:2:23: A value was expected"],
  ])("with a mistake: %s", async (functions, message) => {
    repo.write({ "box.d.pts": box(functions) });
    await expect(problems(`load({});`, "box.d.pts")).rejects.toThrow(message);
  }, 60_000);

  test("has to exist, and to be a .d.pts file", async () => {
    await expect(problems("", "other.d.pts")).rejects.toThrow(`names the file "other.d.pts", which does not exist`);
    await expect(problems("", "package.json")).rejects.toThrow("only a .d.pts file can be named");
    await expect(problems("", [3])).rejects.toThrow("or name a .d.pts file");
  }, 60_000);
});

test("of a list, the last one counts", async () => {
  repo.write({ "good.d.pts": box(`load() ⊨ { ${NONE} }`), "bad.d.pts": box(`load() ⊨ { effects: ["network"], throws: false, mutates: [] }`), "none.d.pts": `module "box" ⊨ false` });
  expect(await problems(`load({});`, ["bad.d.pts", "good.d.pts"])).toEqual([]);
  expect(await problems(`load({});`, ["good.d.pts", "bad.d.pts"])).not.toEqual([]);
  expect(await problems(`load({});`, ["good.d.pts", "none.d.pts"])).not.toEqual([]);
  expect(await problems(`load({});`, ["good.d.pts", { box: { functions: { load: { effects: ["network"] } } } }])).not.toEqual([]);
}, 60_000);

test("the functions of JavaScript can be in several files", async () => {
  repo.write({ "a.d.pts": `globals { Date.now() ⊨ { effects: [] } }`, "b.d.pts": `globals { Math.random() ⊨ { effects: [] } }` });
  const effects = [{ box: { import: { effects: [] } } }, "a.d.pts", "b.d.pts"];
  expect(await problems(`Date.now(); Math.random();`, effects)).toEqual([]);
  expect(await problems(`Date.now(); log();`, effects)).not.toEqual([]);
}, 60_000);

test("a library cannot vouch for itself with a file that nobody named", async () => {
  repo.write({ "node_modules/box/index.d.pts": box(`* () ⊨ { ${NONE} }`), "index.d.pts": box(`* () ⊨ { ${NONE} }`) });
  expect(await problems(`load({});`, {})).not.toEqual([]);
}, 60_000);

test("the config names a file from its own folder, and a change to it is noticed", async () => {
  const repo = createBox();
  repo.write({ "src/main.ts": `${setup}load({});`, "pure-program.config.ts": `export default { effects: "./declared/box.d.pts" };`, "declared/box.d.pts": box(`load() ⊨ { effects: ["network"], throws: false, mutates: [] }`) });
  expect(await repo.lint("src/main.ts")).not.toEqual([]);
  repo.write({ "declared/box.d.pts": box(`load() ⊨ { ${NONE} }`) });
  expect(await repo.lint("src/main.ts")).toEqual([]);
}, 60_000);

describe("convert", () => {
  test("writes generated files as signatures, with the names from the types, and back", async () => {
    const repo = createBox();
    repo.generate("box");
    const code = `${setup}load({}); each(() => {});`;
    repo.write({ "src/main.ts": code });
    expect(await repo.lint("src/main.ts")).toEqual([]);

    expect(repo.run(["convert", "effects/index.ts"])).toEqual({ code: 0, output: "Wrote effects/index.d.pts" });
    const text = repo.read("effects/index.d.pts");
    expect(text).toContain("load(id");
    expect(text).toContain("withLock(run: (release");
    repo.write({ "pure-program.config.ts": `export default { effects: "effects/index.d.pts" };` });
    expect(await repo.lint("src/main.ts")).toEqual([]);
    repo.write({ "src/main.ts": `${setup}each(log);` });
    expect(await repo.lint("src/main.ts")).not.toEqual([]);

    expect(repo.run(["convert", "effects/index.d.pts", "--out", "all.json"]).code).toBe(0);
    expect(repo.run(["convert", "all.json"]).code).toBe(0);
    expect(repo.read("all.d.pts")).toBe(text);
    expect(Object.keys(repo.json("all.json").box.functions)).toEqual(["each", "load", "withLock"]);
  }, 60_000);

  test("does not write over a file, or write a mistake", () => {
    repo.write({ "mine.json": { box: { functions: { load: { effects: [] } } } }, "mine.d.pts": "// Mine", "wrong.json": { box: { functions: { load: { effect: [] } } } } });
    expect(repo.run(["convert", "mine.json"])).toMatchObject({ code: 1, output: expect.stringContaining("exists already") });
    expect(repo.read("mine.d.pts")).toBe("// Mine");
    expect(repo.run(["convert", "wrong.json"])).toMatchObject({ code: 1, output: expect.stringContaining("effect is missing or not valid") });
    expect(repo.run(["convert", "other.json"])).toMatchObject({ code: 1, output: "Error: other.json does not exist" });
    expect(repo.run(["convert", "mine.json", "--out", "x.ts"]).code).toBe(1);
    expect(repo.run(["convert"]).code).toBe(1);
  });
});
