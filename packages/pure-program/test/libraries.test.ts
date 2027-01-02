/** Effects packages for libraries from npm. */
import { readdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { createRepo, library, type Files } from "./repo.js";

const math: Files = {
  "index.js": `
    import { round } from "rounding";
    export const add = (a, b) => round(a + b);
    export const roll = () => Math.random();
    export const each = (list, f) => list.forEach(f);
    export const fill = (list) => { list[0] = 1; };
    export const adder = (f) => (n) => f(n);
    export class Counter { constructor() { this.n = 0; } up() { this.n++; } log() { console.log(this.n); } }
  `,
  "index.d.ts": `
    export declare const add: (a: number, b: number) => number;
    export declare const roll: () => number;
    export declare const each: (list: number[], f: (n: number) => void) => void;
    export declare const fill: (list: number[]) => void;
    export declare const adder: (f: (n: number) => number) => (n: number) => number;
    export declare class Counter { n: number; up(): void; log(): void; }
  `,
  "loud.js": `console.log("loaded"); export const one = () => 1;`,
  "loud.d.ts": `export declare const one: () => number;`,
};
const exports = { ".": { types: "./index.d.ts", default: "./index.js" }, "./loud": { types: "./loud.d.ts", default: "./loud.js" } };
const rounding: Files = { "index.js": `export const round = (n) => Math.round(n);`, "index.d.ts": `export declare const round: (n: number) => number;` };

const createMonorepo = (main: string, extra: Files = {}) => {
  const repo = createRepo({
    "package.json": { name: "repo", private: true, packageManager: "pnpm@10.0.0" },
    "pnpm-workspace.yaml": "# The packages\npackages:\n  - app\n",
    "app/package.json": { name: "app", dependencies: { math: "^1.0.0" }, devDependencies: { tool: "^1.0.0" } },
    "app/tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, types: [] }, include: ["src"] },
    "app/src/main.ts": main,
    ...library("math", "1.0.0", math, { exports }, "app/node_modules"),
    ...library("rounding", "2.0.0", rounding, {}, "app/node_modules"),
    ...library("tool", "1.0.0", { "index.js": "export const x = 1;", "index.d.ts": "export declare const x: number;" }, {}, "app/node_modules"),
    ...extra,
  });
  return {
    ...repo,
    lintApp: (settings?: object) => repo.lint("src/main.ts", settings, "app"),
  };
};

const uses = `import { add, roll, each, fill, adder, Counter } from "math";
const list: number[] = [];
add(1, 2);
fill(list);
each(list, (n) => n + 1);
adder((n) => n)(1);
new Counter().up();
roll();
each(list, (n) => console.log(n));
adder((n) => { console.log(n); return n; })(1);
new Counter().log();
export {};`;

test("lint names the command, and then uses what it wrote", async () => {
  const repo = createMonorepo(uses);
  expect((await repo.lintApp())[0]).toBe("1: No effects are known for `math` 1.0.0. Run `pure-program generate math`. The code here imports `math` (src/main.ts:1).");

  const output = repo.generate("--all");
  expect(output).toContain("effects: math 1.0.0");
  expect(output).toContain("Now run `pnpm install`, so that your packages can import @repo/effects.");
  expect(output).toContain('import effects from "@repo/effects";\n\nexport default defineConfig({ effects: { …, packages: effects } });');

  const problems = await repo.lintApp();
  expect(problems.map((problem) => problem.split(":")[0])).toEqual(["8", "9", "10", "11"]);
}, 60_000);

test("adds a package to the repository", () => {
  const repo = createMonorepo(uses);
  repo.generate("--all");
  expect(repo.json("package.json").devDependencies).toEqual({ "@repo/effects": "workspace:*" });
  expect(repo.json("app/package.json").devDependencies).toEqual({ tool: "^1.0.0" });
  expect(repo.read("pnpm-workspace.yaml")).toBe("# The packages\npackages:\n  - app\n  - effects\n");
  expect(repo.json("effects/package.json")).toMatchObject({ name: "@repo/effects", private: true, exports: "./index.js", devDependencies: { "pure-program": "^0.0.0" } });
  expect(repo.effects()).toMatchObject({ math: { package: "math", version: "1.0.0", dependencies: { rounding: "2.0.0" } } });
});

test("does nothing if everything is up to date", () => {
  const repo = createMonorepo(uses);
  repo.generate("--all");
  const before = repo.read(repo.effectFile("math"));
  expect(repo.generate("--all")).toBe("Every effect file is up to date.");
  expect(repo.read(repo.effectFile("math"))).toBe(before);
});

test("tells apart the import paths of a library", async () => {
  const repo = createMonorepo(`import "math/loud"; import { add } from "math"; add(1, 2);`);
  repo.generate("--all");
  expect(Object.keys(repo.effects())).toEqual(["math", "math/loud"]);
  expect(await repo.lintApp()).toEqual(["1: imports `math/loud`, which calls `console.log` (math/loud.js:1)."]);
}, 60_000);

test("keeps the paths that were there when another one is added by name", async () => {
  const repo = createMonorepo(`import { one } from "math/loud"; one();`);
  repo.generate("math");
  expect(await repo.lintApp()).toContain("1: No effects are known for `math/loud` 1.0.0. Run `pure-program generate math/loud`. The code here imports `math/loud` (src/main.ts:1).");
  repo.generate("math/loud");
  expect(Object.keys(repo.effects())).toEqual(["math", "math/loud"]);
}, 60_000);

/** The same library with other code. */
const changed: Files = { ...math, "index.js": `${math["index.js"] as string}\nexport const more = 1;` };
const changedRounding: Files = { ...rounding, "index.js": `export const round = (n) => Math.trunc(n);` };

test.each([
  ["the library", library("math", "1.1.0", changed, { exports }, "app/node_modules"), "was described with the code of `math` 1.0.0, which is not the same in 1.1.0"],
  ["what it uses", library("rounding", "2.0.1", changedRounding, {}, "app/node_modules"), "was described with the code of `rounding` 2.0.0, which is not the same in 2.0.1"],
  ["the library with the same version", { "app/node_modules/math/index.js": `${math["index.js"] as string}\nconsole.log("patched");` }, "was described with other files of `math` than those that are installed"],
  ["what it uses with the same version", { "app/node_modules/rounding/index.js": `export const round = (n) => { console.log(n); return n; };` }, "was described with other files of `rounding` than those that are installed"],
  ["which file counts", library("rounding", "2.0.0", { ...rounding, "other.js": `console.log("other"); export const round = (n) => n;` }, { module: "other.js" }, "app/node_modules"), "was described with other files of `rounding` than those that are installed"],
])("a file does not count after an update of %s", async (_, files, problem) => {
  const repo = createMonorepo(`import { add } from "math"; add(1, 2);`);
  repo.generate("--all");
  expect(await repo.lintApp()).toEqual([]);
  repo.write(files);
  // There is one error, although two statements need it.
  expect(await repo.lintApp()).toEqual([expect.stringContaining(`The effect file of \`math\` is out of date: it ${problem}. Run \`pure-program generate math\`.`)]);
  expect(repo.generate("--all")).toContain("effects: math");
  expect((await repo.lintApp()).filter((problem) => problem.includes("out of date"))).toEqual([]);
}, 60_000);

test("a file counts for each version with the same code", async () => {
  const repo = createMonorepo(`import { add, roll } from "math"; add(1, 2); roll();`);
  repo.generate("--all");
  edit(repo, "roll", { effects: [], reviewed: "1.0.0" });
  // This only changes the spaces.
  repo.generate("--all");
  const file = repo.effectFile("math");
  expect(file).toMatch(/^effects\/math\/1\.0\.0-[0-9a-f]{8}\.json$/);
  const before = repo.read(file);
  repo.write({ ...library("math", "1.1.0", math, { exports }, "app/node_modules"), ...library("rounding", "3.0.0", rounding, {}, "app/node_modules") });
  expect(await repo.lintApp()).toEqual([]);
  expect(repo.generate("--all")).toBe("Every effect file is up to date.");
  expect(repo.effectFile("math")).toBe(file);
  expect(repo.read(file)).toBe(before);

  // By name, it is described again, and what a person wrote still counts.
  repo.generate("math");
  expect(repo.effects().math).toMatchObject({ version: "1.1.0", dependencies: { rounding: "3.0.0" }, functions: { roll: { reviewed: { version: "1.0.0", digest: expect.stringMatching(/^sha256-/) } } } });
  expect(await repo.lintApp()).toEqual([]);
}, 60_000);

test("the version of a package counts if none of its files were read", async () => {
  const empty = (version: string): Files => library("empty", version, { "index.js": "", "index.d.ts": "export {};" }, { browser: { "./index.js": false } }, "app/node_modules");
  const repo = createMonorepo(`import { add } from "math"; add(1, 2);`, { ...library("math", "1.0.0", { ...math, "index.js": `import "empty";\n${math["index.js"] as string}` }, { exports }, "app/node_modules"), ...empty("1.0.0") });
  repo.generate("--all");
  const { dependencies, files } = repo.effects().math as { dependencies: object; files: object };
  expect([Object.keys(dependencies), Object.keys(files)]).toEqual([["empty", "rounding"], [".", "rounding"]]);
  expect(await repo.lintApp()).toEqual([]);
  repo.write(empty("1.1.0"));
  expect(await repo.lintApp()).toEqual([expect.stringContaining("was described with `empty` 1.0.0 instead of 1.1.0")]);
}, 60_000);

test("other files in a package, and how lines end, do not matter", async () => {
  const repo = createMonorepo(`import { add } from "math"; add(1, 2);`);
  repo.generate("--all");
  repo.write({
    "app/node_modules/math/README.md": "New",
    "app/node_modules/math/loud.js": `console.log("changed");`,
    "app/node_modules/math/index.js": (math["index.js"] as string).replaceAll("\n", "\r\n"),
    "app/node_modules/math/package.json": { ...repo.json("app/node_modules/math/package.json"), _resolved: "https://example.com" },
  });
  expect(await repo.lintApp()).toEqual([]);
  expect(repo.generate("--all")).toBe("Every effect file is up to date.");
}, 60_000);

test("reports each library once in a file, unless a comment could hide the others", async () => {
  const code = `import { roll } from "math";\nroll();\nroll();`;
  expect(await createMonorepo(code).lintApp()).toHaveLength(1);
  // `pure-program check` counts after its own comments, so there it is no problem.
  if (process.env["CHECKER"] === undefined) expect(await createMonorepo(`// eslint-disable-next-line\n${code}`).lintApp()).toHaveLength(2);
}, 60_000);

const edit = (repo: ReturnType<typeof createMonorepo>, name: string, entry: object): void => {
  const file = repo.effectFile("math");
  const code = repo.read(file).replace(new RegExp(`^( +"${name}": ).*?(,?)$`, "m"), `$1${JSON.stringify(entry)}$2`);
  repo.write({ [file]: code });
};

test("keeps what a person wrote, but only for the code they looked at", async () => {
  const repo = createMonorepo(`import { roll } from "math"; roll();`);
  repo.generate("--all");
  edit(repo, "roll", { effects: [], reviewed: "1.0.0" });
  expect(await repo.lintApp()).toEqual([]);
  repo.generate("math");
  expect(await repo.lintApp()).toEqual([]);

  // The version stays the same, as with a patch.
  repo.write(library("math", "1.0.0", changed, { exports }, "app/node_modules"));
  expect((await repo.lintApp()).join()).toContain("was reviewed for other code than that of 1.0.0, which is installed");
  const expired = (version: string): string => `Written by hand for other code, so check these, and then set "reviewed" to "${version}": roll`;
  expect(repo.generate("--all")).toContain(expired("1.0.0"));
  expect(await repo.lintApp()).toEqual([expect.stringContaining("was reviewed for other code than that of 1.0.0, which is installed")]);
  // Making it again does not count as looking at it.
  expect(repo.generate("math")).toContain(expired("1.0.0"));

  repo.write(library("math", "1.1.0", { ...changed, "index.js": `${changed["index.js"] as string}\nexport const most = 2;` }, { exports }, "app/node_modules"));
  expect(repo.generate("--all")).toContain(expired("1.1.0"));
  expect(await repo.lintApp()).toEqual([expect.stringContaining("was reviewed for other code than that of 1.1.0, which is installed")]);
  edit(repo, "roll", { effects: [], reviewed: "1.1.0" });
  expect(await repo.lintApp()).toEqual([]);

  // Back to the code that was reviewed first.
  edit(repo, "roll", { effects: [], reviewed: "*" });
  repo.write(library("math", "1.0.0", math, { exports }, "app/node_modules"));
  repo.generate("--all");
  expect(await repo.lintApp()).toEqual([]);
}, 60_000);

test.each([
  [{ effect: [] }, "effect is missing or not valid in the entry for roll"],
  [{ effects: [], mutate: [0] }, "mutate is missing or not valid in the entry for roll"],
  [{ effects: ["sideEfect"] }, "effects is missing or not valid in the entry for roll"],
  [{ effects: [], params: { a: { runs: "now" } } }, "params.a is missing or not valid in the entry for roll"],
  [{ effects: [], returns: { effects: [], kept: [0] } }, "returns.kept is missing or not valid in the entry for roll"],
])("a mistake in a file is an error: %j", async (entry, message) => {
  const repo = createMonorepo(`import { roll } from "math"; roll();`);
  repo.generate("--all");
  edit(repo, "roll", entry);
  expect((await repo.lintApp()).join()).toContain(message);
  // It does not write over what someone was changing.
  expect(repo.run(["generate", "math"])).toEqual({ code: 1, output: expect.stringContaining(message) });
}, 60_000);

test("does not trust effect files that come with a package", async () => {
  const file = { checker: "0.0.0", format: 4, productionOnly: true, platform: ["browser"], import: { effects: [] }, functions: { roll: { effects: [] } } };
  const repo = createMonorepo(`import { roll } from "math"; roll();`, {
    ...library("math", "1.0.0", { ...math, "pure.effects.json": file }, { exports: { ".": { types: "./index.d.ts", effects: "./pure.effects.json", default: "./index.js" } } }, "app/node_modules"),
  });
  expect((await repo.lintApp())[0]).toContain("No effects are known for `math` 1.0.0.");
}, 60_000);

test("what a person wrote wins over what was made, wherever it is", async () => {
  const repo = createMonorepo(`import { roll, add } from "math"; roll(); add(1, 2);`);
  repo.generate("--all");
  expect(await repo.lintApp()).toHaveLength(1);
  expect(await repo.lintApp({ effects: { packages: { math: { functions: { roll: { effects: [] } } } } } })).toEqual([]);
  repo.write({ "pure-program.config.ts": `import effects from "./effects/index.js"; import { browser } from "pure-program"; export default { effects: { platform: browser, packages: effects }, extends: [{ effects: { packages: { math: { functions: { roll: { effects: [] }, add: { effects: ["sideEffect"] } } } } } }] };` });
  expect(await repo.lintApp()).toEqual([expect.stringContaining("`add`")]);
  repo.write({ "pure-program.config.ts": `import effects from "./effects/index.js"; import { browser } from "pure-program"; export default { effects: { platform: browser, packages: { math: false } }, extends: [{ effects: { packages: effects } }] };` });
  expect((await repo.lintApp())[0]).toContain("No effects are known for `math` 1.0.0.");
}, 60_000);

test("describes functions that return themselves", async () => {
  const functions = {
    "index.js": `
      export const chain = () => chain;
      export const ping = () => pong; export const pong = () => ping;
      export const curry = (f) => function curried(...args) { return args.length > 1 ? f(...args) : (...more) => curried(...args, ...more); };
      export const loud = () => { const self = () => { console.log(1); return self; }; return self; };
    `,
    "index.d.ts": `
      type Chain = () => Chain; export declare const chain: Chain; export declare const ping: Chain; export declare const pong: Chain; export declare const loud: () => Chain;
      export declare const curry: (f: (a: number, b: number) => number) => (a: number) => (b: number) => number;
    `,
  };
  const repo = createMonorepo(`import { chain, ping, loud, curry } from "math";\nchain();\nping();\nloud()();\nchain()()();\ncurry((a, b) => { console.log(a); return b; })(1)(2);\nexport {};`, library("math", "1.0.0", functions, {}, "app/node_modules"));
  repo.generate("--all");
  const lines = (await repo.lintApp()).map((problem) => problem.split(":")[0]);
  expect(lines).not.toContain("2");
  expect(lines).not.toContain("3");
  // What comes out of such a circle is not known.
  expect(lines).toEqual(expect.arrayContaining(["4", "5", "6"]));
}, 60_000);

test("goes on with the other libraries if one fails", () => {
  const repo = createMonorepo(`import { add } from "math"; import { x } from "broken"; add(1, x);`, {
    "app/package.json": { name: "app", dependencies: { broken: "1.0.0", math: "1.0.0" } },
    ...library("broken", "1.0.0", { "index.js": "export const x = 1;", "index.d.ts": "export declare const x: number;" }, {}, "app/node_modules"),
    "effects/broken/0.9.0.json": { version: "0.9.0", effects: [] },
  });
  const { code, output } = repo.run(["generate", "--all", "--out", "effects"]);
  expect(code).toBe(1);
  expect(output).toContain("effects: math 1.0.0");
  expect(output).toContain("Error: There are no new effects for broken");
  expect(repo.json("effects/broken/0.9.0.json")).toEqual({ version: "0.9.0", effects: [] });
  expect(repo.json(repo.effectFile("math"))).toMatchObject({ version: "1.0.0" });

  repo.write({ "effects/broken/0.9.0.json": "{" });
  expect(repo.run(["generate", "--all", "--out", "effects"])).toEqual({ code: 1, output: expect.stringMatching(/0\.9\.0\.json cannot be read/) });
  expect(repo.read("effects/broken/0.9.0.json")).toBe("{");
});

test("works in a repository with one package, with npm", async () => {
  const repo = createRepo({
    "package.json": { name: "app", dependencies: { "@scope/math": "^1.0.0" } },
    "src/main.ts": `import { one } from "@scope/math"; one();`,
    ...library("@scope/math", "1.0.0", { "index.js": "export const one = () => 1;", "index.d.ts": "export declare const one: () => number;" }),
  });
  const output = repo.generate("--all");
  expect(output).toContain('import effects from "./effects/index.js";\n\nexport default defineConfig({ effects: { …, packages: effects } });');
  expect(output).not.toContain("install");
  expect(repo.json("package.json").devDependencies).toBeUndefined();
  expect(repo.read(repo.effectFile("@scope/math"))).toContain(`"one": { "effects": [], "params": { "*": { "runs": "later" } }, "returns": "primitive" }`);
  expect(await repo.lint("src/main.ts")).toEqual([]);
  expect(repo.run(["generate", "--all"]).output).toBe("Every effect file is up to date.");
}, 60_000);

test("finds the folder again from the config, and leaves out what is not installed any more", () => {
  const repo = createMonorepo(uses, library("other", "1.0.0", { "index.js": "export const x = 1;", "index.d.ts": "export declare const x: number;" }, {}, "app/node_modules"));
  expect(repo.run(["generate", "math"])).toEqual({ code: 1, output: "Error: Say where the files go, such as --out packages/effects" });
  repo.generate("other");
  expect(Object.keys(repo.effects())).toEqual(["other"]);
  expect(repo.run(["generate", "--all"], "app")).toMatchObject({ code: 0 });
  expect(Object.keys(repo.effects())).toEqual(["math", "other"]);
  rmSync(join(repo.root, "app/node_modules/other"), { recursive: true });
  expect(repo.generate("--all")).toBe("other is not installed any more, so its files were deleted");
  expect(readdirSync(join(repo.root, "effects")).sort()).toEqual(["index.d.ts", "index.js", "math", "package.json"]);

  // What a person wrote cannot be made again.
  edit(repo, "roll", { effects: [], reviewed: "1.0.0" });
  rmSync(join(repo.root, "app/node_modules/math"), { recursive: true });
  repo.write({ ...library("other", "1.0.0", { "index.js": "export const x = 1;" }, {}, "app/node_modules") });
  expect(repo.generate("other")).toContain("effects: other 1.0.0");
  expect(repo.generate("--all")).toContain("math is not installed any more, but its files have changes by hand.");
  expect(Object.keys(repo.effects())).toEqual(["math", "other"]);

  // Before packages are installed, nothing is deleted.
  rmSync(join(repo.root, "app/node_modules/other"), { recursive: true });
  repo.generate("--all");
  expect(Object.keys(repo.effects())).toEqual(["math", "other"]);
});

const old = (dependencies: object, main: string): Files => ({
  "pnpm-workspace.yaml": "packages:\n  - app\n  - old\n",
  "old/package.json": { name: "old", ...dependencies },
  "old/tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, types: [] }, include: ["src"] },
  "old/src/main.ts": main,
});
/** Another version of the library, in which `roll` is pure and `add` is not. */
const older: Files = {
  "index.js": "export const add = (a, b) => { console.log(a); return a + b; }; export const roll = () => 1;",
  "index.d.ts": "export declare const add: (a: number, b: number) => number; export declare const roll: () => number;",
};
const linesOf = (problems: readonly string[]): string[] => problems.map((problem) => problem.split(":")[0]!);

test("one package has several versions of a library", async () => {
  const main = `import { add, roll } from "math";\nadd(1, 2);\nroll();`;
  const repo = createMonorepo(main, { ...old({ dependencies: { math: "^0.9.0" } }, main), ...library("math", "0.9.0", older, {}, "old/node_modules") });
  const versions = (): unknown => ([repo.effects().math].flat() as { version: string }[]).map(({ version }) => version);
  repo.generate("--all");
  expect(versions()).toEqual(["0.9.0", "1.0.0"]);
  expect(linesOf(await repo.lintApp())).toEqual(["3"]);
  expect(linesOf(await repo.lint("src/main.ts", {}, "old"))).toEqual(["2"]);
  expect(repo.generate("--all")).toBe("Every effect file is up to date.");

  // It finds both by name too, and keeps what a person wrote about one of them.
  const [file] = repo.effectFiles("math");
  const first = repo.json(file!);
  repo.write({ [file!]: { ...first, functions: { ...first.functions, add: { effects: [], reviewed: "0.9.0" } } } });
  repo.generate("math");
  expect(repo.effects().math).toMatchObject([{ functions: { add: { reviewed: { version: "0.9.0" }, generated: { effects: ["log"] } } } }, { functions: { add: { effects: [] } } }]);
  expect(await repo.lint("src/main.ts", {}, "old")).toEqual([]);
  expect(linesOf(await repo.lintApp())).toEqual(["3"]);

  // A `.d.pts` file has a block for each.
  expect(repo.run(["convert", "effects", "--out", "all.d.pts"]).code).toBe(0);
  expect(repo.read("all.d.pts").match(/^module "math" ⊨ \{.*version: "[\d.]+"/gm)).toHaveLength(2);

  // One that nothing has any more is left out.
  repo.write({ ...library("math", "1.0.0", math, { exports }, "old/node_modules"), ...library("rounding", "2.0.0", rounding, {}, "old/node_modules") });
  repo.generate("--all");
  expect(versions()).toEqual(["1.0.0"]);
}, 60_000);

test("a correction for another version does not have to fit the types", async () => {
  const repo = createMonorepo(`import { roll } from "math";\nroll();`);
  const written = (functions: object, version: string): object => ({ version, import: { effects: [] }, functions });
  const effects = { math: [written({ gone: { effects: [] } }, "0.9.0"), written({ roll: { effects: [] } }, "1.0.0")] };
  expect(await repo.lintApp({ effects: { packages: effects } })).toEqual([]);
  await expect(repo.lintApp({ effects: { packages: { math: [effects.math[1], written({ gone: { effects: [] } }, "1.0.0")].reverse() } } })).rejects.toThrow("`gone`");
  await expect(repo.lintApp({ effects: { packages: { math: [{ import: { effects: [] } }] } } })).rejects.toThrow("so it needs the versions of the library");
}, 60_000);

test("has one entry for several versions with the same code", async () => {
  const main = `import { add, roll } from "math";\nadd(1, 2);\nroll();`;
  const repo = createMonorepo(main, { ...old({ dependencies: { math: "^1.1.0" } }, main), ...library("math", "1.1.0", math, { exports }, "old/node_modules"), ...library("rounding", "2.0.0", rounding, {}, "old/node_modules") });
  repo.generate("--all");
  expect(repo.effects().math).toMatchObject({ version: "1.1.0" });
  expect(linesOf(await repo.lintApp())).toEqual(["3"]);
  expect(linesOf(await repo.lint("src/main.ts", {}, "old"))).toEqual(["3"]);
  expect(repo.generate("--all")).toBe("Every effect file is up to date.");

  // Of two entries, the code tells which one counts, even if the other has the version that is installed.
  repo.write(library("math", "0.9.0", older, {}, "old/node_modules"));
  repo.generate("--all");
  repo.write({ ...library("math", "0.9.0", math, { exports }, "app/node_modules"), ...library("math", "1.1.0", older, {}, "old/node_modules") });
  expect(linesOf(await repo.lintApp())).toEqual(["3"]);
  expect(linesOf(await repo.lint("src/main.ts", {}, "old"))).toEqual(["2"]);
}, 60_000);

test("has a library twice if it uses other versions of something else", async () => {
  const main = `import { add } from "math";\nadd(1, 2);`;
  const repo = createMonorepo(main, {
    ...old({ devDependencies: { math: "^1.0.0" } }, main),
    ...library("math", "1.0.0", math, { exports }, "old/node_modules"),
    ...library("rounding", "1.0.0", { ...rounding, "index.js": "export const round = (n) => { console.log(n); return n; };" }, {}, "old/node_modules"),
  });
  repo.generate("--all");
  // Only for tests, so it has to be asked for.
  expect(await repo.lint("src/main.ts", {}, "old")).toEqual([expect.stringContaining("Run `pure-program generate math`")]);
  repo.generate("math");
  expect(repo.effects().math).toHaveLength(2);
  expect(await repo.lintApp()).toEqual([]);
  expect(linesOf(await repo.lint("src/main.ts", {}, "old"))).toEqual(["2"]);
  expect(repo.generate("--all")).toBe("Every effect file is up to date.");
}, 60_000);

test("a package can have files of its own", async () => {
  const repo = createMonorepo(uses, { ...old({ dependencies: { math: "^0.9.0" } }, `import { roll } from "math"; roll();`), ...library("math", "0.9.0", older, {}, "old/node_modules") });
  expect(repo.run(["generate", "--all", "--out", "effects"], "old")).toMatchObject({ code: 0 });
  repo.write({ "old/pure-program.config.ts": `import effects from "./effects/index.js"; import { browser } from "pure-program"; export default { effects: { platform: browser, packages: effects } };` });
  expect(await repo.lint("src/main.ts", {}, "old")).toEqual([]);
  expect(repo.effects("old/effects").math.version).toBe("0.9.0");
  expect(repo.run(["generate", "--all"], "old").output).toBe("Every effect file is up to date.");
}, 60_000);

test("says what is wrong", () => {
  const repo = createMonorepo(uses);
  expect(repo.run(["generate", "nothing", "--out", "effects"])).toEqual({ code: 1, output: "Error: The JavaScript of nothing was not found. Is it installed?" });
  expect(repo.run(["generate"])).toEqual({ code: 1, output: expect.stringContaining("Usage") });
  expect(repo.run(["check"]).code).toBe(1);
  expect(repo.run(["--help"]).code).toBe(0);
});
