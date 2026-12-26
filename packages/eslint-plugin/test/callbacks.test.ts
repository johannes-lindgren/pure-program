/** What the settings say about functions that are passed to others. */
import { relative } from "node:path";
import { RuleTester } from "@typescript-eslint/rule-tester";
import * as parser from "@typescript-eslint/parser";
import { Linter } from "eslint";
import { afterAll, describe, expect, it } from "vitest";
import { browser } from "@pure-program/presets";
import plugin from "../src/index.js";
import { fullFunctions } from "./full.js";
import { mutates, param } from "@pure-program/analysis";

RuleTester.afterAll = afterAll;
RuleTester.describe = describe;
RuleTester.it = it;

const languageOptions = { parserOptions: { project: "./tsconfig.cases.json", tsconfigRootDir: import.meta.dirname } };
const PURE = { runs: "now", effects: [] } as const;
const settings = (functions: object) => ({ "pure-program": { effects: { platform: browser, packages: { library: { import: { effects: [] }, functions: fullFunctions(functions) } } } } });
const restricted = settings({
  memo: { effects: [], params: { 0: PURE } },
  Lazy: { effects: [], params: { 0: { ...PURE, runs: "later" } } },
  Setter: { effects: ["sideEffect"], params: { 0: { ...PURE, runs: "later" } } },
});

const use = `
import { memo, Lazy, run, state } from "library";
import * as library from "library";
import { memo as otherMemo } from "other";
`;
const valid = (name: string, code: string, own = restricted) => ({ name, code: use + code, settings: own });
const invalid = (name: string, code: string, messageId: "impure" | "unknown" = "impure", own = restricted) => ({ name, code: use + code, settings: own, errors: [{ messageId }] });

const only = settings({ memo: { effects: ["cache"], params: { "*": { runs: "later", effects: ["cache", "random"] } } } });

new RuleTester({ languageOptions, settings: { "pure-program": { effects: { platform: browser } } } }).run("allowed-effects for callbacks", plugin.rules["allowed-effects"], {
  valid: [
    valid("pure", `memo(() => 1);`),
    valid("another position", `memo(() => 1, () => console.log(1));`),
    valid("the same name in another package", `otherMemo(() => Math.random());`),
    valid("not a function", `const [, set] = state<number>(); set(Math.random());`),
    valid("a type of the project with the same name", `type Setter = (f: () => number) => void; declare const set: Setter; set(() => Math.random());`),
    valid("without a list", `memo(() => Math.random());`, settings({ memo: { effects: [], params: { 0: { runs: "now" } } } })),
    valid("an effect that is allowed", `memo(() => Math.random());`, only),
  ],
  invalid: [
    invalid("impure", `memo(() => Math.random());`),
    invalid("by name", `const log = () => console.log(1); memo(log);`),
    invalid("through a namespace", `library.memo(() => Math.random());`),
    invalid("under another name", `const create = memo; create(() => Math.random());`),
    invalid("constructor", `new Lazy(() => Math.random());`),
    invalid("by the name of its type", `const [, set] = state<number>(); set((n) => n + Math.random());`),
    invalid("unknown", `declare const x: any; memo(() => x.y());`, "unknown"),
    invalid("throws", `memo(() => { throw new Error(); });`),
    invalid("reads", `let n = 0; export const add = () => { n++; }; memo(() => n);`),
    invalid("all positions", `memo(() => 1, () => console.log(1));`, "impure", only),
    {
      code: `${use}memo(() => { console.log(1); return Math.random(); });`,
      settings: only,
      errors: [{ messageId: "impure", data: { callee: "memo", needed: "a function with no other effects than `cache`, `random`", reason: `calls \`console.log\` (${relative("/", import.meta.dirname).replaceAll("\\", "/")}/file.ts:5)` } }],
    },
  ],
} as never);

const selector = "VariableDeclarator[id.name='main'] > ArrowFunctionExpression";
const inMain = (name: string, code: string, functions: object, errors = 0) => ({
  name,
  code: `${use}export const main = () => { ${code} };`,
  options: [{ selector, allow: ["readsMutable"] }],
  settings: settings(functions),
  ...(errors > 0 && { errors }),
});
const entry = (params?: object, others = {}) => ({ memo: { effects: [], ...(params && { params }), ...others } });
const runEntry = (params?: object, others = {}) => ({ run: entry(params, others).memo });
const later = { runs: "later" };
const now = { runs: "now" };
const log = "() => console.log(1)";

new RuleTester({ languageOptions, settings: { "pure-program": { effects: { platform: browser } } } }).run("when callbacks run", plugin.rules["allowed-effects"], {
  valid: [
    inMain("later", `memo(${log});`, entry({ 0: later })),
    inMain("all later", `memo(${log}, ${log});`, entry({ "*": later })),
    inMain("only another one runs now", `memo(${log}, () => {});`, entry({ 0: later, 1: now })),
    inMain("in an object", `run({ log: ${log} });`, runEntry({ 0: later })),
    inMain("itself, but not what is inside", `run({ log: ${log} });`, runEntry({ 0: { runs: "now", inside: { "*": later } } })),
    inMain("a constructor", `new Lazy(() => Math.random());`, { Lazy: { effects: [], params: { 0: later } } }),
    inMain("through another function", `const keep = (f: () => void) => run(f); keep(${log});`, runEntry({ 0: later })),
    inMain("through another function, with an effect", `const keep = (f: () => void) => { run(f); }; keep(${log});`, runEntry({ 0: later }, { effects: ["readsMutable"] })),
    inMain("the result, which is pure", `run(() => 1)();`, runEntry({ 0: later }, { returns: { effects: [], keeps: [0] } })),
    inMain("the result, which is not called", `return memo(${log});`, entry({ 0: later }, { effects: ["readsMutable"], returns: { effects: [], keeps: [0] } })),
  ],
  invalid: [
    inMain("not described", `memo(${log});`, entry(), 1),
    inMain("another one is described", `memo(() => 1, ${log});`, entry({ 0: later }), 1),
    inMain("not described, for a function with an effect", `memo(${log});`, entry(undefined, { effects: ["readsMutable"] }), 1),
    inMain("now", `memo(${log});`, entry({ 0: now, "*": later }), 1),
    inMain("others now", `memo(() => 1, ${log});`, entry({ 0: later, "*": now }), 1),
    inMain("in an object", `run({ log: ${log} });`, runEntry(), 1),
    inMain("only what is inside", `run({ log: ${log} });`, runEntry({ 0: { runs: "later", inside: { "*": now } } }), 1),
    inMain("a position that is not clear", `const all = [${log}, ${log}] as const; memo(...all);`, entry({ 0: later, 1: now }), 1),
    inMain("a position that is not clear, and one that is not described", `const all = [${log}] as const; memo(...all);`, entry({ 0: later }), 1),
    inMain("further arguments", `memo(() => 1, ${log});`, entry({ 0: now, "*": later }, { rest: 0 }), 1),
    inMain("a constructor", `new Lazy(() => Math.random());`, { Lazy: { effects: [] } }, 1),
    inMain("through another function", `const keep = (f: () => void) => run(f); keep(${log});`, runEntry({ 0: now }), 1),
    inMain("through another function, which is not described", `const keep = (f: () => void) => run(f); keep(${log});`, runEntry(), 1),
    inMain("the result through another function", `const keep = (f: () => void) => run(f); keep(${log})();`, runEntry({ 0: later }), 1),
    inMain("the result through another function, with an effect", `const keep = (f: () => void) => run(f); const save = keep(${log}); save();`, runEntry({ 0: later }, { effects: ["readsMutable"], returns: { effects: [], keeps: [0] } }), 1),
    inMain("what a function gives back", `const keep = (f: () => void) => { run(f); return f; }; keep(${log})();`, runEntry({ 0: later }), 1),
    inMain("the result calls it", `const save = run(${log}); save();`, runEntry({ 0: later }, { effects: ["readsMutable"], returns: { effects: [], keeps: [0] } }), 1),
  ],
} as never);

it.each([
  [{ 0: "now" }, "params.0 is missing or not valid in the entry for memo"],
  [{ 0: { runs: "never" } }, "params.0.runs is missing or not valid"],
  [{ 0: { runs: "now", allowed: [] } }, "params.0.allowed is missing or not valid"],
  [{ 0: { runs: "now", allow: [] } }, "params.0.allow is missing or not valid in the entry for memo. What a function that is passed may do is in `effects` too"],
  [{ 0: { runs: "now", returns: { allow: [] } } }, "What a function that is passed may do is in `effects` too"],
  [{ 0: { effects: [mutates(param(0))] } }, "params.0.effects is missing or not valid in the entry for memo. For a function that is passed, it is a list of names"],
  [{ 0: { effects: "log" } }, "params.0.effects is missing or not valid"],
  [{ first: { runs: "now" } }, "params.first is missing or not valid"],
  [{ "-1": { runs: "now" } }, "params.-1 is missing or not valid"],
  [[{ runs: "later" }], "params is missing or not valid"],
  [{ 0: { runs: "now", effects: ["radnom"] } }, 'allows a callback to have the effect "radnom", but nothing in the settings has it'],
  // The same, deeper inside.
  [{ 0: { runs: "now", params: { 0: { effect: ["lock"] } } } }, "params.0.params.0.effect is missing or not valid"],
  [{ 0: { runs: "now", params: { 0: { effects: ["sideEfect"] } } } }, "params.0.params.0.effects is missing or not valid"],
  [{ 0: { runs: "now", params: { 0: {} } } }, "params.0.params.0 is missing or not valid"],
  [{ 0: { runs: "now", params: { 0: { runs: "now" } } } }, "params.0.params.0.runs is missing or not valid"],
  [{ 0: { runs: "now", params: { 0: { effects: [], params: { 0: { escapes: [] } } } } } }, "params.0.params.0.params.0.escapes is missing or not valid"],
  [{ 0: { runs: "now", returns: "new" } }, "params.0.returns is missing or not valid"],
  [{ 0: { runs: "now", inside: "now" } }, "params.0.inside is missing or not valid"],
  [{ 0: { runs: "now", inside: { done: { runs: "soon" } } } }, "params.0.inside.done.runs is missing or not valid"],
  [{ 0: { runs: "now", params: { 0: { effects: [], params: { 0: { runs: "later", effects: ["radnom"] } } } } } }, 'allows a callback to have the effect "radnom"'],
  [{ 0: { runs: "later", inside: { done: { runs: "later", returns: { runs: "later", effects: ["radnom"] } } } } }, 'allows a callback to have the effect "radnom"'],
])("reports %j as a mistake in the config", (params, message) => {
  expect(() => verify({ memo: { effects: [], params } })).toThrow(message);
});

it.each([
  [{ param: -1 }, "returns.param is missing or not valid"],
  [{ param: 0, effect: [] }, "returns.effect is missing or not valid"],
  ["old", "returns is missing or not valid"],
  [0, "returns is missing or not valid"],
  [{}, "returns is missing or not valid"],
  [{ inside: { stop: { effects: ["sideeffect"] } } }, "returns.inside.stop.effects is missing or not valid"],
  [{ inside: { stop: { effects: [mutates(param(-1))] } } }, "returns.inside.stop.effects is missing or not valid"],
  [{ effects: [], returns: { effects: [], returns: { new: false } } }, "returns.returns.returns.new is missing or not valid"],
])("reports a result of %j as a mistake in the config", (returns, message) => {
  expect(() => verify({ memo: { effects: [], returns } })).toThrow(message);
});

const verify = (functions: object): unknown => {
  const linter = new Linter({ cwd: import.meta.dirname });
  const config = { languageOptions: { ...languageOptions, parser }, plugins: { p: plugin }, rules: { "p/allowed-effects": "error" }, settings: settings(functions) };
  return linter.verify("export {};", [{ files: ["**/*.ts"], ...config }] as never, "file.ts");
};
