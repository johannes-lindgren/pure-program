import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { generate } from "../generate.js";

const lint = (root, setup) =>
  JSON.parse(execFileSync(process.execPath, [`${import.meta.dirname}/../lint.js`, root, setup], { encoding: "utf8" }));

test("finds the mistakes in a small version of the app, and nothing else", () => {
  const { root, mistakes, problems } = generate(50, 1, "test");
  assert.equal(mistakes, 2);
  assert.deepEqual(lint(root, "typed").problems, {});
  assert.deepEqual(lint(root, "typed + pure-program").problems, { "pure-program/allowed-effects": problems });
});
