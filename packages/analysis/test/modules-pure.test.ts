import ts from "@pure-program/typescript";
import { expect, test } from "vitest";
import { effectsOf } from "./effects-of.js";
import { pure } from "./modules.js";

/**
 * TypeScript 7 gives no types for `function Box() {}` with `Box.prototype.open = …`,
 * nor for some ways to share functions. So these are rejected, which is safe.
 */
const NOT_PROVEN_ON_7 = new Set([
  "instanceof guard new",
  "made: rollup",
  "made2: rollup",
  "own this 1: proto assign",
  "own this 4: p plain",
  "own this 4: p unrelated",
  "own this 4: self plain",
  "own this 4: self unrelated",
  "constructor and descriptions: ctor",
  "constructor and descriptions: ctor other",
  "own clear: y1",
  "own clear: y2",
  "own clear: y3",
  "own clear: y4",
  "described method: 1",
  "module set twice: twice",
  "instance: f",
  "own field: fn own list",
  "own field: proto list",
  "starts empty: n4",
]);
const isSeven = ts.versionMajorMinor.startsWith("7");

test.each(Object.entries(pure))("%s", (name, module) => {
  const effects = effectsOf(module);
  if (isSeven && NOT_PROVEN_ON_7.has(name)) expect(effects).not.toEqual([]);
  else expect(effects).toEqual([]);
});

test("ends for a module that exports itself under more names", () => {
  expect(effectsOf(`const is = (value) => value; is.text = (value) => is(value); exports.default = is; module.exports = is; module.exports.default = is; module.exports.assert = exports.assert;`)).toEqual([]);
});

test("does not look at a variable again for every use of it", () => {
  const steps = Array.from({ length: 30 }, () => "value = trim(value, value);").join(" ");
  expect(effectsOf(`const trim = (a, b) => a || b; let value = {}; ${steps} value.x = 1; export { value };`)).toEqual([]);
}, 10_000);
