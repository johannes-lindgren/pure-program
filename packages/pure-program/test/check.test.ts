/** `pure-program check`, from the config to the exit code. */
import { existsSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { createRepo, library, OPTIONS, type Files, withoutRoot } from "./repo.js";

// TypeScript 7 is needed for this, which the other half of the tests does not have.
const isChecker = process.env["CHECKER"] !== undefined;
const { check } = isChecker ? await import("../src/check.js") : { check: undefined };

const run = async (files: Files, ...args: string[]): Promise<{ code: number; lines: string[] }> => {
  const repo = createRepo(files);
  const lines: string[] = [];
  const code = check!(args, repo.root, (line) => lines.push(...line.split("\n")));
  return { code, lines: lines.map((line) => withoutRoot(line, repo.root).replace(/ \([\d.]+ s\)$/, "")) };
};

const clock = `export const now = () => Date.now();\n`;

test.runIf(isChecker)("reports type errors, effects and unsafe code together, in the order of the files", async () => {
  const { code, lines } = await run({
    "src/b.ts": `import { now } from "./clock.js";\nexport const later: string = 1;\n/** @pure */\nexport const f = () => now();\n`,
    "src/a.ts": `export const a = JSON.parse("") as string;\nconsole.log(a);\n`,
    "src/clock.ts": clock,
    "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023", "DOM"], strict: true, ...OPTIONS, types: [] }, include: ["src"] },
    "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, check: [{ files: "src/a.ts", rules: { "pure-modules": true } }] };`,
  });
  expect(lines).toEqual([
    "src/a.ts:1:18 Nothing checks that this has the type `string`. Check it in code, or give the value the right type where it is made. [no-assertion]",
    "src/a.ts:2:1 `console.log` runs as soon as this file is imported, and it writes to the console (src/a.ts:2). Importing a file should only define things. Move this into a function, and call it where it is needed. [pure-modules]",
    "src/b.ts:2:14 Type 'number' is not assignable to type 'string'. (TS2322) [types]",
    "src/b.ts:4:18 This function must be `@pure`, but it calls `now` → `Date.now` (src/clock.ts:1). [require-pure]",
    "",
    "4 problems in 3 files",
  ]);
  expect(code).toBe(1);
}, 60_000);

test.runIf(isChecker)("a script can do what the config accepts, without ignore comments", async () => {
  const start = `import { now } from "./clock.js";\nexport const id = now() + Math.random();\n`;
  const config = (options: string): string => `import { browser } from "pure-program"; export default { effects: { platform: browser }, check: [{ rules: { "pure-modules": ${options} } }] };`;
  const files = { "src/clock.ts": clock, "src/main.ts": start, "src/other.ts": `import "./main.js";\n` };
  const problemsOf = async (options: string): Promise<string[]> => {
    const { lines } = await run({ ...files, "pure-program.config.ts": config(options) }, "--no-ignores");
    return lines.filter((line) => line.includes("[pure-modules]") || line.includes("config")).map((line) => line.replace(/^.*?pure-program\.config\.ts/, "pure-program.config.ts"));
  };
  const other = "src/other.ts:1:1 Importing this file also imports `./main.js`, which calls `Math.random` (src/main.ts:2). Importing a file should only define things. Move that code into a function, and call it where it is needed. [pure-modules]";
  // It still counts for a file that imports the script.
  expect(await problemsOf(`{ scripts: [{ path: "src/main.ts" }] }`)).toEqual([other]);
  expect(await problemsOf(`{ scripts: [{ path: "src/main.ts", effects: ["random", "time"] }] }`)).toEqual([other]);
  expect(await problemsOf(`{ scripts: [{ path: "src/main.ts", effects: ["random"] }, { path: "src/other.ts" }] }`)).toEqual([
    "src/main.ts:2:1 `now` runs as soon as this file is imported, and it calls `Date.now` (src/clock.ts:1). The config does not accept `time` in this script. [pure-modules]",
  ]);
  expect((await problemsOf(`{ allow: [{ path: "vue" }] }`)).join()).toContain('"pure-modules": `allow` for "vue" must have `effects`');
}, 60_000);

test.runIf(isChecker)("no problems", async () => {
  expect(await run({ "src/clock.ts": clock })).toEqual({ code: 0, lines: ["0 problems in 1 file"] });
}, 60_000);

test.runIf(isChecker)("gives the same with more processes, and as SARIF", async () => {
  const files = Object.fromEntries(Array.from({ length: 60 }, (_, index) => [`src/m${index}.ts`, `import { now } from "./clock.js";\n/** @pure */\nexport const f${index} = () => now() as unknown as string;\n`]));
  const repo = { ...files, "src/clock.ts": clock };
  const alone = await run(repo, "--workers", "0");
  expect(alone.lines.at(-1)).toBe("120 problems in 61 files");
  expect(await run(repo, "--workers", "2")).toEqual(alone);
  const { code, lines } = await run(repo, "--format", "sarif", "--workers", "1");
  const { runs } = JSON.parse(lines.join("\n"));
  expect(code).toBe(1);
  expect(runs[0].results).toHaveLength(120);
  expect(runs[0].results[0]).toMatchObject({
    ruleId: "require-pure",
    locations: [{ physicalLocation: { artifactLocation: { uri: "file:///src/m0.ts" }, region: { startLine: 3, startColumn: 19, endLine: 3 } } }],
  });
  expect(runs[0].tool.driver.rules.map(({ id }: { id: string }) => id)).toEqual(["require-pure", "no-assertion"]);
}, 60_000);

/** Libraries that differ in what they do, and an app that uses both. */
const withLibraries: Files = {
  "package.json": { name: "app", dependencies: { math: "1.0.0", tools: "2.0.0" } },
  "src/a.ts": `import { add } from "math";\n/** @pure */\nexport const f = () => add();\n/** @pure */\nexport const g = () => add();\n`,
  "src/b.ts": `import { add } from "math";\nimport { one } from "tools/one";\n/** @pure */\nexport const f = () => add();\n/** @pure */\nexport const g = () => one();\n`,
  ...library("math", "1.0.0", { "index.js": `export const add = () => 1;`, "index.d.ts": `export declare const add: () => number;` }),
  ...library("tools", "2.0.0", { "one.js": `export const one = () => Math.random();`, "one.d.ts": `export declare const one: () => number;` }),
};
const CACHE = "node_modules/.cache/pure-program";
const RANDOM = "src/b.ts:6:18 This function must be `@pure`, but it calls `one` (src/b.ts:6). [require-pure]";

const start = (files: Files) => {
  const repo = createRepo(files);
  const checkIn = (folder = ".", ...args: string[]): string[] => {
    const lines: string[] = [];
    check!(args, join(repo.root, folder), (line) => lines.push(...line.split("\n")));
    return lines.slice(0, -2);
  };
  return { ...repo, checkIn };
};

test.runIf(isChecker)("reads the code of libraries, and keeps what it found until that changes", () => {
  const { checkIn, json, root, write } = start(withLibraries);
  expect(checkIn()).toEqual([RANDOM]);
  expect(json(`${CACHE}/math.json`)).toMatchObject({ package: "math", version: "1.0.0", functions: { add: { effects: [] } } });
  expect(json(`${CACHE}/tools+one.json`)).toMatchObject({ package: "tools", version: "2.0.0" });

  const changed = (): number => statSync(join(root, CACHE, "math.json")).mtimeMs;
  const before = changed();
  expect(checkIn()).toEqual([RANDOM]);
  expect(changed()).toBe(before);

  // Its version stays the same, as with a patch.
  write({ "node_modules/math/index.js": `export const add = () => Date.now();` });
  expect(checkIn()).toHaveLength(4);
  write({ "node_modules/math/index.js": `export const add = () => 1;`, [`${CACHE}/math.json`]: "{ damaged" });
  expect(checkIn()).toEqual([RANDOM]);
}, 60_000);

test.runIf(isChecker)("the effects are the same, however many libraries are read at once", () => {
  const names = Array.from({ length: 12 }, (_, index) => `library${index}`);
  const files = {
    "package.json": { name: "app", dependencies: Object.fromEntries(names.map((name) => [name, "1.0.0"])) },
    // Each one uses the one before it.
    ...Object.assign({}, ...names.map((name, index) => library(name, "1.0.0", {
      "index.js": index === 0 ? `export const run = (f) => f(Math.random());` : `import { run as first } from "library${index - 1}"; export const run = (f) => ${index % 3 === 0 ? 1 : "first(f)"};`,
      "index.d.ts": `export declare const run: (f: (n: number) => number) => number;`,
    }))),
    ...Object.fromEntries(names.map((name) => [`src/${name}.ts`, `import { run } from "${name}";\n/** @pure */\nexport const f = () => run((n) => n);\n`])),
    "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, effectsFolder: "./effects" };`,
  };
  const results = ["0", "1", "3", undefined].map((workers) => {
    const { checkIn, read, root } = start(files);
    const lines = checkIn(".", ...(workers === undefined ? [] : ["--workers", workers]));
    const filesIn = (folder: string) => readdirSync(join(root, folder)).filter((name) => name.endsWith(".json")).sort().map((name) => [name, read(`${folder}/${name}`)]);
    return { lines, effects: filesIn("effects"), declarations: filesIn("effects/declarations") };
  });
  expect(results[0]!.effects).toHaveLength(names.length);
  expect(results[0]!.declarations).toHaveLength(names.length);
  expect(results[0]!.lines).toHaveLength(3);
  for (const result of results) expect(result).toEqual(results[0]);
}, 60_000);

test.runIf(isChecker)("does not trust what a library says about itself", () => {
  const says = { ".": { types: "./index.d.ts", effects: "./index.effects.json", default: "./index.js" } };
  const { checkIn } = start({
    ...withLibraries,
    ...library("math", "1.0.0", { "index.js": `export const add = () => Math.random();`, "index.d.ts": `export declare const add: () => number;`, "index.effects.json": { functions: { "*": { effects: [] } } } }, { exports: says }),
  });
  expect(checkIn()).toHaveLength(4);
}, 60_000);

test.runIf(isChecker)("only reads libraries whose effects matter", () => {
  const { checkIn, root } = start({ ...withLibraries, "src/a.ts": `import { add } from "math";\nexport const f = () => add();\n`, "src/b.ts": "" });
  expect(checkIn()).toEqual([]);
  expect(existsSync(join(root, CACHE, "math.json"))).toBe(false);
}, 60_000);

test.runIf(isChecker)("what the config says about a library counts first", () => {
  const { checkIn, root } = start({ ...withLibraries, "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser, packages: { "tools/one": { functions: { one: { effects: [] } } } } } };` });
  expect(checkIn()).toEqual([]);
  expect(existsSync(join(root, CACHE, "math.json"))).toBe(true);
}, 60_000);

test.runIf(isChecker)("keeps the effects in the package where it runs, and not in the root of the repository", () => {
  const app = Object.fromEntries(Object.entries(withLibraries).map(([path, content]) => [path.startsWith("node_modules") ? path : `apps/web/${path}`, content]));
  const { checkIn, root } = start({ ...app, "package.json": { name: "root", workspaces: ["apps/*"] }, "apps/web/tsconfig.json": { extends: "../../tsconfig.json", compilerOptions: { rootDir: "src" }, include: ["src"] } });
  expect(checkIn("apps/web")).toEqual([RANDOM]);
  expect(existsSync(join(root, "apps/web", CACHE, "math.json"))).toBe(true);
  expect(existsSync(join(root, CACHE))).toBe(false);
}, 60_000);

test.runIf(isChecker)("with a folder in the config and --frozen, someone has to commit the effects", () => {
  const { checkIn, root, write } = start({ ...withLibraries, "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, effectsFolder: "./effects" };` });
  const advice = "Run `pure-program check` without `--frozen`, and commit what it writes.";
  const notCompared = (name: string) => `The declarations of \`${name}\` were not compared with its code. ${advice}`;
  expect(checkIn(".", "--frozen")).toEqual([
    `src/a.ts:1:21 ${notCompared("math")} So does code at 1 other place. [no-wrong-declaration]`,
    `src/a.ts:3:18 No effects are known for \`math\` 1.0.0. ${advice} The code here calls \`add\` (src/a.ts:3). So does code at 2 other places. [require-pure]`,
    `src/b.ts:2:21 ${notCompared("tools/one")} [no-wrong-declaration]`,
    `src/b.ts:6:18 No effects are known for \`tools/one\` 2.0.0. ${advice} The code here calls \`one\` (src/b.ts:6). [require-pure]`,
  ]);
  expect(existsSync(join(root, "effects"))).toBe(false);
  expect(checkIn()).toEqual([RANDOM]);
  expect(readdirSync(join(root, "effects")).sort()).toEqual(["declarations", "math.json", "tools+one.json"]);
  expect(checkIn(".", "--frozen")).toEqual([RANDOM]);
  write({ "node_modules/math/index.js": `export const add = () => 2;` });
  expect(checkIn(".", "--frozen")).toEqual([expect.stringContaining(notCompared("math")), expect.stringContaining("No effects are known for `math`"), RANDOM]);
}, 60_000);

test.runIf(isChecker)("without a folder, --frozen names the command that makes an effect file", async () => {
  const repo = start(withLibraries);
  const generate = async (...names: string[]): Promise<void> => {
    repo.generate(...names);
    // In one process, a change of the config is not seen at once.
    await new Promise((resolve) => setTimeout(resolve, 110));
  };
  expect(repo.checkIn(".", "--frozen")).toEqual([
    "src/a.ts:3:18 No effects are known for `math` 1.0.0. Run `pure-program generate math`. The code here calls `add` (src/a.ts:3). So does code at 2 other places. [require-pure]",
    "src/b.ts:6:18 No effects are known for `tools/one` 2.0.0. Run `pure-program generate tools/one`. The code here calls `one` (src/b.ts:6). [require-pure]",
  ]);
  // What only the cache has does not count, because CI does not have it.
  expect(repo.checkIn()).toEqual([RANDOM]);
  expect(repo.checkIn(".", "--frozen")).toHaveLength(2);
  await generate("math", "tools/one");
  expect(repo.checkIn(".", "--frozen")).toEqual([RANDOM]);

  // A new version with the same code needs nothing, and other code does, also if a check has read it.
  repo.write({ "node_modules/math/package.json": { ...repo.json("node_modules/math/package.json"), version: "1.1.0" } });
  expect(repo.checkIn(".", "--frozen")).toEqual([RANDOM]);
  repo.write({ "node_modules/math/index.js": `export const add = () => 2;` });
  expect(repo.checkIn()).toEqual([RANDOM]);
  expect(repo.checkIn(".", "--frozen")).toEqual([expect.stringContaining("The effect file of `math` is out of date: it was described with the code of `math` 1.0.0, which is not the same in 1.1.0. Run `pure-program generate math`."), RANDOM]);
  await generate("--all");
  expect(repo.checkIn(".", "--frozen")).toEqual([RANDOM]);
}, 60_000);

test.runIf(isChecker)("follows references to other projects", async () => {
  const project = (...references: string[]) => ({ compilerOptions: { composite: true, strict: true, ...OPTIONS, module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023"], types: [] }, include: ["*.ts"], references: references.map((path) => ({ path })) });
  const files = { "tsconfig.json": { files: [], references: [{ path: "a" }, { path: "b/tsconfig.json" }] }, "a/tsconfig.json": project("../b"), "a/a.ts": `export const a = 1 as unknown as string;`, "b/tsconfig.json": project(), "b/b.ts": `export const b = 1 as unknown as string;` };
  const { lines } = await run(files);
  expect(lines.map((line) => line.split(" ")[0])).toEqual(["a/a.ts:1:18", "b/b.ts:1:18", "", "2"]);
  expect((await run(files, "b")).lines.at(-1)).toBe("1 problem in 1 file");
}, 60_000);

test.runIf(isChecker).each<[name: string, files: Files, args: string[], message: string]>([
  ["a folder without a config", {}, ["other"], "There is no /other"],
  ["no files", { "src/a.js": "" }, [], "There are no TypeScript files in tsconfig.json"],
  ["an option that does not exist", { "src/a.ts": "" }, ["--fix"], "Unknown option '--fix'"],
  ["a wrong number", { "src/a.ts": "" }, ["--workers", "many"], "--workers needs a whole number"],
  ["a mistake in the config", { "src/a.ts": "", "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, check: [{ rules: { "no-anny": true } }] };` }, [], 'there is no rule "no-anny"'],
])("%s is an error", async (_, files, args, message) => {
  const { code, lines } = await run(files, ...args);
  expect(lines.join("\n")).toContain(message);
  expect(code).toBe(2);
}, 60_000);

test.runIf(isChecker)("starts from the rules of a shared config", async () => {
  const errors = async (config: string) => {
    const { lines } = await run({
      "tsconfig.json": { compilerOptions: { strict: true, module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023"], types: [] }, include: ["src"] },
      "src/a.ts": "export const a: any = 1;\nexport const b = a!;\n",
      "shared.ts": `export const shared = { check: [{ rules: { "no-any": false, "no-non-null": false, "no-unnecessary-condition": false, "typescript-options": false } }] };`,
      "pure-program.config.ts": `import { browser } from "pure-program"; import { shared } from "./shared";\nexport default { effects: { platform: browser }, ...${config} };`,
    });
    return lines.flatMap((line) => /\[(.*)\]$/.exec(line)?.[1] ?? []);
  };
  expect(await errors("{ extends: [shared] }")).toEqual([]);
  expect(await errors(`{ extends: [shared], check: [{ rules: { "no-any": true } }] }`)).toEqual(["no-any"]);
  expect(await errors(`{ extends: [shared, { check: [{ rules: { "typescript-options": true } }] }] }`)).toEqual(["typescript-options"]);
}, 60_000);

test("ESLint takes a config with `check` too", async () => {
  const repo = createRepo({ "src/a.ts": "", "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, check: [{ rules: { correctness: true } }] };` });
  expect(await repo.lint("src/a.ts")).toEqual([]);
}, 60_000);

// TypeScript 7.1.2 itself crashes on such a file.
test.runIf(isChecker)("reads files that start with a long number", async () => {
  const code = "/** @pure */ export const f = () => Date.now();\n";
  expect((await run({ "src/a.ts": `let a = 1e20;\n${code}`, "src/b.ts": `let b = 0x${"f".repeat(99)}n;\n${code}` })).lines).toEqual([
    "src/a.ts:2:31 This function must be `@pure`, but it calls `Date.now` (src/a.ts:2). [require-pure]",
    "src/b.ts:2:31 This function must be `@pure`, but it calls `Date.now` (src/b.ts:2). [require-pure]",
    "",
    "2 problems in 2 files",
  ]);
}, 60_000);

test.runIf(isChecker)("shows the code of each problem as TypeScript does, if asked to", async () => {
  const files = {
    "src/theme.ts": `const applyTheme = (name: string) => {\n\tdocument.title = name;\n};\n\napplyTheme("dark");\nexport const size: { width: number } = { width: "1" };\n`,
    "src/main.ts": `import { size } from "./theme.js";\nexport const width: string = size.width;\n`,
    "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023", "DOM"], strict: true, ...OPTIONS, types: [] }, include: ["src"] },
    "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, check: [{ files: "src/theme.ts", rules: { "pure-modules": true } }] };`,
  };
  const { code, lines } = await run(files, "--pretty");
  const text = lines.join("\n");
  expect(code).toBe(1);
  expect(text).toContain("\u001b[96msrc/main.ts\u001b[0m:\u001b[93m2\u001b[0m:\u001b[93m14\u001b[0m - \u001b[91merror\u001b[0m \u001b[90mTS2322:\u001b[0m Type 'number' is not assignable to type 'string'.\n\n\u001b[7m2\u001b[0m export const");
  // eslint-disable-next-line no-control-regex
  expect(text.replace(/\u001b\[\d+m/g, "").replace(/ in [\d.]+ s\.$/, "")).toBe(`src/main.ts:2:14 - error TS2322: Type 'number' is not assignable to type 'string'.

2 export const width: string = size.width;
               ~~~~~

src/theme.ts:5:1 - error pure-modules: \`applyTheme\` runs as soon as this file is imported, and it assigns to \`document.title\`.

5 applyTheme("dark");
  ~~~~~~~~~~~~~~~~~~~

  src/theme.ts:2:2
    2  document.title = name;
       ~~~~~~~~~~~~~~
    \`document.title\` is changed here.

  Importing a file should only define things. Move this into a function, and call it where it is needed.

src/theme.ts:6:42 - error TS2322: Type 'string' is not assignable to type 'number'.

6 export const size: { width: number } = { width: "1" };
                                           ~~~~~

  src/theme.ts:6:22
    6 export const size: { width: number } = { width: "1" };
                           ~~~~~
    The expected type comes from property 'width' which is declared here on type '{ width: number; }'

Found 3 errors in 2 files.

Errors  Files
     1  src/main.ts:2
     2  src/theme.ts:5

Checked 2 files`);

  const plain = await run(files, "--pretty", "false");
  expect(plain).toEqual(await run(files));
  expect(plain.lines).toHaveLength(5);
  const { runs } = JSON.parse((await run(files, "--format", "sarif")).lines.join("\n"));
  expect(runs[0].results[1].relatedLocations).toMatchObject([{ physicalLocation: { artifactLocation: { uri: "file:///src/theme.ts" }, region: { startLine: 2, startColumn: 2 } }, message: { text: "`document.title` is changed here." } }]);
}, 60_000);

test.runIf(isChecker)("names the code of a library that has an effect on import, and shows the import", async () => {
  const { lines } = await run(
    {
      "src/a.ts": `import { add } from "patched";\nexport const one = add(0, 1);\n`,
      "src/main.ts": `import { one } from "./a.js";\nexport const two = one + 1;\n`,
      "node_modules/patched/package.json": { name: "patched", version: "1.0.0", type: "module", main: "index.js", types: "index.d.ts" },
      "node_modules/patched/index.js": `export const add = (a, b) => a + b;\nwindow.fetch = 1;\n`,
      "node_modules/patched/index.d.ts": `export declare const add: (a: number, b: number) => number;\n`,
      "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, check: [{ files: "src/main.ts", rules: { "pure-modules": true } }] };`,
    },
    "--pretty",
  );
  // eslint-disable-next-line no-control-regex
  const text = lines.join("\n").replace(/\u001b\[\d+m/g, "");
  expect(text).toContain("Importing this file also imports `./a.js`, which imports `patched`, which assigns to `window.fetch` (patched/index.js:2).\n");
  expect(text).toMatch(/ {2}src\/a\.ts:1:21\n.*\n.*\n +`patched` is imported here\./);
  expect(text).toContain('add `{ path: "patched", effects: [mutates(global("fetch"))] }` to `allow`');
}, 60_000);
