/** Lints the whole app with its own config, as someone would who uses it. */
import assert from "node:assert/strict";
import { basename } from "node:path";
import { test } from "node:test";
import { ESLint } from "eslint";
import { escapes, mutates, param, thisObject } from "pure-program";

const lint = async (overrideConfig = {}, files = "src") => {
  const results = await new ESLint({ cwd: `${import.meta.dirname}/..`, overrideConfig }).lintFiles(files);
  return results.flatMap(({ filePath, messages }) => messages.map(({ line, message }) => `${basename(filePath)}:${line}: ${message}`));
};

test("reports each mistake, and nothing else", async () => {
  assert.deepEqual(await lint(), [
    "mistakes.ts:8: This function must be `@pure`, but it calls `roundPrice`, which assigns to `line.price` (src/cart.ts:25).",
    "mistakes.ts:14: This function must be `@effects network`, but it calls `loadPrice`, which throws `new Error(`No price for ${sku}`)` (src/api.ts:15).",
    "mistakes.ts:17: This function must be `@effects mutates(target)`, but it changes `source` (src/mistakes.ts:19).",
    "mistakes.ts:23: This function must be `@effects mutates(cart)`, but it keeps `line` after the call (src/mistakes.ts:24).",
    "mistakes.ts:28: This function must be `@effects network`, but it keeps `note` after the call (src/mistakes.ts:29).",
    "mistakes.ts:33: This function must be `@effects network`, but it assigns to `message.attempt` (src/mistakes.ts:36).",
    "mistakes.ts:41: This function must be `@effects network, throws`, but it calls `Date.now` (src/mistakes.ts:41).",
    "mistakes.ts:43: `@effects` needs at least one effect, as in `@effects network, throws`. For a function without any, use `@pure`.",
    "mistakes.ts:46: There is no effect `netwrok`. Did you mean `network`?",
    "mistakes.ts:49: There is no parameter `line` here.",
    "mistakes.ts:55: This must be a promise that is never rejected, but it calls `loadPrice`, which throws `new Error(`No price for ${sku}`)` (src/api.ts:15).",
    "mistakes.ts:58: This function must be `@effects network`, but it calls `loadPrice`, which throws `new Error(`No price for ${sku}`)` (src/api.ts:15).",
  ]);
});

test("the config can say the same for many functions at once", async () => {
  const lintMethods = (allow) => lint({ rules: { "pure-program/allowed-effects": ["error", { selector: "MethodDefinition > FunctionExpression", allow }] } }, "src/cart.ts");
  assert.deepEqual(await lintMethods([mutates(thisObject), escapes(param(0))]), []);
  assert.deepEqual(await lintMethods([mutates(thisObject)]), ["cart.ts:9: `add` keeps `line` after the call (src/cart.ts:10). Only `mutates(thisObject)` is allowed here."]);
  assert.equal((await lintMethods([])).length, 2);
});

test("without what the config says about the outbox, its code counts", async () => {
  // What it really does is more than a name: it changes a list of its own.
  const problems = await lint({ settings: { "pure-program": { effects: { packages: { "src/outbox.ts": false } } } } }, "src/checkout.ts");
  assert.deepEqual(problems, [
    "checkout.ts:21: This function must be `@effects network, storage, random, throws`, but it calls `enqueue`, which assigns to `waiting.length` (src/outbox.ts:7).",
    "checkout.ts:37: This function must be `@effects network, escapes(note)`, but it calls `enqueue`, which assigns to `waiting.length` (src/outbox.ts:7).",
  ]);
});
