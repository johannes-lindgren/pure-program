import assert from "node:assert/strict";
import { basename } from "node:path";
import { test } from "node:test";
import { ESLint } from "eslint";

const lint = async (overrideConfig = {}) => {
  const results = await new ESLint({ cwd: `${import.meta.dirname}/..`, overrideConfig }).lintFiles("src");
  return results.flatMap(({ filePath, messages }) =>
    messages.map(({ line, message }) => `${basename(filePath)}:${line}: ${message}`),
  );
};

test("reports each mistake, and nothing else", async () => {
  assert.deepEqual(await lint(), [
    "Banner.tsx:1: Importing this module must not have side effects, but this imports the styles in `./Banner.css` (src/Banner.tsx:1).",
    "Clock.tsx:36: `FrozenClock` is a component, so it must be pure, but it calls `timeNow` → `Date` (src/Clock.tsx:5).",
    "Clock.tsx:39: `OpenedCount` is a component, so it must be pure, but it reads `opened`, which can change (src/Clock.tsx:45).",
    "Clock.tsx:50: `RefCount` is a component, so it must be pure, but it reads `count.current`, which can change (src/Clock.tsx:52).",
    // Sorting the state in `useMemo` breaks both rules.
    "Mistakes.tsx:14: `Mistakes` is a component, so it must be pure, but it calls `names.sort` (src/Mistakes.tsx:18).",
    "Mistakes.tsx:14: `Mistakes` is a component, so it must be pure, but it reads `renders`, which can change (src/Mistakes.tsx:40).",
    "Mistakes.tsx:18: `useMemo` needs a pure function, but this calls `names.sort` (src/Mistakes.tsx:18).",
    "Mistakes.tsx:20: `React.useMemo` needs a pure function, but this calls `withTimestamp` → `Date` (src/Mistakes.tsx:6).",
    "Mistakes.tsx:21: `useState` needs a pure function, but this calls `Math.random` (src/Mistakes.tsx:21).",
    "Mistakes.tsx:22: `useReducer` needs a pure function, but this assigns to `renders` (src/Mistakes.tsx:9).",
    "Mistakes.tsx:26: `setNames` needs a pure function, but this calls `old.push` (src/Mistakes.tsx:27).",
    "People.tsx:4: `People` is a component, so it must be pure, but it calls `parseLoggedPeople` → `console.log` (src/people.ts:13).",
    "People.tsx:6: `useMemo` needs a pure function, but this calls `parseLoggedPeople` → `console.log` (src/people.ts:13).",
    "Visit.tsx:2: Importing this module must not have side effects, but this imports `./visits.js`, which calls `Date.now` (src/visits.ts:4).",
    "visits.ts:4: Importing this module must not have side effects, but this calls `Date.now` (src/visits.ts:4).",
    "visits.ts:9: Importing this module must not have side effects, but this calls `listen` → `window.addEventListener` (src/visits.ts:7).",
  ]);
});

test("accepts styles in components with a setting", async () => {
  const usual = await lint();
  const problems = await lint({ settings: { "pure-program": { effects: { "*.css": "pure" } } } });
  assert.deepEqual(problems, usual.filter((problem) => !problem.startsWith("Banner.tsx")));
});
