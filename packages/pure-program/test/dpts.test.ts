/** `effects` can name a `.json` file, which counts as much as the same declarations in the config, and `convert` writes that as a `.d.pts` file for people to read. */
import { describe, expect, test } from "vitest";
import { createRepo, library } from "./repo.js";
import { mutates, param } from "../src/index.js";

const setup = `import { each, load, withLock } from "box"; const log = () => { console.log(1); }; const data = { n: 1 }; export { data, each, load, log, withLock };\n`;
const createBox = () =>
  createRepo({
    "package.json": { name: "app", dependencies: { box: "1.0.0" } },
    ...library("box", "1.0.0", {
      "index.js": "export const load = () => 1; export const each = (f) => f(); export const withLock = (f) => f(() => {});",
      "index.d.ts": `export declare const load: (id: object) => number; export declare const each: (visit: () => void) => void; export declare const withLock: (run: (release: () => void) => void) => void;`,
    }),
  });

const repo = createBox();

/** What is reported for code that uses `box` with these effects. */
const problems = (code: string, effects: unknown): Promise<string[]> => {
  repo.write({ "src/main.ts": setup + code });
  return repo.lint("src/main.ts", { effects });
};
const box = (functions: object): object => ({ box: { import: { effects: [] }, functions } });

describe("a file", () => {
  test.each<[string, object, string | undefined]>([
    [`load({});`, { load: { effects: [] } }, undefined],
    [`load({});`, { load: { effects: ["network"] } }, "load"],
    [`load({});`, { load: { effects: [mutates(param(0))] } }, undefined],
    [`load(globalThis);`, { load: { effects: [mutates(param(0))] } }, "globalThis"],
    // What is not described stays unknown.
    [`load({});`, { each: { effects: [] } }, "load"],
    [`load({});`, { load: { returns: "new" } }, "load"],
    [`each(log);`, { each: { effects: [], params: { 0: { runs: "later" } } } }, undefined],
    [`each(log);`, { each: { effects: [], params: { 0: { runs: "now" } } } }, "console.log"],
    [`each(log);`, { each: { effects: [] } }, "console.log"],
    [`withLock((release) => release());`, { withLock: { effects: [], params: { 0: { runs: "now", params: { 0: { effects: [] } } } } } }, undefined],
    [`withLock((release) => release());`, { withLock: { effects: [], params: { 0: { runs: "now", params: { 0: { effects: ["lock"] } } } } } }, "lock"],
    [`withLock((release) => release());`, { withLock: { effects: [], params: { 0: { runs: "now" } } } }, "release"],
  ])("for %s with %j", async (code, functions, expected) => {
    repo.write({ "box.json": box(functions) });
    const found = await problems(code, "box.json");
    if (expected === undefined) expect(found).toEqual([]);
    else expect(found.join("\n")).toContain(expected);
  }, 60_000);

  test.each<[object, string]>([
    [{ load: { effect: [] } }, "effect is missing or not valid in the entry for load"],
    [{ load: { effects: [], total: true } }, "total is missing or not valid in the entry for load"],
    [{ load: { effects: ["unknow"] } }, "effects is missing or not valid"],
    [{ load: { returns: {} } }, "returns is missing or not valid"],
    [{ other: { effects: [] } }, "does not exist"],
    [{ load: { effects: [], params: { 1: { runs: "now" } } } }, "`params.1` does not exist"],
  ])("with a mistake: %j", async (functions, message) => {
    repo.write({ "box.json": box(functions) });
    await expect(problems(`load({});`, "box.json")).rejects.toThrow(message);
  }, 60_000);

  test("has to exist, and to be a .json file", async () => {
    await expect(problems("", "other.json")).rejects.toThrow(`names the file "other.json", which does not exist`);
    await expect(problems("", "src/main.ts")).rejects.toThrow("only a .json file can be named");
    await expect(problems("", "box.d.pts")).rejects.toThrow("a .d.pts file is only for people to read");
    await expect(problems("", [3])).rejects.toThrow("or name a .json file");
  }, 60_000);
});

test("of a list, the last one counts", async () => {
  repo.write({ "good.json": box({ load: { effects: [] } }), "bad.json": box({ load: { effects: ["network"] } }), "none.json": { box: false } });
  expect(await problems(`load({});`, ["bad.json", "good.json"])).toEqual([]);
  expect(await problems(`load({});`, ["good.json", "bad.json"])).not.toEqual([]);
  expect(await problems(`load({});`, ["good.json", "none.json"])).not.toEqual([]);
  expect(await problems(`load({});`, ["good.json", { box: { functions: { load: { effects: ["network"] } } } }])).not.toEqual([]);
}, 60_000);

test("the functions of JavaScript can be in several files", async () => {
  repo.write({ "a.json": { globals: { "Date.now": { effects: [] } } }, "b.json": { globals: { "Math.random": { effects: [] } } } });
  const effects = [{ box: { import: { effects: [] } } }, "a.json", "b.json"];
  expect(await problems(`Date.now(); Math.random();`, effects)).toEqual([]);
  expect(await problems(`Date.now(); log();`, effects)).not.toEqual([]);
}, 60_000);

test("a library cannot vouch for itself with a file that nobody named", async () => {
  repo.write({ "node_modules/box/index.json": box({ "*": { effects: [] } }), "index.json": box({ "*": { effects: [] } }) });
  expect(await problems(`load({});`, {})).not.toEqual([]);
}, 60_000);

test("the config names a file from its own folder, and a change to it is noticed", async () => {
  const repo = createBox();
  repo.write({ "src/main.ts": `${setup}load({});`, "pure-program.config.ts": `export default { environment: { name: "browser" }, effects: "./declared/box.json" };`, "declared/box.json": box({ load: { effects: ["network"] } }) });
  expect(await repo.lint("src/main.ts")).not.toEqual([]);
  repo.write({ "declared/box.json": box({ load: { effects: [] } }) });
  expect(await repo.lint("src/main.ts")).toEqual([]);
}, 60_000);

describe("convert", () => {
  test("writes generated files as signatures, with the names from the types", () => {
    const repo = createBox();
    repo.generate("box");
    expect(repo.run(["convert", "effects/index.json"])).toEqual({ code: 0, output: "Wrote effects/index.d.pts" });
    const text = repo.read("effects/index.d.pts");
    expect(text).toContain("load(id");
    expect(text).toContain("withLock(run: (release");

    // After a change, it writes over what it wrote.
    const { box, ...others } = repo.json("effects/index.json");
    repo.write({ "effects/index.json": { ...others, box: { ...box, functions: { ...box.functions, load: { effects: ["network"], reviewed: "1.0.0" } } } } });
    expect(repo.run(["convert", "effects/index.json"]).code).toBe(0);
    expect(repo.read("effects/index.d.pts")).toContain(`load(id) ⊨ { effects: ["network"], reviewed: "1.0.0" }`);

    expect(repo.run(["convert", "effects/index.d.pts"])).toMatchObject({ code: 1, output: expect.stringContaining("is only for people to read") });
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
