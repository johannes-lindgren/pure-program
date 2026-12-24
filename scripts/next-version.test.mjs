import assert from "node:assert/strict";
import { test } from "node:test";
import { nextBeta } from "./next-version.mjs";

test("starts at 0", () => {
  assert.equal(nextBeta("0.1.0", []), "0.1.0-beta.0");
  assert.equal(nextBeta("0.1.0", ["0.0.0", "created", "modified"]), "0.1.0-beta.0");
});

test("counts numbers, not text", () => {
  assert.equal(nextBeta("0.1.0", ["0.1.0-beta.2", "0.1.0-beta.10", "0.1.0-beta.9"]), "0.1.0-beta.11");
});

test("starts again for a new version", () => {
  assert.equal(nextBeta("0.2.0", ["0.1.0-beta.4", "0.1.0"]), "0.2.0-beta.0");
});

test("refuses a beta of a version that is out", () => {
  assert.throws(() => nextBeta("0.1.0", ["0.1.0"]), /already on npm/);
});
