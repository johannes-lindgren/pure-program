/** Effects packages for libraries from npm. */
import { rmSync } from "node:fs";
import { join } from "node:path";
import { loadConfig } from "@pure-program/analysis";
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
    effects: () => loadConfig(join(repo.root, "effects/index.ts")).value as Record<string, unknown>,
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
  expect(output).toContain('import effects from "@repo/effects";');

  const problems = await repo.lintApp();
  expect(problems.map((problem) => problem.split(":")[0])).toEqual(["8", "9", "10", "11"]);
}, 60_000);

test("adds a package to the repository", () => {
  const repo = createMonorepo(uses);
  repo.generate("--all");
  expect(repo.json("package.json").devDependencies).toEqual({ "@repo/effects": "workspace:*" });
  expect(repo.json("app/package.json").devDependencies).toEqual({ tool: "^1.0.0" });
  expect(repo.read("pnpm-workspace.yaml")).toBe("# The packages\npackages:\n  - app\n  - effects\n");
  expect(repo.json("effects/package.json")).toMatchObject({ name: "@repo/effects", private: true, exports: "./index.ts", devDependencies: { "pure-program": "^0.0.0" } });
  expect(repo.effects()).toMatchObject({ math: { package: "math", version: "1.0.0", dependencies: { rounding: "2.0.0" } } });
});

test("does nothing if everything is up to date", () => {
  const repo = createMonorepo(uses);
  repo.generate("--all");
  const before = repo.read("effects/math.ts");
  expect(repo.generate("--all")).toBe("Every effect file is up to date.");
  expect(repo.read("effects/math.ts")).toBe(before);
});

test("tells apart the import paths of a library", async () => {
  const repo = createMonorepo(`import "math/loud"; import { add } from "math"; add(1, 2);`);
  repo.generate("--all");
  expect(Object.keys(repo.effects())).toEqual(["math", "math/loud"]);
  expect(await repo.lintApp()).toEqual([expect.stringMatching(/^1: imports `math\/loud`, which has side effects, according to the effect file of `math\/loud`/)]);
}, 60_000);

test("keeps the paths that were there when another one is added by name", async () => {
  const repo = createMonorepo(`import { one } from "math/loud"; one();`);
  repo.generate("math");
  expect(await repo.lintApp()).toContain("1: No effects are known for `math/loud` 1.0.0. Run `pure-program generate math/loud`. The code here imports `math/loud` (src/main.ts:1).");
  repo.generate("math/loud");
  expect(Object.keys(repo.effects())).toEqual(["math", "math/loud"]);
}, 60_000);

test.each([
  ["the library", library("math", "1.1.0", math, { exports }, "app/node_modules"), "was described for `math` 1.0.0 instead of 1.1.0"],
  ["what it uses", library("rounding", "2.0.1", rounding, {}, "app/node_modules"), "was described with `rounding` 2.0.0 instead of 2.0.1"],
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
  const code = repo.read("effects/math.ts").replace(new RegExp(`^    ${name}: .*,$`, "m"), `    ${name}: ${JSON.stringify(entry)},`);
  repo.write({ "effects/math.ts": code });
};

test("keeps what a person wrote, but only for the version they looked at", async () => {
  const repo = createMonorepo(`import { roll } from "math"; roll();`);
  repo.generate("--all");
  edit(repo, "roll", { effects: [], reviewed: "1.0.0" });
  expect(await repo.lintApp()).toEqual([]);
  repo.generate("math");
  expect(await repo.lintApp()).toEqual([]);

  repo.write(library("math", "1.1.0", math, { exports }, "app/node_modules"));
  expect(repo.generate("--all")).toContain(`Written by hand for another version, so check and change "reviewed": roll`);
  expect(await repo.lintApp()).toEqual([expect.stringContaining("was reviewed for another version than 1.1.0")]);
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
  await expect(repo.lintApp()).rejects.toThrow(message);
  // It does not write over what someone was changing.
  expect(repo.run(["generate", "math"])).toEqual({ code: 1, output: expect.stringContaining(message) });
}, 60_000);

test("does not trust effect files that come with a package", async () => {
  const file = { checker: "0.0.0", format: 4, productionOnly: true, platform: "browser", import: { effects: [] }, functions: { roll: { effects: [] } } };
  const repo = createMonorepo(`import { roll } from "math"; roll();`, {
    ...library("math", "1.0.0", { ...math, "pure.effects.json": file }, { exports: { ".": { types: "./index.d.ts", effects: "./pure.effects.json", default: "./index.js" } } }, "app/node_modules"),
  });
  expect((await repo.lintApp())[0]).toContain("No effects are known for `math` 1.0.0.");
}, 60_000);

test("what a person wrote wins over what was made, wherever it is", async () => {
  const repo = createMonorepo(`import { roll, add } from "math"; roll(); add(1, 2);`);
  repo.generate("--all");
  expect(await repo.lintApp()).toHaveLength(1);
  expect(await repo.lintApp({ effects: { math: { functions: { roll: { effects: [] } } } } })).toEqual([]);
  repo.write({ "pure-program.config.ts": `import effects from "./effects/index.js"; export default { extends: [{ effects: { math: { functions: { roll: { effects: [] }, add: { effects: ["sideEffect"] } } } } }], effects };` });
  expect(await repo.lintApp()).toEqual([expect.stringContaining("`add`")]);
  repo.write({ "pure-program.config.ts": `import effects from "./effects/index.js"; export default { extends: [{ effects }], effects: { math: false } };` });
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
    "effects/broken.ts": "export default {",
  });
  const { code, output } = repo.run(["generate", "--all", "--out", "effects"]);
  expect(code).toBe(1);
  expect(output).toContain("effects: math 1.0.0");
  expect(output).toContain("Error: There is no new effect file for broken");
  expect(repo.read("effects/broken.ts")).toBe("export default {");
});

test("works in a repository with one package, with npm", async () => {
  const repo = createRepo({
    "package.json": { name: "app", dependencies: { "@scope/math": "^1.0.0" } },
    "src/main.ts": `import { one } from "@scope/math"; one();`,
    ...library("@scope/math", "1.0.0", { "index.js": "export const one = () => 1;", "index.d.ts": "export declare const one: () => number;" }),
  });
  const output = repo.generate("--all");
  expect(output).toContain('import effects from "./effects/index.js";');
  expect(output).not.toContain("install");
  expect(repo.json("package.json").devDependencies).toBeUndefined();
  expect(repo.read("effects/@scope/math.ts")).toContain(`one: { effects: [], params: { "*": { runs: "later" } }, returns: "primitive" },`);
  expect(repo.read("effects/index.ts")).toContain(`import scopeMath from "#@scope/math";`);
  expect(await repo.lint("src/main.ts")).toEqual([]);
}, 60_000);

test("finds the folder again from the config, and leaves out what is not installed any more", () => {
  const repo = createMonorepo(uses, library("other", "1.0.0", { "index.js": "export const x = 1;", "index.d.ts": "export declare const x: number;" }, {}, "app/node_modules"));
  expect(repo.run(["generate", "math"])).toEqual({ code: 1, output: "Error: Say where the files go, such as --out packages/effects" });
  repo.generate("other");
  expect(Object.keys(repo.effects())).toEqual(["other"]);
  expect(repo.run(["generate", "--all"], "app")).toMatchObject({ code: 0 });
  expect(Object.keys(repo.effects())).toEqual(["math", "other"]);
  rmSync(join(repo.root, "app/node_modules/other"), { recursive: true });
  expect(repo.generate("--all")).toBe("other is not installed any more, so you can delete effects/other.ts\nEvery effect file is up to date.");
});

test("names two versions of a library", async () => {
  const repo = createMonorepo(uses, {
    "pnpm-workspace.yaml": "packages:\n  - app\n  - old\n",
    "old/package.json": { name: "old", dependencies: { math: "^0.9.0" } },
    "old/tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, types: [] }, include: ["src"] },
    "old/src/main.ts": `import { add } from "math"; add(1, 2);`,
    ...library("math", "0.9.0", { ...math, "index.js": "export const add = (a, b) => a + b;" }, { exports }, "old/node_modules"),
  });
  expect(repo.generate("--all")).toContain("math: the file is for version 1.0.0. old has 0.9.0, so it needs a config and files of its own: run the command there with --out.");
  expect((await repo.lint("src/main.ts", {}, "old"))[0]).toContain("it was described for `math` 1.0.0 instead of 0.9.0");

  expect(repo.run(["generate", "--all", "--out", "effects"], "old")).toMatchObject({ code: 0 });
  repo.write({ "old/pure-program.config.ts": `import effects from "./effects/index.js"; export default { effects };` });
  expect(await repo.lint("src/main.ts", {}, "old")).toEqual([]);
  expect(await repo.lintApp()).toHaveLength(4);
  expect(repo.run(["generate", "--all"], "old").output).toBe("Every effect file is up to date.");
}, 60_000);

test("says what is wrong", () => {
  const repo = createMonorepo(uses);
  expect(repo.run(["generate", "nothing", "--out", "effects"])).toEqual({ code: 1, output: "Error: The JavaScript of nothing was not found. Is it installed?" });
  expect(repo.run(["generate"])).toEqual({ code: 1, output: expect.stringContaining("Usage") });
  expect(repo.run(["check"]).code).toBe(1);
  expect(repo.run(["--help"]).code).toBe(0);
});
