/** Files that TypeScript cannot read, but a content mapper can. The mapper here is made up, because nothing may only work for one framework. */
import { correctnessOf } from "@pure-program/checker";
import { existsSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { isDeepStrictEqual } from "node:util";
import { expect, test } from "vitest";
import { cards } from "./mapper.js";
import { shortened } from "../../checker/test/shortened.js";
import { createRepo, library, OPTIONS, type Files, withoutRoot } from "./repo.js";

const isChecker = process.env["CHECKER"] !== undefined;
const { check } = isChecker ? await import("../src/check.js") : { check: undefined };

const compilerOptions = { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023", "DOM"], strict: true, ...OPTIONS, types: [] };
const tsconfig = { compilerOptions, include: ["src"], contentMappers: [{ package: "cards" }] };
const configWith = (cards: string): string => `import { browser } from "pure-program"; export default { effects: { platform: browser }, contentMappers: { cards: ${cards} }, check: [{ rules: { "pure-modules": true } }] };`;

const project: Files = {
  ...cards,
  "package.json": { name: "app", devDependencies: { cards: "1.2.3" } },
  "tsconfig.json": tsconfig,
  "pure-program.config.ts": configWith(`{ extensions: [".card"] }`),
};

const checkIn = (root: string, args: string[]): { code: number; lines: string[] } => {
  const lines: string[] = [];
  const code = check!(args, root, (text) => lines.push(...text.split("\n")));
  return { code, lines: lines.map((line) => shortened(withoutRoot(line, root)).replace(/ \([\d.]+ s\)$/, "")) };
};

const run = (files: Files, ...args: string[]) => checkIn(createRepo({ ...project, ...files }).root, args);
/** Only the problems. */
const problemsIn = (files: Files): string[] => run(files, "--runExternalCode").lines.slice(0, -2);

const card = `---
import { now } from "./clock.js";
export const data = JSON.parse("");
export const size: string = 1;
/** @pure */
export const late = () => now();
---
Hello {data.name}, {nope}, {size!}
`;
const files = { "src/a.card": card, "src/clock.ts": `export const now = () => Date.now();\n`, "src/b.ts": `import Card, { size } from "./a.card";\nexport const b: number = size;\nexport { Card };\n` };

test.runIf(isChecker)("finds everything where somebody wrote it, and nothing in what the mapper adds", () => {
  const expected = [
    "src/a.card:4:14 Type 'number' is not assignable to type 'string'. (TS2322) [types]",
    "src/a.card:6:21 This function must be `@pure`, but it calls `now` → `Date.now` (src/clock.ts:1). [require-pure]",
    "src/a.card:8:8 `data` has the type `any`, so nothing checks that reading a property of it works. [no-unsafe-any]",
    "src/a.card:8:21 Cannot find name 'nope'. (TS2304) [types]",
    "src/a.card:8:29 Nothing checks that this is not `null` or `undefined`. Check it in code instead of with `!`. [no-non-null]",
    "src/b.ts:2:14 Type 'string' is not assignable to type 'number'. (TS2322) [types]",
    "",
    "6 problems in 3 files",
  ];
  expect(run(files, "--runExternalCode", "--workers", "0").lines).toEqual(expected);
  expect(run(files, "--runExternalCode", "--workers", "2")).toEqual({ code: 1, lines: expected });
}, 60_000);

test.runIf(isChecker)("knows what a name is of which the mapper reads the value", () => {
  const script = `---
export const user = { value: { name: "Ada" } };
export const late = { value: () => Date.now() };
export const each = (/** @pure */ change: () => unknown) => change;
---
`;
  const shown = ["{$user.name}", "{!user.name}", "{$user!}", "{!user ? 1 : 2}", "{$user ? 1 : 2}", "{$user.nam}"].join("\n");
  expect(problemsIn({ "src/a.card": `${script}${shown}\n` }).map((problem) => problem.replace(/ .*(?= )/, ""))).toEqual([
    "src/a.card:8:3 [no-non-null]",
    "src/a.card:9:3 [no-unnecessary-condition]",
    "src/a.card:10:3 [no-unnecessary-condition]",
    "src/a.card:11:8 [types]",
  ]);
}, 60_000);

test.runIf(isChecker)("checks type guards, also those that need a copy of the code", () => {
  const guard = (test: string) => `(value: unknown): value is string => ${test}`;
  const [right, wrong] = [guard(`typeof value === "string"`), guard("value !== 1")];
  const code = `---\nexport const right = ${right};\nexport const wrong = ${wrong};\n---\n{${right}} {${wrong}}\n`;
  expect(problemsIn({ "src/a.card": code }).map((problem) => problem.replace(/ .*(?= )/, ""))).toEqual([
    "src/a.card:3:40 [no-unsafe-type-guard]",
    "src/a.card:5:85 [no-unsafe-type-guard]",
  ]);
}, 60_000);

test.runIf(isChecker)("all code runs on import, unless the settings say otherwise", () => {
  const files = { "src/a.card": `---\nconsole.log(1);\nexport const later = () => console.log(2);\n---\n{Math.random()} {() => Math.random()}\n`, "src/b.ts": `import Card from "./a.card";\nexport { Card };\n` };
  expect(problemsIn(files)).toEqual([
    "src/a.card:2:1 `console.log` writes to the console (src/a.card:2). [pure-modules]",
    "src/a.card:5:2 calls `Math.random` (src/a.card:5). [pure-modules]",
    "src/b.ts:1:1 imports `./a.card`, which calls `console.log` (src/a.card:2). [pure-modules]",
  ]);
  const later = (expression: string) => ({ ...files, "pure-program.config.ts": configWith(`{ extensions: [".card"], notOnImport: ${expression} }`) });
  expect(problemsIn(later(String.raw`/^---\n[^]*?\n---\n([^]*)/`))).toEqual([
    "src/a.card:2:1 `console.log` writes to the console (src/a.card:2). [pure-modules]",
    "src/b.ts:1:1 imports `./a.card`, which calls `console.log` (src/a.card:2). [pure-modules]",
  ]);
  expect(problemsIn(later("/[^]*/"))).toEqual([]);
  // A part of an expression is not enough.
  expect(problemsIn(later("/Math/g"))).toHaveLength(3);
}, 60_000);

test.runIf(isChecker)("comments accept an error in a mapped file, and only with a reason", () => {
  const code = (comment: string) => ({ "src/a.card": `---\n// ${comment}\nexport const a: any = 1;\n---\n` });
  expect(problemsIn(code("pure-program-ignore no-any: a test"))).toEqual([]);
  expect(problemsIn(code("a test"))).toEqual(["src/a.card:3:17 `any` turns off type checking. Use `unknown` instead, or the real type. [no-any]"]);
}, 60_000);

test.runIf(isChecker)("reports comments that hide errors, also those that only the mapper understands", () => {
  const files = { "src/a.card": `é {!hide!}\n`, "src/b.card": `---\n// @ts-ignore\nexport const a: string = 1;\n// pure-program-ignore no-any: a test\nexport const b: any = 1;\n---\n` };
  const withSetting = { ...files, "pure-program.config.ts": configWith(`{ extensions: [".card"], hidesErrors: /\\{!hide!\\}/ }`) };
  const hidden = "src/a.card:1:3 This comment hides type errors. Fix the error instead. [no-ts-comment]";
  const ignored = "src/b.card:2:1 `@ts-ignore` hides type errors. Fix the error instead. [no-ts-comment]";
  expect(problemsIn(files)).not.toContain(hidden);
  expect(problemsIn(withSetting)).toEqual(expect.arrayContaining([hidden, ignored]));
  const forbidden = run(withSetting, "--runExternalCode", "--no-ignores").lines;
  expect(forbidden.filter((line) => line.endsWith("[ignores]") || line.endsWith("[no-any]"))).toEqual([
    "src/a.card:1:3 This comment turns off errors, which `--no-ignores` does not allow. Fix the error instead. [ignores]",
    "src/b.card:2:1 `@ts-ignore` turns off errors, which `--no-ignores` does not allow. Fix the error instead. [ignores]",
    "src/b.card:4:1 `pure-program-ignore` turns off errors, which `--no-ignores` does not allow. Fix the error instead. [ignores]",
    "src/b.card:5:17 `any` turns off type checking. Use `unknown` instead, or the real type. [no-any]",
  ]);
}, 60_000);

test.runIf(isChecker)("gives places in the file that somebody wrote as SARIF", () => {
  const { lines } = run({ "src/a.card": card, "src/clock.ts": files["src/clock.ts"] }, "--runExternalCode", "--format", "sarif");
  const { runs } = JSON.parse(lines.join("\n")) as { runs: { results: { ruleId: string; locations: { physicalLocation: { region: object } }[] }[] }[] };
  const regions = runs[0]!.results.map(({ ruleId, locations }) => [ruleId, locations[0]!.physicalLocation.region]);
  expect(regions).toContainEqual(["no-non-null", { startLine: 8, startColumn: 29, endLine: 8, endColumn: 34 }]);
  expect(regions).toContainEqual(["types", { startLine: 8, startColumn: 21, endLine: 8, endColumn: 25 }]);
}, 60_000);

test.runIf(isChecker)("code without types only has effects", () => {
  expect(problemsIn({ "src/a.card": `---\n// untyped\nconst data = JSON.parse("");\nconsole.log(data.name);\n---\n` })).toEqual([
    "src/a.card:4:1 `console.log` writes to the console (src/a.card:4). [pure-modules]",
  ]);
}, 60_000);

const without = (key: "contentMappers", files: Files = {}): Files => {
  const { [key]: _, ...others } = tsconfig;
  return { "tsconfig.json": others, ...files };
};
const importing = { "src/a.card": `---\nconsole.log(1);\n---\n`, "src/b.ts": `import Card from "./a.card";\nexport { Card };\n` };

test.runIf(isChecker).each<[name: string, files: Files, args: string[], messages: RegExp[]]>([
  ["without the option", importing, [], [/^tsconfig\.json:.*Content mappers require the '--runExternalCode' command line flag/, /^src\/a\.card:1:1 Nothing reads this file/, /^src\/b\.ts:1:1 .*cannot be traced/]],
  ["without a mapper", without("contentMappers", importing), ["--runExternalCode"], [/^src\/a\.card:1:1 Nothing reads this file/, /^src\/b\.ts:1:18 Nothing reads `\.\/a\.card`, so nothing checks it/]],
  ["with a mapper that is not installed", { ...importing, "tsconfig.json": { ...tsconfig, contentMappers: [{ package: "gone" }] } }, ["--runExternalCode"], [/^tsconfig\.json:.*'gone' could not be resolved/, /^src\/a\.card:1:1 Nothing reads this file/]],
  ["if nothing imports it", without("contentMappers", { "src/a.card": "", "src/b.ts": "" }), ["--runExternalCode"], [/^src\/a\.card:1:1 Nothing reads this file/]],
  [
    "with a declaration that hides it",
    without("contentMappers", { ...importing, "src/cards.d.ts": `declare module "*.card" { const card: string; export default card; }` }),
    ["--runExternalCode"],
    [/^src\/a\.card:1:1 Nothing reads this file/, /^src\/b\.ts:1:18 Nothing reads `\.\/a\.card`, so nothing checks it/],
  ],
  [
    "with a declaration that hides it, and no settings",
    without("contentMappers", { ...importing, "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser } };`, "src/cards.d.ts": `declare module "*.card" { const card: string; export default card; }` }),
    ["--runExternalCode"],
    [/^src\/b\.ts:1:18 Nothing reads `\.\/a\.card`, so nothing checks it/],
  ],
  ["if the mapper crashes", { ...importing, "src/a.card": "crash" }, ["--runExternalCode"], [/^src\/a\.card:1:1 The content mapper 'cards' failed to transform this file/]],
  ["if the mapper fails", { ...importing, "src/a.card": "fail" }, ["--runExternalCode"], [/^src\/a\.card:1:1 The content mapper 'cards' failed to transform this file/]],
])("a file is never left out in silence, %s", (_, files, args, messages) => {
  const { code, lines } = run(files, ...args);
  for (const message of messages) expect(lines).toContainEqual(expect.stringMatching(message));
  expect(code).toBe(1);
}, 60_000);

test.runIf(isChecker)("checks files that the project does not include, but imports", () => {
  expect(problemsIn({ ...importing, "tsconfig.json": { ...tsconfig, include: ["src/*.ts"] } })).toEqual([
    "src/a.card:2:1 `console.log` writes to the console (src/a.card:2). [pure-modules]",
    "src/b.ts:1:1 imports `./a.card`, which calls `console.log` (src/a.card:2). [pure-modules]",
  ]);
}, 60_000);

test.runIf(isChecker)("follows files of a package, but does not check them", () => {
  const button = `---\nconsole.log(1);\nexport const a: any = 1;\n---\n`;
  const files = { ...library("buttons", "1.0.0", { "Button.card": button }), "src/b.ts": `import Button from "buttons/Button.card";\nexport { Button };\n` };
  const problems = problemsIn(files);
  expect(problems).toEqual([expect.stringMatching(/^src\/b\.ts:1:1 .*`buttons/)]);
}, 60_000);

test.runIf(isChecker).each([
  [`"cards"`, "must be an object"],
  [`{ extension: ".card" }`, 'has no option "extension"'],
  [`{ extensions: ["card"] }`, "must be a list such as"],
  [`{ notOnImport: "a" }`, "notOnImport must be a regular expression"],
  [`{ hidesErrors: "a" }`, "hidesErrors must be a regular expression"],
])("the setting %s is an error", (setting, message) => {
  const { code, lines } = run({ "src/a.ts": "", "pure-program.config.ts": configWith(setting) });
  expect(lines.join("\n")).toContain(message);
  expect(code).toBe(2);
}, 60_000);

test.runIf(isChecker)("the config can allow to run mappers", () => {
  const expected = run(files, "--runExternalCode");
  const withConfig = (config: string) => run({ ...files, "pure-program.config.ts": `import { browser } from "pure-program"; export default { effects: { platform: browser }, ...${config} };` });
  expect(withConfig("{ runExternalCode: true }")).toEqual(expected);
  expect(withConfig("{ extends: [{ runExternalCode: true }] }")).toEqual(expected);
  expect(withConfig("{ extends: [{ runExternalCode: true }], runExternalCode: false }").lines.join("\n")).toContain("require the '--runExternalCode'");
  const { code, lines } = withConfig(`{ runExternalCode: "yes" }`);
  expect(lines.join("\n")).toContain("runExternalCode must be true or false");
  expect(code).toBe(2);
}, 60_000);

test("a linter hears of errors in mapped files, and if they cannot be checked", () => {
  const { root, write } = createRepo({ ...project, ...files, "src/other.card": "" });
  const find = (name: string, text: string, mayRun = true) => correctnessOf(join(root, "src", name), text, join(root, "tsconfig.json"), mayRun)?.map(({ rule, start }) => [rule, start]);
  const expected = [["no-unsafe-any", card.indexOf("data.name")], ["no-non-null", card.indexOf("size!")]];
  expect(find("a.card", card)).toEqual(expected);
  // Not saved.
  expect(find("a.card", `---\nexport const a: any = 1;\n---\n`)).toEqual([["no-any", 20]]);
  expect(() => find("a.card", card, false)).toThrow("Allow that with `runExternalCode: true`");
  write({ "src/other.card": "crash" });
  expect(() => find("a.card", card)).toThrow("The content mapper 'cards' failed");
}, 60_000);

test.runIf(isChecker)("keeps the result until the mapper or what it can read changes", () => {
  const { root, write, read } = createRepo({ ...project, ...files });
  const results = join(root, "node_modules/.cache/pure-program/results");
  const kept = () => (existsSync(results) ? readdirSync(results).map((name) => [name, statSync(join(results, name)).mtimeMs]) : []);
  /** Whether a message is there that only the new mapper has, and whether a new result was stored. */
  const checkAgain = (): { hasNews: boolean; isNew: boolean } => {
    const before = kept();
    const { lines } = checkIn(root, ["--runExternalCode"]);
    return { hasNews: lines.some((line) => line.includes("from the new mapper")), isNew: !isDeepStrictEqual(kept(), before) };
  };
  expect(checkAgain()).toEqual({ hasNews: false, isNew: true });
  expect(checkAgain()).toEqual({ hasNews: false, isNew: false });
  // This package belongs to the project, and a mapper could look for its version.
  write({ "node_modules/other/package.json": { name: "other", version: "1.0.0" } });
  expect(checkAgain()).toEqual({ hasNews: false, isNew: true });
  write({ "node_modules/cards/server.js": read("node_modules/cards/server.js").replace("diagnostics: []", 'diagnostics: [{ messageText: "from the new mapper", start: 0, length: 1, code: 1 }]') });
  expect(checkAgain()).toEqual({ hasNews: true, isNew: true });
  expect(checkAgain()).toEqual({ hasNews: true, isNew: false });
}, 60_000);
