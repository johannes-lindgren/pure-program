/** What a function reads from outside is not in its type, so if that can change, the function is not pure. */
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import parser from "@typescript-eslint/parser";
import { afterAll, describe, expect, test } from "vitest";
import { reasonsFor } from "./required.js";

const other = mkdtempSync(join(import.meta.dirname, "tmp-"));
afterAll(() => rmSync(other, { recursive: true }));

const setup = `/// <reference lib="dom" />
let count = 0;
let never = 0;
const fixed = 1;
const settings = { theme: "dark" };
const constants = { theme: "dark" };
const list: number[] = [];
const seen = new Map<string, number>();
const known = new Map([["a", 1]]);
class Counter { static total = 0; static readonly limit = 9; value = 0; add() { this.value++; } }
const counter = new Counter();
const still = new Counter();
const put = (target: number[], item: number) => { target.push(item); };
const passed: number[] = [];
export const change = () => { count++; settings.theme = "light"; list.push(1); seen.set("a", 1); Counter.total++; counter.add(); put(passed, 1); };
`;

const check = (name: string, cases: { pure?: string[]; reads?: string[] }): void => {
  describe(name, () => {
    if (cases.pure) test.each(cases.pure)("pure: %s", (code) => expect(reasonsFor(`${setup}need(${code});`)).toEqual([]));
    if (cases.reads) test.each(cases.reads)("not pure: %s", (code) => expect(reasonsFor(`${setup}need(${code});`)).not.toEqual([]));
  });
};

check("variables", {
  pure: [`() => fixed`, `() => never`, `() => constants.theme`, `() => known.get("a")`, `() => Counter.limit`, `() => new Counter().value`, `() => still.value`, `() => { let own = 0; own++; return own; }`],
  reads: [
    `() => count`,
    `() => count + 1`,
    `() => settings.theme`,
    `() => settings`,
    `() => { const { theme } = settings; return theme; }`,
    `() => list.length`,
    `() => [...list]`,
    `() => seen.get("a")`,
    `() => Counter.total`,
    `() => counter.value`,
    `() => passed.length`,
    `() => [1].map((n) => n + count)`,
    `() => (() => count)()`,
    `() => ({ get now() { return count; } })`,
  ],
});

check("the browser and the language", {
  pure: [`() => globalThis.Math.max(1)`, `() => typeof window`],
  reads: [`() => location.href`, `() => document.title`, `() => window.innerWidth`, `() => globalThis.location.href`, `() => (globalThis as any).setting`, `() => navigator.onLine`],
});

test("looks at what other files change", () => {
  writeFileSync(
    join(other, "state.ts"),
    `export let changed = 0; export const change = () => { changed++; };
export const settings = { theme: "dark" }; export const list: number[] = []; export const constant = { theme: "dark" };
export const passed: number[] = []; export const nested = { a: { b: 1 } }; export default { size: 1 };`,
  );
  writeFileSync(
    join(other, "changes.ts"),
    `import size, * as state from "./state.js"; import { settings as own, list } from "./state.js";
const put = (target: number[]) => { target.push(1); };
export const run = () => { own.theme = "light"; list.push(1); put(state.passed); state.nested.a.b = 2; size.size = 2; };`,
  );
  parser.clearCaches();
  const reasons = (code: string) => reasonsFor(`import size, { changed, settings, list, constant, passed, nested } from "./${basename(other)}/state.js"; import "./${basename(other)}/changes.js"; need(() => ${code});`);
  expect(reasons("constant.theme")).toEqual([]);
  for (const code of ["changed", "settings.theme", "list.length", "passed.length", "size.size", "nested.a"]) {
    expect(reasons(code), code).toEqual([expect.stringMatching(/it reads `\w+`, which can change/)]);
  }
});

test("reactive values are errors for `Pure`, with settings that tell what is reactive", () => {
  const code = `class Ref<T> { constructor(public value: T) {} } const count = new Ref(1); need(() => count.value);`;
  const reactive = { types: { "@pure-program/eslint-plugin": ["Ref"] } };
  expect(reasonsFor(code)).toEqual([]);
  expect(reasonsFor(code, { reactive })).toEqual([expect.stringContaining("reads `count.value`, a reactive value")]);
});
