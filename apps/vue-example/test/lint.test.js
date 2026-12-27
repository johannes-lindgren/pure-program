import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { basename } from "node:path";
import { test } from "node:test";
import { ESLint } from "eslint";
import { vueImports } from "pure-program";

/** What the command prints. It ends with an exit code of 1, because there are mistakes. */
const check = () =>
  new Promise((resolve) => {
    execFile(process.execPath, ["node_modules/pure-program/bin/pure-program.js", "check", "--format", "sarif"], { cwd: `${import.meta.dirname}/..` }, (_, output) => resolve(JSON.parse(output).runs[0].results));
  });

const placeOf = ({ locations: [{ physicalLocation: { artifactLocation, region } }] }) => `${basename(artifactLocation.uri)}:${region.startLine}:${region.startColumn}`;

const lint = async (overrideConfig = {}) => {
  const results = await new ESLint({ cwd: `${import.meta.dirname}/..`, overrideConfig }).lintFiles("src");
  return results.flatMap(({ filePath, messages }) => messages.map(({ message }) => `${basename(filePath)}: ${message}`));
};

const move = (code) => `Importing a file should only define things. Move ${code} into a function, and call it where it is needed.`;
const accept = "Import it in the file that starts the program instead, or accept it in the config: add `{ path: \"./Banner.css\", effects: [\"sideEffect\"] }` to `allow` of `pure-modules`.";
const page = [
  `App.vue: Importing this file also imports \`./Page.vue\`, which uses a function that cannot be traced: \`const loadedAt = new Date();\` (src/Page.vue:3). ${move("that code")}`,
];

test("reports each mistake, and nothing else", async () => {
  const start = "Mistakes.vue: A computed property may only read reactive values, but this";
  assert.deepEqual(await lint(), [
    `App.vue: Importing this file also imports \`./Banner.vue\`, which imports the styles in \`./Banner.css\` (src/Banner.vue:2). ${accept}`,
    ...page,
    `Banner.vue: Importing this file also imports the styles in \`./Banner.css\` (src/Banner.vue:2). ${accept}`,
    `${start} reads \`clicks\`, which can change (src/Mistakes.vue:17).`,
    `${start} calls \`isEven\`, which reads \`clicks\`, which can change (src/Mistakes.vue:20).`,
    `${start} calls \`Date\` (src/Mistakes.vue:24).`,
    `${start} calls \`props.names.sort\` (src/Mistakes.vue:27).`,
    `${start} assigns to \`clicks\` (src/Mistakes.vue:31).`,
    `Page.vue: \`Date\` runs as soon as this file is imported, and it reads the clock (src/Page.vue:3). ${move("this")}`,
    "WrongTemplate.vue: Nothing checks that this is not `null` or `undefined`. Check it in code instead of with `!`.",
    "WrongTemplate.vue: `letter.toUppercase` has the type `any`, so nothing checks that calling it works.",
  ]);
});

test("accepts styles in components with an option", async () => {
  const problems = await lint({ rules: { "pure-program/pure-modules": ["error", { allow: [...vueImports, { path: "*.css", effects: ["sideEffect"] }], scripts: [{ path: "src/main.ts" }] }] } });
  assert.deepEqual(problems.filter((problem) => problem.includes("imported, and it") || problem.includes("Importing this file")), [
    ...page,
    `Page.vue: \`Date\` runs as soon as this file is imported, and it reads the clock (src/Page.vue:3). ${move("this")}`,
  ]);
});

test("checks tags in comments", async () => {
  const eslint = new ESLint({ cwd: `${import.meta.dirname}/..`, overrideConfig: { rules: { "pure-program/require-pure": "error" } } });
  const code = `<script setup lang="ts">
/** @pure */
const add = (n: number) => n + 1;
/** @pure */
const log = () => console.log(add(1));
const run = (/** @effects log */ f: () => void) => f();
run(log);
</script>

<template><p>{{ add(1) }}</p></template>`;
  const [{ messages }] = await eslint.lintText(code, { filePath: `${import.meta.dirname}/../src/Cart.vue` });
  assert.deepEqual(messages.map(({ line, message }) => [line, message]), [
    [5, "This function must be `@pure`, but it calls `console.log` (src/Cart.vue:5)."],
  ]);
});

test("checks nothing in ESLint if it may not run the content mapper", async () => {
  const problems = await lint({ settings: { "pure-program": { runExternalCode: false } } });
  assert.ok(problems.some((problem) => problem.includes("The correctness of this file could not be checked. The `tsconfig.json` names content mappers")));
});

test("`pure-program check` finds the same in modules, and mistakes in templates", async () => {
  const problems = await check();
  assert.deepEqual(
    problems.filter(({ ruleId }) => ruleId === "pure-modules").map((problem) => `${placeOf(problem).split(":")[0]}: ${problem.message.text}`),
    [
      `App.vue: Importing this file also imports \`./Banner.vue\`, which imports the styles in \`./Banner.css\` (src/Banner.vue:2). ${accept}`,
      `App.vue: Importing this file also imports \`./Page.vue\`, which calls \`Date\` (src/Page.vue:3). ${move("that code")}`,
      `Banner.vue: Importing this file also imports the styles in \`./Banner.css\` (src/Banner.vue:2). ${accept}`,
      `Page.vue: \`Date\` runs as soon as this file is imported, and it reads the clock (src/Page.vue:3). ${move("this")}`,
    ],
  );
  assert.deepEqual(
    problems.filter(({ ruleId }) => ruleId !== "pure-modules").map((problem) => `${placeOf(problem)} ${/\((TS\d+)\)$/.exec(problem.message.text)?.[1] ?? problem.message.text}`),
    [
      "WrongTemplate.vue:13:11 TS2322",
      "WrongTemplate.vue:14:4 TS2345",
      "WrongTemplate.vue:15:9 TS2339",
      "WrongTemplate.vue:16:9 Nothing checks that this is not `null` or `undefined`. Check it in code instead of with `!`.",
      "WrongTemplate.vue:17:9 TS18048",
      "WrongTemplate.vue:18:49 `letter.toUppercase` has the type `any`, so nothing checks that calling it works.",
      "WrongTemplate.vue:18:56 TS2551",
      "WrongTemplate.vue:19:4 TS2345",
    ],
  );
});

test("Oxlint finds the same as `pure-program check`, apart from errors of TypeScript", async () => {
  const cwd = `${import.meta.dirname}/..`;
  const output = await new Promise((resolve) => {
    execFile(process.execPath, ["node_modules/oxlint/bin/oxlint", "--format", "json"], { cwd }, (_, output) => resolve(output));
  });
  const found = JSON.parse(output).diagnostics.filter(({ code }) => code === "pure-program(check)");
  const places = found.map(({ filename, message, labels: [{ span }] }) => {
    // Oxlint cannot show places in templates, so the message has those.
    const [, line = span.line, column = span.column] = /^Line (\d+), column (\d+): /.exec(message) ?? [];
    return `${basename(filename)}:${line}:${column} ${/\[([\w-]+)\]$/.exec(message)[1]}`;
  });
  const expected = (await check()).filter(({ ruleId }) => ruleId !== "types").map((problem) => `${placeOf(problem)} ${problem.ruleId}`);
  assert.ok(expected.length > 0);
  assert.deepEqual(places.sort(), expected.sort());
});
