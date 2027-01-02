/** Effect files that a package names in its own `exports`. They count in the same way in the repository and from npm. */
import { cpSync, existsSync, readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import { createRepo, library, type Files } from "./repo.js";

const isChecker = process.env["CHECKER"] !== undefined;
const { check: checkFolder } = isChecker ? await import("../src/check.js") : { check: undefined };
const testCheck = test.runIf(isChecker);

const conditions = (name: string) => ({ types: `./dist/${name}.d.ts`, effects: `./dist/${name}.effects.json`, default: `./dist/${name}.js` });
const FILE = "dist/index.effects.json";

const dates: Files = {
  "packages/dates/package.json": { name: "dates", version: "1.0.0", type: "module", exports: { ".": conditions("index"), "./clock": conditions("clock") }, dependencies: { math: "1.0.0" } },
  "packages/dates/tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, types: [], rootDir: "src", outDir: "dist" }, include: ["src"] },
  "packages/dates/src/index.ts": `import { half } from "math"; export const day = (time: number) => half(time); export const first = (list: string[]): unknown => JSON.parse(list[0]!);`,
  "packages/dates/src/clock.ts": `export const now = () => Date.now();`,
  "packages/dates/dist/index.js": `import { half } from "math"; export const day = (time) => half(time); export const first = (list) => JSON.parse(list[0]);`,
  "packages/dates/dist/index.d.ts": `export declare const day: (time: number) => number; export declare const first: (list: string[]) => unknown;`,
  "packages/dates/dist/clock.js": `export const now = () => Date.now();`,
  "packages/dates/dist/clock.d.ts": `export declare const now: () => number;`,
  ...library("math", "1.0.0", { "index.js": `export const half = (n) => n / 2;`, "index.d.ts": `export declare const half: (n: number) => number;` }),
};

const USES = `import { day } from "dates";\nimport { now } from "dates/clock";\nday(1);\nnow();`;

const config = (rest: string): Files => ({ "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, ${rest} };` });
const CHECKED = config(`check: [{ rules: { "pure-modules": {}, correctness: false, "no-wrong-effects": true } }]`);

const createMonorepo = (place: string, files: Files = {}) => {
  const repo = createRepo({ "package.json": { name: "repo", private: true, workspaces: ["packages/*"], dependencies: { dates: "1.0.0" } }, "src/main.ts": USES, ...dates, ...files });
  const isInRepo = place === "in the repository";
  const folder = isInRepo ? "packages/dates" : "node_modules/dates";
  return {
    ...repo,
    /** Builds the package, changes files in it that are built, and installs it. */
    install: (built: Files = {}): void => {
      expect(repo.run(["generate", "."], "packages/dates")).toMatchObject({ code: 0 });
      if (isInRepo) repo.link("dates", "packages/dates");
      else {
        cpSync(join(repo.root, "packages/dates"), join(repo.root, folder), { recursive: true });
        // `files` in the package.json of most packages leaves out the source.
        rmSync(join(repo.root, folder, "src"), { recursive: true });
        rmSync(join(repo.root, "packages"), { recursive: true });
      }
      repo.write(Object.fromEntries(Object.entries(built).map(([path, content]) => [`${folder}/${path}`, content])));
    },
    /** A file of the installed package. */
    installed: (path: string) => repo.json(`${folder}/${path}`),
    check: (...args: string[]): string => {
      let output = "";
      checkFolder!(args, repo.root, (text) => (output += text));
      return output;
    },
  };
};

describe.each(["in the repository", "from npm"])("%s", (place) => {
  test("nothing else has to describe the package", async () => {
    const repo = createMonorepo(place);
    repo.install();
    expect((await repo.lint("src/main.ts")).map((problem) => lineOf(problem))).toEqual(["4"]);
  });

  test("a file that another version made does not count", async () => {
    const repo = createMonorepo(place);
    repo.install();
    const path = `${place === "from npm" ? "node_modules" : "packages"}/dates/${FILE}`;
    repo.write({ [path]: { ...repo.installed(FILE), format: 999, surprise: true } });
    const [first] = await repo.lint("src/main.ts");
    expect(first).toContain("The effect file of `dates` is out of date: it was described by another version of pure-program. Build `dates` again, or run `pure-program generate dates`.");
  });

  test("a change in a library that the package uses makes the file outdated", async () => {
    const repo = createMonorepo(place);
    repo.install();
    repo.write({ "node_modules/math/index.js": `export const half = () => Math.random();` });
    const [first] = await repo.lint("src/main.ts");
    expect(first).toContain("with other files of `math` than those that are installed. Build `dates` again, or run `pure-program generate dates`.");
  });

  testCheck("the code counts if the file does not fit", () => {
    const repo = createMonorepo(place, CHECKED);
    repo.install();
    repo.write({ "node_modules/math/index.js": `export const half = () => Math.random();` });
    const output = repo.check();
    expect(output).toContain("src/main.ts:3:1");
    expect(output).toContain("gives a random value");
    expect(output).not.toContain("out of date");
  });

  testCheck("the file counts where the code says nothing else", () => {
    const repo = createMonorepo(place, CHECKED);
    repo.install();
    const output = repo.check();
    expect(output).not.toContain("no-wrong-effects");
    expect(output).not.toContain("src/main.ts:3");
  });

  const WRONG = { "dist/index.js": `import { half } from "math"; document.title = "dates"; export const day = (time) => half(time) + Math.random(); export const first = () => Math.random();` };

  testCheck("effects that the file leaves out are an error", () => {
    const repo = createMonorepo(place, CHECKED);
    repo.install(WRONG);
    const lines = repo.check().split("\n").filter((line) => line.includes("no-wrong-effects"));
    expect(lines).toEqual([
      expect.stringMatching(/^src\/main\.ts:1:21 The effect file of `dates` is wrong: it does not say that importing it has the effect `.*`, because it .* \(.*dist\/index\.js:1\)\. Until that is corrected in `dates`, describe it in `effects` of the config\. \[no-wrong-effects\]$/),
      "src/main.ts:3:1 The effect file of `dates` is wrong: it does not say that `day` has the effect `random`. Until that is corrected in `dates`, describe it in `effects` of the config. [no-wrong-effects]",
    ]);
    // The second time, this comes from the cache.
    expect(repo.check().split("\n").filter((line) => line.includes("no-wrong-effects"))).toEqual(lines);
    expect(repo.check("--frozen").split("\n").filter((line) => line.includes("no-wrong-effects"))).toEqual(lines);
  });

  testCheck("without that error, only the file counts", () => {
    const repo = createMonorepo(place, config(`check: [{ rules: { "pure-modules": {}, correctness: false } }]`));
    repo.install(WRONG);
    expect(repo.check()).not.toContain("src/main.ts:3");
  });

  testCheck("a correction in the config goes first", () => {
    const repo = createMonorepo(place, { "pure-program.config.ts": CHECKED["pure-program.config.ts"]!.toString().replace("platform: browser", `platform: browser, packages: { dates: { import: { effects: [] }, functions: { day: { effects: ["random"] } } } }`) });
    repo.install(WRONG);
    const output = repo.check();
    expect(output).not.toContain("no-wrong-effects");
    expect(output).toContain("src/main.ts:3:1");
  });

  testCheck("nothing about the package goes under version control", () => {
    const repo = createMonorepo(place, config(`effectsFolder: "./effects", check: [{ rules: { "pure-modules": {}, correctness: false, "no-wrong-effects": true } }]`));
    repo.install(WRONG);
    const output = repo.check();
    expect(output).toContain("no-wrong-effects");
    expect(readdirSync(join(repo.root, "effects")).filter((name) => name.includes("dates"))).toEqual([]);
    const withoutTime = (text: string): string => text.replace(/\(\d.*? s\)/, "");
    expect(withoutTime(repo.check("--frozen"))).toBe(withoutTime(output));
  });

  test("generate leaves the package out", () => {
    const repo = createMonorepo(place);
    repo.install();
    const { code, output } = repo.run(["generate", "--all", "--out", "effects"]);
    expect(code).toBe(0);
    expect(output).not.toContain("dates");
  });
});

const lineOf = (problem: string): string => problem.split(":")[0]!;

const withoutFile = (types: string): Files => ({
  "packages/dates/package.json": { name: "dates", version: "1.0.0", type: "module", exports: { ".": { types, default: "./dist/index.js" } } },
  "packages/dates/dist/index.js": `export const day = (time) => time / 864e5; export const now = () => Date.now(); export class Box { n = 0; add(x) { this.n += x; } roll() { return Math.random(); } }`,
  "packages/dates/dist/index.d.ts": `export declare const day: (time: number) => number; export declare const now: () => number; export declare class Box { n: number; add(x: number): void; roll(): number }`,
  "packages/dates/src/index.ts": `export const day = () => Math.random(); export const now = () => 1; export class Box { add(x: number) { return x; } roll() { return 1; } }`,
  "src/main.ts": `import { Box, day, now } from "dates";\nday(1);\nnow();\nnew Box().add(1);\nnew Box().roll();`,
});
const linesOf = (output: string): string[] => output.split("\n").flatMap((line) => /^src\/main\.ts:(\d+):.*\[pure-modules\]/.exec(line)?.[1] ?? []);

testCheck("a built package without a file is analysed in the repository too", () => {
  const files = withoutFile("./dist/index.d.ts");
  const inRepo = createRepo({ ...dates, ...files, ...config(`effectsFolder: "./effects", check: [{ rules: { "pure-modules": {}, correctness: false } }]`) });
  inRepo.link("dates", "packages/dates");
  const fromNpm = createRepo({ ...CHECKED, "src/main.ts": files["src/main.ts"]!, ...Object.fromEntries(Object.entries(files).map(([path, content]) => [path.replace("packages/", "node_modules/"), content])) });
  const check = (root: string, ...args: string[]): string => {
    let output = "";
    checkFolder!(args, root, (text) => (output += text));
    return output.replace(/\(\d.*? s\)/, "");
  };
  const output = check(inRepo.root);
  expect(linesOf(output)).toEqual(["3", "5"]);
  expect(check(fromNpm.root)).toBe(output);
  // Nobody has to commit anything about it.
  expect(existsSync(join(inRepo.root, "effects"))).toBe(false);
  expect(check(inRepo.root, "--frozen")).toBe(output);
});

testCheck("the source of a package counts if its types lead there", () => {
  const repo = createRepo({ ...dates, ...withoutFile("./src/index.ts"), ...CHECKED });
  repo.link("dates", "packages/dates");
  let output = "";
  checkFolder!([], repo.root, (text) => (output += text));
  expect(linesOf(output)).toEqual(["2"]);
});
