/** Effect files for packages of the repository, made by their build. */
import { expect, test } from "vitest";
import { createRepo, library, type Files } from "./repo.js";

const dates: Files = {
  "packages/dates/package.json": {
    name: "dates",
    version: "1.0.0",
    type: "module",
    exports: {
      ".": { types: "./dist/index.d.ts", effects: "./dist/index.effects.json", default: "./dist/index.js" },
      "./clock": { types: "./dist/clock.d.ts", effects: "./dist/clock.effects.json", default: "./dist/clock.js" },
    },
  },
  "packages/dates/tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, types: [], rootDir: "src", outDir: "dist" }, include: ["src"] },
  "packages/dates/src/index.ts": `export const day = (time: number) => Math.floor(time / 864e5); export const each = <T>(list: T[], f: (item: T) => void) => list.forEach(f);`,
  "packages/dates/src/clock.ts": `export const now = () => Date.now();`,
};
const built: Files = {
  "packages/dates/dist/index.js": `export const day = (time) => Math.floor(time / 864e5); export const each = (list, f) => list.forEach(f);`,
  "packages/dates/dist/index.d.ts": `export declare const day: (time: number) => number; export declare const each: <T>(list: T[], f: (item: T) => void) => void;`,
  "packages/dates/dist/clock.js": `export const now = () => Date.now();`,
  "packages/dates/dist/clock.d.ts": `export declare const now: () => number;`,
};

const createMonorepo = () => {
  const repo = createRepo({
    "package.json": { name: "repo", private: true, workspaces: ["packages/*"] },
    "src/main.ts": `import { day, each } from "dates";
import { now } from "dates/clock";
day(1);
each([1], (n) => n + 1);
now();
each([1], (n) => console.log(n));`,
    ...dates,
    ...built,
  });
  repo.link("dates", "packages/dates");
  return repo;
};

test("lint waits for the build, and then uses its files", async () => {
  const repo = createMonorepo();
  expect((await repo.lint("src/main.ts"))[0]).toBe("1: `dates` has no effect file yet. Build `dates` first, or run `pure-program generate dates`. The code here imports `dates` (src/main.ts:1).");

  expect(repo.run(["generate", "."], "packages/dates")).toEqual({
    code: 0,
    output: "Wrote ./dist/index.effects.json, from src/index.ts\nWrote ./dist/clock.effects.json, from src/clock.ts",
  });
  expect((await repo.lint("src/main.ts")).map((problem) => problem.split(":")[0])).toEqual(["5", "6"]);
  // Nothing outside of the package changed.
  expect(repo.json("package.json")).toEqual({ name: "repo", private: true, workspaces: ["packages/*"] });
}, 60_000);

test("reads the source of a package without a build step", async () => {
  const repo = createMonorepo();
  repo.write({ "packages/dates/package.json": { name: "dates", version: "1.0.0", type: "module", exports: { ".": "./src/index.ts", "./clock": "./src/clock.ts" } } });
  expect((await repo.lint("src/main.ts")).map((problem) => problem.split(":")[0])).toEqual(["5", "6"]);
}, 60_000);

test("the folder can be another one", () => {
  const repo = createMonorepo();
  expect(repo.run(["generate", "./packages/dates"])).toMatchObject({ code: 0 });
  expect(repo.json("packages/dates/dist/clock.effects.json").functions.now).toEqual({ effects: ["time"], params: { "*": { runs: "later" } }, returns: "primitive" });
  expect(repo.run(["generate", "."])).toEqual({ code: 1, output: expect.stringContaining('have no "effects"') });
  expect(repo.run(["generate", "./nothing"])).toEqual({ code: 1, output: expect.stringContaining("There is no package.json in ") });
});

test("says which source it looked for", () => {
  const repo = createMonorepo();
  repo.write({ "packages/dates/package.json": { name: "dates", exports: { ".": { effects: "./dist/other.effects.json", default: "./dist/index.js" } } } });
  const { code, output } = repo.run(["generate", "."], "packages/dates");
  expect(code).toBe(1);
  expect(output).toContain(`The source for "." was not found. It is not src/other.ts or src/other.tsx or src/other.mts.`);
  repo.write({ "packages/dates/package.json": { name: "dates", exports: { ".": { source: "./src/index.ts", effects: "./dist/other.effects.json", default: "./dist/index.js" } } } });
  expect(repo.run(["generate", "."], "packages/dates")).toEqual({ code: 0, output: "Wrote ./dist/other.effects.json, from src/index.ts" });
});

test("has to be built again if something changed that the effects depend on", async () => {
  const repo = createMonorepo();
  repo.write({
    "packages/dates/src/index.ts": `import { floor } from "./floor.js"; import { half } from "math"; export const day = (time: number) => half(floor(time / 864e5)); export const each = <T>(list: T[], f: (item: T) => void) => list.forEach(f);`,
    "packages/dates/src/floor.ts": `export const floor = (n: number) => Math.floor(n);`,
    "packages/dates/src/index.test.ts": `import { day } from "./index.js"; day(1);`,
    ...library("math", "1.0.0", { "index.js": `export const half = (n) => n / 2;`, "index.d.ts": `export declare const half: (n: number) => number;` }),
  });
  repo.generate("math");
  const build = (): void => expect(repo.run(["generate", "."], "packages/dates")).toMatchObject({ code: 0 });
  const isOutdated = async (): Promise<boolean> => (await repo.lint("src/main.ts")).some((problem) => problem.includes("The effect file of `dates` is out of date") && problem.includes("Build `dates` again"));
  build();
  expect(Object.keys(repo.json("packages/dates/dist/index.effects.json").files)).toEqual([".", "math"]);
  expect(repo.json("packages/dates/dist/index.effects.json").files["."].names).toEqual(["src/clock.ts", "src/floor.ts", "src/index.ts"]);
  expect(await isOutdated()).toBe(false);

  // Tests are no part of it.
  repo.write({ "packages/dates/src/index.test.ts": "" });
  expect(await isOutdated()).toBe(false);

  repo.write({ "packages/dates/src/floor.ts": `export const floor = (n: number) => n - Date.now();` });
  expect(await isOutdated()).toBe(true);
  build();
  expect(await isOutdated()).toBe(false);

  repo.write({ "node_modules/math/index.js": `export const half = () => Math.random();` });
  expect(await isOutdated()).toBe(true);
}, 60_000);
