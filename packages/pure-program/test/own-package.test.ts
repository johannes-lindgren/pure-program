/** Effect files for packages of the repository, made by their build. */
import { expect, test } from "vitest";
import { createRepo, type Files } from "./repo.js";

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
  expect((await repo.lint("src/main.ts"))[0]).toBe("1: imports `dates`, which has no effect file yet: build `dates` first (src/main.ts:1).");
  // Also if it may analyze libraries: the file can say more than the output of a build.
  expect((await repo.lint("src/main.ts", { maxDependencyDepth: 1 }))[0]).toContain("build `dates` first");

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
  expect(repo.json("packages/dates/dist/clock.effects.json").functions.now).toEqual({ effects: ["time"], callbacks: { "*": { runs: "later" } }, returns: "primitive" });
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
