import assert from "node:assert/strict";
import { basename } from "node:path";
import { test } from "node:test";
import { ESLint } from "eslint";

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
  const problems = await lint({ settings: { "pure-program": { effects: { "*.css": "pure" } } } });
  assert.deepEqual(problems.filter((problem) => problem.includes(importing)), [
    ...page,
    `Page.vue: ${importing} calls \`Date\` (src/Page.vue:3).`,
  ]);
});
