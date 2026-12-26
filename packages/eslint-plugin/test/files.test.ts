import { expect, test } from "vitest";
import { isFileIn } from "../src/files.js";

// The same as in `crates/checker/src/glob.rs`.
test.each<[string, string, boolean]>([
  ["src", "src/a/b.ts", true],
  ["./src/", "src/a.ts", true],
  ["src", "srcs/a.ts", false],
  ["**/*.test.ts", "a/b/c.test.ts", true],
  ["**/*.test.ts", "c.test.ts", true],
  ["*.ts", "a/b.ts", false],
  ["src/{a,b*}.ts", "src/bc.ts", true],
  ["src/{a,b*}.ts", "src/c.ts", false],
  ["a{b", "a{b", true],
  ["**", "a/b.ts", true],
  ["a.ts", "abts", false],
  ["src", "a/src/a.ts", false],
  ["**/src", "a/src/a.ts", true],
  ["src/*/a.ts", "src/b/c/a.ts", false],
  ["src/**/a.ts", "src/a.ts", true],
  ["src/?.ts", "src/ab.ts", false],
  ["src/[id]/+page.ts", "src/[id]/+page.ts", true],
])("%s and %s", (pattern, path, isMatch) => {
  expect(isFileIn(pattern, path)).toBe(isMatch);
});
