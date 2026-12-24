import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { check, isPure, readResults } from "../check.js";

const { pure, sideEffect, notProven } = readResults();
const names = [...pure, ...Object.keys(sideEffect), ...Object.keys(notProven)];

test("each library has one result", () => {
  const { dependencies } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
  const packages = names.map((name) => /^(@[^/]+\/)?[^/]+/.exec(name)[0]);
  assert.deepEqual([...packages].sort(), Object.keys(dependencies).sort());
  for (const [name, version] of Object.entries(dependencies)) assert.match(version, /^\d/, `${name} must have a fixed version`);
});

test("libraries still pass, or still do not", async () => {
  const found = await check(names);
  const passes = names.filter((name) => isPure(found[name]));
  assert.deepEqual(passes.sort(), [...pure].sort());
  // What is only not proven must not turn out to be an effect of its own kind without a look at it.
  assert.deepEqual(Object.keys(sideEffect).filter((name) => !found[name].includes("sideEffect") && !found[name].includes("unknown")), []);
});
