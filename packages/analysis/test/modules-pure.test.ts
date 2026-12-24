import { expect, test } from "vitest";
import { effectsOf } from "./effects-of.js";
import { pure } from "./modules.js";

test.each(Object.entries(pure))("%s", (_, module) => expect(effectsOf(module)).toEqual([]));

test("ends for a module that exports itself under more names", () => {
  expect(effectsOf(`const is = (value) => value; is.text = (value) => is(value); exports.default = is; module.exports = is; module.exports.default = is; module.exports.assert = exports.assert;`)).toEqual([]);
});

test("does not look at a variable again for every use of it", () => {
  const steps = Array.from({ length: 30 }, () => "value = trim(value, value);").join(" ");
  expect(effectsOf(`const trim = (a, b) => a || b; let value = {}; ${steps} value.x = 1; export { value };`)).toEqual([]);
}, 10_000);
