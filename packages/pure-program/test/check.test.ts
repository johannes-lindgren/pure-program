/** `pure-program check`, from the config to the exit code. */
import { expect, test } from "vitest";
import { createRepo, library, OPTIONS, type Files } from "./repo.js";

// TypeScript 7 is needed for this, which the other half of the tests does not have.
const isChecker = process.env["CHECKER"] !== undefined;
const { check } = isChecker ? await import("../src/check.js") : { check: undefined };

const run = async (files: Files, ...args: string[]): Promise<{ code: number; lines: string[] }> => {
  const repo = createRepo(files);
  const lines: string[] = [];
  const code = check!(args, repo.root, (line) => lines.push(...line.split("\n")));
  return { code, lines: lines.map((line) => line.replaceAll(repo.root, "").replace(/ \([\d.]+ s\)$/, "")) };
};

const clock = `export const now = () => Date.now();\n`;

test.runIf(isChecker)("reports type errors, effects and unsafe code together, in the order of the files", async () => {
  const { code, lines } = await run({
    "src/b.ts": `import { now } from "./clock.js";\nexport const later: string = 1;\n/** @pure */\nexport const f = () => now();\n`,
    "src/a.ts": `export const a = JSON.parse("") as string;\nconsole.log(a);\n`,
    "src/clock.ts": clock,
    "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023", "DOM"], strict: true, ...OPTIONS, types: [] }, include: ["src"] },
    "pure-program.config.ts": `export default { check: [{ files: "src/a.ts", rules: { "pure-modules": true } }] };`,
  });
  expect(lines).toEqual([
    "src/a.ts:1:18 Nothing checks that this has the type `string`. Check it in code, or give the value the right type where it is made. [no-assertion]",
    "src/a.ts:2:1 Importing this module must not have side effects, but this calls `console.log` (src/a.ts:2). [pure-modules]",
    "src/b.ts:2:14 Type 'number' is not assignable to type 'string'. (TS2322) [types]",
    "src/b.ts:4:18 This function must be `@pure`, but it calls `now` → `Date.now` (src/clock.ts:1). [require-pure]",
    "",
    "4 problems in 3 files",
  ]);
  expect(code).toBe(1);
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

test.runIf(isChecker)("needs an effect file for a library, and says so once", async () => {
  const files = {
    "package.json": { name: "app", dependencies: { math: "1.0.0", tools: "2.0.0" } },
    "src/a.ts": `import { add } from "math";\n/** @pure */\nexport const f = () => add();\n/** @pure */\nexport const g = () => add();\n`,
    "src/b.ts": `import { add } from "math";\nimport { one } from "tools";\n/** @pure */\nexport const f = () => add();\n/** @pure */\nexport const g = () => one();\n`,
    ...library("math", "1.0.0", { "index.js": `export const add = () => 1;`, "index.d.ts": `export declare const add: () => number;` }),
    ...library("tools", "2.0.0", { "index.js": `export const one = () => 1;`, "index.d.ts": `export declare const one: () => number;` }),
  };
  expect(await run(files)).toEqual({
    code: 1,
    lines: [
      "src/a.ts:3:18 No effects are known for `math` 1.0.0. Run `pure-program generate math`. The code here calls `add` (src/a.ts:3). So does code at 2 other places. [require-pure]",
      "src/b.ts:6:18 No effects are known for `tools` 2.0.0. Run `pure-program generate tools`. The code here calls `one` (src/b.ts:6). [require-pure]",
      "",
      "2 problems in 2 files",
    ],
  });
  const repo = createRepo(files);
  repo.generate("math", "tools");
  expect(check!([], repo.root, () => {})).toBe(0);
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
  ["a mistake in the config", { "src/a.ts": "", "pure-program.config.ts": `export default { check: [{ rules: { "no-anny": true } }] };` }, [], 'there is no rule "no-anny"'],
])("%s is an error", async (_, files, args, message) => {
  const { code, lines } = await run(files, ...args);
  expect(lines.join("\n")).toContain(message);
  expect(code).toBe(2);
}, 60_000);

test("ESLint takes a config with `check` too", async () => {
  const repo = createRepo({ "src/a.ts": "", "pure-program.config.ts": `export default { check: [{ rules: { correctness: true } }] };` });
  expect(await repo.lint("src/a.ts")).toEqual([]);
}, 60_000);

const vue = library("vue", "3.5.0", {
  "index.js": `export const ref = (value) => ({ value });`,
  "index.d.ts": `export interface DefineComponent<A = {}, B = {}, C = any> { new (): { $props: A; $data: B; other: C } }\nexport declare const ref: <T>(value: T) => { value: T };\ndeclare global { const defineProps: <T>() => T }`,
});

test.runIf(isChecker)("reads the scripts of .vue files", async () => {
  const files: Files = {
    ...vue,
    "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023", "DOM"], strict: true, ...OPTIONS, types: [] }, include: ["src"] },
    ...library("buttons", "1.0.0", { "Button.vue": `<script setup>\nconsole.log(1);\n</script>\n` }),
    "package.json": { name: "app", dependencies: { vue: "3.5.0", buttons: "1.0.0" } },
    "pure-program.config.ts": `export default { effects: { vue: { import: { effects: [] } } }, check: [{ rules: { "pure-modules": true } }, { files: "src/Loose.vue", rules: { correctness: false } }] };`,
    "src/main.ts": `import App from "./App.vue";\nimport { limit } from "./Both.vue";\nimport Button from "buttons/Button.vue";\nexport const all = [App, Button];\nexport const text: string = limit;\n`,
    // The setup runs for each component, and its types depend on the template.
    "src/App.vue": `<template>\n  <p>{{ name }} as string</p>\n</template>\n\n<script setup lang="ts">\nimport Both from "./Both.vue";\nconst props = defineProps<{ name?: string }>();\nconsole.log(props.name!);\nconst wrong: number = "";\n/** @pure */\nconst now = () => Date.now();\n// pure-program-ignore no-any: a reason\nlet other: any;\n</script>\n`,
    "src/Both.vue": `<script lang="ts">\nexport const limit = 1;\nconsole.log(limit);\nexport default { name: "Both" };\n</script>\n<script setup lang="ts">\nconsole.log(2);\n</script>\n`,
    "src/Loose.vue": `<script setup lang="ts">\nlet other: any;\n</script>\n`,
    "src/Script.vue": `<script>\nimport "./main";\nconst data = JSON.parse("");\nconsole.log(data.name);\nexport default {};\n</script>\n`,
    "src/View.vue": `<script setup lang="tsx">\nconst size = [1][0]!;\n</script>\n`,
    "src/Empty.vue": `<template><p /></template>\n`,
  };
  const expected = [
    "src/App.vue:6:1 Importing this module must not have side effects, but this imports `./Both.vue`, which calls `console.log` (src/Both.vue:3). [pure-modules]",
    "src/App.vue:8:13 Nothing checks that this is not `null` or `undefined`. Check it in code instead of with `!`. [no-non-null]",
    "src/App.vue:11:13 This function must be `@pure`, but it calls `Date.now` (src/App.vue:11). [require-pure]",
    "src/Both.vue:3:1 Importing this module must not have side effects, but this calls `console.log` (src/Both.vue:3). [pure-modules]",
    "src/Script.vue:2:1 Importing this module must not have side effects, but this imports `./main` → `./Both.vue`, which calls `console.log` (src/Both.vue:3). [pure-modules]",
    "src/Script.vue:4:1 Importing this module must not have side effects, but this calls `console.log` (src/Script.vue:4). [pure-modules]",
    "src/View.vue:2:14 Nothing checks that this is not `null` or `undefined`. Check it in code instead of with `!`. [no-non-null]",
    "src/main.ts:1:1 Importing this module must not have side effects, but this imports `./App.vue` → `./Both.vue`, which calls `console.log` (src/Both.vue:3). [pure-modules]",
    "src/main.ts:2:1 Importing this module must not have side effects, but this imports `./Both.vue`, which calls `console.log` (src/Both.vue:3). [pure-modules]",
    "src/main.ts:5:14 Type 'number' is not assignable to type 'string'. (TS2322) [types]",
    "",
    "10 problems in 7 files",
  ];
  expect((await run(files, "--workers", "0")).lines).toEqual(expected);
  expect((await run(files, "--workers", "2")).lines).toEqual(expected);
}, 60_000);

test.runIf(isChecker)("finds .vue files next to the project, and leaves out those that nobody wrote", async () => {
  const { lines } = await run(
    {
      ...vue,
      ".git/HEAD": "",
      "app/tsconfig.json": { compilerOptions: { strict: true, ...OPTIONS, module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023"], types: [] } },
      "app/a.ts": `import { size } from "../shared/Box.vue";\nexport const a: string = size;\n`,
      "shared/Box.vue": `<script lang="ts">\nexport const size = 1;\n</script>\n`,
    },
    "app",
  );
  expect(lines).toEqual(["app/a.ts:2:14 Type 'number' is not assignable to type 'string'. (TS2322) [types]", "", "1 problem in 1 file"]);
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
