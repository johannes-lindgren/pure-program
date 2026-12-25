import { describe, expect, test } from "vitest";
import { createSelector, type Purity } from "../src/index.js";
import { problemsIn } from "./check-code.js";

const purity = { namedEffects: new Set(["react:hook"]) } as unknown as Purity;
const rulesFor = (check: unknown, path: string): string[] => createSelector(check, "/app", purity)(`/app/${path}`).map(({ name }) => name);

test("all rules run by default, except the one that an entry file cannot follow", () => {
  expect(rulesFor(undefined, "a.ts")).toEqual(["allowed-effects", "require-pure", "no-any", "no-assertion", "no-non-null", "no-ts-comment", "no-unsafe-any"]);
  expect(rulesFor([{ rules: { "pure-modules": true } }], "a.ts")).toContain("pure-modules");
});

test("the last entry about a file and a rule counts", () => {
  const check = [{ rules: { correctness: false } }, { files: "src/**", rules: { correctness: true } }, { files: ["src/old", "*.gen.ts"], rules: { correctness: false, "pure-modules": true } }];
  expect(rulesFor(check, "a.ts")).not.toContain("no-any");
  expect(rulesFor(check, "src/a.ts")).toContain("no-any");
  expect(rulesFor(check, "src/old/a.ts")).not.toContain("no-any");
  expect(rulesFor(check, "src/old/a.ts")).toContain("pure-modules");
});

test.each<[pattern: string, path: string, isMatch: boolean]>([
  ["src", "src/a.ts", true],
  ["src/", "src/b/a.ts", true],
  ["./src", "src/a.ts", true],
  ["src", "srcs/a.ts", false],
  ["src", "a/src/a.ts", false],
  ["**/src", "a/src/a.ts", true],
  ["*.test.ts", "a.test.ts", true],
  ["*.test.ts", "src/a.test.ts", false],
  ["**/*.test.ts", "a.test.ts", true],
  ["**/*.test.ts", "a/b/a.test.ts", true],
  ["**/*.test.ts", "a/btest.ts", false],
  ["src/*/a.ts", "src/b/c/a.ts", false],
  ["src/**/a.ts", "src/a.ts", true],
  ["src/?.ts", "src/ab.ts", false],
  ["**/*.{ts,tsx}", "a/b.tsx", true],
  ["**/*.{ts,tsx}", "a/b.vue", false],
  ["src/[id]/+page.ts", "src/[id]/+page.ts", true],
  ["src/[id].ts", "src/i.ts", false],
  ["a.ts", "aXts", false],
])("the pattern %s for %s: %s", (files, path, isMatch) => {
  expect(rulesFor([{ files, rules: { "pure-modules": true } }], path).includes("pure-modules")).toBe(isMatch);
  // Ignoring is the other way around.
  expect(rulesFor([{ ignores: files, rules: { "pure-modules": true } }], path).includes("pure-modules")).toBe(!isMatch);
});

test.each<[check: unknown, message: string]>([
  [{}, "check must be a list"],
  [[{}], "check[0] must have `rules`"],
  [[{ rules: { "no-anny": true } }], 'check[0]: there is no rule "no-anny". These exist: allowed-effects'],
  [[{ rules: {} }, { file: "src", rules: {} }], 'check[1] has no option "file"'],
  [[{ files: [1], rules: {} }], "check[0].files must be a pattern"],
  [[{ rules: { "no-any": false } }], 'check[0]: "no-any" is an error of the rule "correctness", which is on or off as a whole'],
  [[{ rules: { correctness: "error" } }], '"correctness": it must be true or false'],
  [[{ rules: { "allowed-effects": {} } }], '"allowed-effects": it needs a list'],
  [[{ rules: { "allowed-effects": [{ functions: "f", allow: [] }] } }], "`functions` must be a regular expression"],
  [[{ rules: { "allowed-effects": [{ functions: /f/ }] } }], "`allow` must be a list"],
  [[{ rules: { "allowed-effects": [{ allow: ["react:hok"] }] } }], 'it allows the effect "react:hok", but nothing in the settings has it'],
  [[{ rules: { "allowed-effects": [{ allow: [{ mutates: -1 }] }] } }], '`allow` has {"mutates":-1}'],
  [[{ rules: { "allowed-effects": [{ wrappers: "memo", allow: [] }] } }], "`wrappers` must be a list of names"],
])("the mistake %j is an error", (check, message) => {
  expect(() => rulesFor(check, "a.ts")).toThrow(message);
});

describe("which functions `allowed-effects` is about", () => {
  const names = (code: string, functions?: RegExp, wrappers?: string[]): string[] =>
    problemsIn(`declare const memo: <F>(f: F) => F; let n = 0; ${code}`, { "allowed-effects": [{ ...(functions && { functions }), ...(wrappers && { wrappers }), allow: [] }] }).map(({ message }) => /^\S+/.exec(message)![0]);
  test.each<[code: string, functions: RegExp | undefined, names: string[], wrappers?: string[]]>([
    ["export const a = () => { n++; }; export function b() { n++; } export const c = function () { n++; };", undefined, ["`a`", "`b`", "`c`"]],
    ["export const a = () => { n++; }; export function b() { n++; }", /^b$/, ["`b`"]],
    ["export class A { a() { n++; } get b() { return n++; } static c() { n++; } }", undefined, ["`a`", "`b`", "`c`"]],
    ["export class A { a() { n++; } b() { n++; } }", /^b$/, ["`b`"]],
    ["export const a = { b() { n++; }, c: () => { n++; } };", undefined, ["`b`", "`c`"]],
    ["export const a = memo(() => { n++; });", /^a$/, []],
    ["export const a = memo(() => { n++; });", /^a$/, ["`a`"], ["memo"]],
    ["export const a = memo(memo((() => { n++; })));", /^a$/, ["`a`"], ["memo"]],
    ["export const a = () => () => { n++; };", undefined, ["This"]],
    ["export default () => { n++; };", undefined, ["This"]],
    ["export const a = () => { const b = () => { n++; }; return b; };", /^b$/, ["`b`"]],
    ["export const a = (x: number) => x + 1;", undefined, []],
  ])("%s", (code, functions, expected, wrappers) => {
    expect(names(code, functions, wrappers)).toEqual(expected);
  });
});
