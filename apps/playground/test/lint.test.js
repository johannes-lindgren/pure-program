import assert from "node:assert/strict";
import { basename } from "node:path";
import { test } from "node:test";
import { ESLint } from "eslint";

test("reports each deliberate mistake, and nothing else", async () => {
  const results = await new ESLint({ cwd: `${import.meta.dirname}/..` }).lintFiles("src");
  const problems = results.flatMap(({ filePath, messages }) =>
    messages.map(({ ruleId, message }) => `${basename(filePath)} ${ruleId}: ${message}`),
  );
  assert.deepEqual(problems, [
    "main.ts pure-program/require-pure: This function must be `@pure`, but it reads `items`, which can change (src/main.ts:8).",
    "main.ts pure-program/require-pure: This function must be `@pure`, but it calls `discountedTotal` → `discountFactor` → `console.log` (src/pricing.ts:17).",
    "main.ts pure-program/require-pure: This function must be `@pure`, but it reads `items`, which can change (src/main.ts:10).",
    "receipt.ts example/pure-by-name: `formatHeader` must be pure because of its name, but it assigns to `printed` (src/receipt.ts:6).",
    "receipt.ts example/no-unused-pure-call: This call has no effect: the function is pure, and its result is not used.",
    "receipt.ts example/pure-array-callbacks: Use a loop for side effects, not `map`: this callback calls `console.log` (src/receipt.ts:14).",
    "tags.ts pure-program/require-pure: This function must be `@noThrow`, but it calls `JSON.parse`, which can throw (src/tags.ts:14).",
    "tags.ts pure-program/require-pure: This function must be `@noMutation`, but it changes `items` (src/tags.ts:17).",
    "tags.ts pure-program/require-pure: There is no tag `@prue`. Did you mean `@pure`?",
    "tags.ts pure-program/require-pure: This function must be `@pure`, but it calls `Date.now` (src/tags.ts:26).",
  ]);
});
