import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { basename } from "node:path";
import { test } from "node:test";
import { ESLint } from "eslint";

/** What the command prints. It ends with an exit code of 1, because there are mistakes. */
const check = () =>
  new Promise((resolve) => {
    execFile("pnpm", ["exec", "pure-program", "check", "--format", "sarif"], { cwd: `${import.meta.dirname}/..` }, (_, output) => resolve(JSON.parse(output).runs[0].results));
  });

const lint = async (overrideConfig = {}) => {
  const results = await new ESLint({ cwd: `${import.meta.dirname}/..`, overrideConfig }).lintFiles("src");
  return results.flatMap(({ filePath, messages }) => messages.map(({ message }) => `${basename(filePath)}: ${message}`));
};

const importing = "Importing this module must not have side effects, but this";
const page = [
  `App.vue: ${importing} imports \`./Page.vue\`, which uses a function that cannot be traced: \`const loadedAt = new Date();\` (src/Page.vue:3).`,
];

test("reports each mistake, and nothing else", async () => {
  const start = "Mistakes.vue: A computed property may only read reactive values, but this";
  assert.deepEqual(await lint(), [
    `App.vue: ${importing} imports \`./Banner.vue\`, which imports the styles in \`./Banner.css\` (src/Banner.vue:2).`,
    ...page,
    `Banner.vue: ${importing} imports the styles in \`./Banner.css\` (src/Banner.vue:2).`,
    `${start} reads \`clicks\`, which can change (src/Mistakes.vue:17).`,
    `${start} calls \`isEven\`, which reads \`clicks\`, which can change (src/Mistakes.vue:20).`,
    `${start} calls \`Date\` (src/Mistakes.vue:24).`,
    `${start} calls \`props.names.sort\` (src/Mistakes.vue:27).`,
    `${start} assigns to \`clicks\` (src/Mistakes.vue:31).`,
    `Page.vue: ${importing} calls \`Date\` (src/Page.vue:3).`,
  ]);
});

test("accepts styles in components with a setting", async () => {
  const problems = await lint({ settings: { "pure-program": { effects: { "*.css": { import: { effects: [] } } } } } });
  assert.deepEqual(problems.filter((problem) => problem.includes(importing)), [
    ...page,
    `Page.vue: ${importing} calls \`Date\` (src/Page.vue:3).`,
  ]);
});

test("checks tags in comments", async () => {
  const eslint = new ESLint({ cwd: `${import.meta.dirname}/..`, overrideConfig: { rules: { "pure-program/require-pure": "error" } } });
  const code = `<script setup lang="ts">
/** @pure */
const add = (n: number) => n + 1;
/** @pure */
const log = () => console.log(add(1));
const run = (/** @noThrow */ f: () => void) => f();
run(log);
</script>

<template><p>{{ add(1) }}</p></template>`;
  const [{ messages }] = await eslint.lintText(code, { filePath: `${import.meta.dirname}/../src/Cart.vue` });
  assert.deepEqual(messages.map(({ line, message }) => [line, message]), [
    [5, "This function must be `@pure`, but it calls `console.log` (src/Cart.vue:5)."],
  ]);
});

test("`pure-program check` finds the same in modules, and knows the types in .vue files", async () => {
  assert.deepEqual(
    (await check()).map(({ message, locations: [{ physicalLocation }] }) => `${basename(physicalLocation.artifactLocation.uri)}: ${message.text}`),
    [
      `App.vue: ${importing} imports \`./Banner.vue\`, which imports the styles in \`./Banner.css\` (src/Banner.vue:2).`,
      `App.vue: ${importing} imports \`./Page.vue\`, which calls \`Date\` (src/Page.vue:3).`,
      `Banner.vue: ${importing} imports the styles in \`./Banner.css\` (src/Banner.vue:2).`,
      `Page.vue: ${importing} calls \`Date\` (src/Page.vue:3).`,
    ],
  );
});
