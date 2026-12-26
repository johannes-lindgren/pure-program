import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { basename } from "node:path";
import { test } from "node:test";
import { ESLint } from "eslint";
import { reactImports } from "pure-program";

/** What the command prints. It ends with an exit code of 1, because there are mistakes. */
const check = () =>
  new Promise((resolve) => {
    execFile(process.execPath, ["node_modules/pure-program/bin/pure-program.js", "check", "--format", "sarif"], { cwd: `${import.meta.dirname}/..` }, (_, output) => resolve(JSON.parse(output).runs[0].results));
  });

const lint = async (overrideConfig = {}) => {
  const results = await new ESLint({ cwd: `${import.meta.dirname}/..`, overrideConfig }).lintFiles("src");
  // ESLint gives the files in another order on Windows
  return results
    .map(({ filePath, messages }) => ({ file: basename(filePath), messages }))
    .toSorted((a, b) => (a.file < b.file ? -1 : 1))
    .flatMap(({ file, messages }) => messages.map(({ line, message }) => `${file}:${line}: ${message}`));
};

const ONLY_HOOKS = "Components and hooks may use other hooks, but have no other effects while they render.";

const UNSAFE = "Nothing checks that this is not `null` or `undefined`. Check it in code instead of with `!`.";

const RENDERED = "is used in JSX here, which needs a function with no other effects than `react:hook`, `readsReactive`, but it";

test("reports each mistake, and nothing else", async () => {
  assert.deepEqual(await lint(), [
    "Banner.tsx:1: Importing this file also imports the styles in `./Banner.css` (src/Banner.tsx:1). Import it in the file that starts the program instead, or accept it in the config: add `{ path: \"./Banner.css\", effects: [\"sideEffect\"] }` to `allow` of `pure-modules`.",
    `Clock.tsx:36: \`FrozenClock\` calls \`timeNow\` → \`Date\` (src/Clock.tsx:5). ${ONLY_HOOKS}`,
    `Clock.tsx:39: \`OpenedCount\` reads \`opened\`, which can change (src/Clock.tsx:45). ${ONLY_HOOKS}`,
    `Clock.tsx:50: \`RefCount\` reads \`count.current\`, which can change (src/Clock.tsx:52). ${ONLY_HOOKS}`,
    // Sorting the state in `useMemo` breaks both parts of the rule.
    `Mistakes.tsx:14: \`Mistakes\` calls \`names.sort\` (src/Mistakes.tsx:18). ${ONLY_HOOKS}`,
    `Mistakes.tsx:14: \`Mistakes\` calls \`Math.random\` (src/Mistakes.tsx:21). ${ONLY_HOOKS}`,
    `Mistakes.tsx:14: \`Mistakes\` calls \`withTimestamp\` → \`Date\` (src/Mistakes.tsx:6). ${ONLY_HOOKS}`,
    `Mistakes.tsx:14: \`Mistakes\` reads \`renders\`, which can change (src/Mistakes.tsx:40). ${ONLY_HOOKS}`,
    "Mistakes.tsx:18: `useMemo` needs a pure function, but this calls `names.sort` (src/Mistakes.tsx:18).",
    "Mistakes.tsx:20: `React.useMemo` needs a pure function, but this calls `withTimestamp` → `Date` (src/Mistakes.tsx:6).",
    "Mistakes.tsx:21: `useState` needs a pure function, but this calls `Math.random` (src/Mistakes.tsx:21).",
    "Mistakes.tsx:22: `useReducer` needs a pure function, but this assigns to `renders` (src/Mistakes.tsx:9).",
    "Mistakes.tsx:26: `setNames` needs a pure function, but this calls `old.push` (src/Mistakes.tsx:27).",
    `People.tsx:4: \`People\` calls \`parseLoggedPeople\` → \`console.log\` (src/parsePeople.ts:13). ${ONLY_HOOKS}`,
    "People.tsx:6: `useMemo` needs a pure function, but this calls `parseLoggedPeople` → `console.log` (src/parsePeople.ts:13).",
    "Visit.tsx:2: Importing this file also imports `./visits.js`, which calls `listen` → `window.addEventListener` (src/visits.ts:7). Importing a file should only define things. Move that code into a function, and call it where it is needed.",
    `Visit.tsx:11: ${UNSAFE}`,
    // The components with mistakes are also reported where they are rendered.
    `main.tsx:12: ${UNSAFE}`,
    `main.tsx:19: \`People\` ${RENDERED} calls \`parseLoggedPeople\` → \`console.log\` (src/parsePeople.ts:13).`,
    `main.tsx:20: \`Mistakes\` ${RENDERED} calls \`names.sort\` (src/Mistakes.tsx:18).`,
    `main.tsx:21: \`FrozenClock\` ${RENDERED} calls \`timeNow\` → \`Date\` (src/Clock.tsx:5).`,
    `main.tsx:22: \`OpenedCount\` ${RENDERED} reads \`opened\`, which can change (src/Clock.tsx:45).`,
    `main.tsx:23: \`RefCount\` ${RENDERED} reads \`count.current\`, which can change (src/Clock.tsx:52).`,
    "visits.ts:4: `Date.now` runs as soon as this file is imported, and it reads the clock (src/visits.ts:4). Importing a file should only define things. Move this into a function, and call it where it is needed.",
    "visits.ts:9: `listen` runs as soon as this file is imported, and it calls `window.addEventListener` (src/visits.ts:7). Importing a file should only define things. Move this into a function, and call it where it is needed.",
  ]);
});

test("accepts styles in components with an option", async () => {
  const usual = await lint();
  const problems = await lint({ rules: { "pure-program/pure-modules": ["error", { allow: [...reactImports, { path: "*.css", effects: ["sideEffect"] }], scripts: [{ path: "src/main.tsx" }] }] } });
  assert.deepEqual(problems, usual.filter((problem) => !problem.startsWith("Banner.tsx")));
});

test("`pure-program check` finds the same", async () => {
  const problems = (await check()).map(({ message, locations: [{ physicalLocation }] }) => `${basename(physicalLocation.artifactLocation.uri)}:${physicalLocation.region.startLine}: ${message.text}`);
  assert.deepEqual(problems.toSorted(), (await lint()).toSorted());
});
