/** The JSON Schema says the same about a file as the checks of the command do. */
import { readdirSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { checkEffects, type PackageEffects } from "@pure-program/analysis";
import { Ajv } from "ajv";
import { expect, test } from "vitest";
import { escapes, global, mutates, param, thisObject, variable } from "../src/index.js";

const read = (path: string) => JSON.parse(readFileSync(resolve(import.meta.dirname, path), "utf8"));
const ajv = new Ajv({ allowUnionTypes: true }).addSchema(read("../effects.schema.json"), "effects.schema.json");
const isValid = ajv.getSchema("effects.schema.json")!;
const isValidFile = ajv.compile(read("../library.schema.json"));
const files = join(import.meta.dirname, "../../effects");
const readOnly = (specifier: string) => read(join(files, specifier, readdirSync(join(files, specifier)).find((name) => name.endsWith(".json"))!));
const libraries = Object.fromEntries(["clsx", "react", "react-dom/client", "vue"].map((specifier) => [specifier, readOnly(specifier)]));
const generated = Object.fromEntries(Object.entries(libraries).map(([specifier, { $schema: _, ...library }]) => [specifier, library]));

const isAccepted = (effects: unknown): boolean => {
  try {
    checkEffects(effects as PackageEffects, "the file", import.meta.dirname);
    return true;
  } catch {
    return false;
  }
};

test("accepts what the command wrote", () => {
  expect(isValid(generated), JSON.stringify(isValid.errors)).toBe(true);
  expect(isAccepted(generated)).toBe(true);
  for (const library of Object.values(libraries)) expect(isValidFile(library), JSON.stringify(isValidFile.errors)).toBe(true);
  expect(isValidFile({ ...libraries["clsx"], functions: { clsx: { effect: [] } } })).toBe(false);
});

const entry = (entry: object): object => ({ math: { functions: { add: entry } } });
const { package: _, ...withoutPackage } = generated["clsx"];

test.each<[boolean, object]>([
  [true, entry({ effects: [] })],
  [true, entry({ effects: ["network", "react:hook", mutates(param(0)), escapes(thisObject)] })],
  [true, entry({ effects: [mutates(global("fetch")), mutates(variable("cache", "math/index.js"))] })],
  [true, { math: { import: { effects: [mutates(global("fetch"))] } } }],
  [true, entry({ params: { 0: { effects: [mutates(global("fetch"))] } } })],
  [false, { math: { import: { effects: [mutates(param(0))] } } }],
  [false, entry({ params: { 0: { effects: [mutates(param(0))] } } })],
  [false, entry({ effects: [{ kind: "escapes", target: global("fetch") }] })],
  [false, entry({ effects: [{ kind: "mutates", target: { kind: "global" } }] })],
  [false, entry({ effects: [{ mutates: 0 }] })],
  [true, entry({ params: { 0: { runs: "later", effects: ["log"], inside: { done: { runs: "now", params: { "*": "new" } } } }, "*": { returns: { runs: "now" } } } })],
  [true, entry({ effects: [], passesOn: [0], passesOnInside: ["this"], rest: 1, optional: true, reviewed: "*", generated: { effects: [] } })],
  [true, entry({ returns: { effects: [], keeps: ["*", 0], inside: { stop: { effects: ["timer"] }, id: "primitive" }, promise: { effects: ["throws"] } } })],
  [true, entry({ returns: { param: 0 } })],
  [true, { math: false, "*.css": { import: { effects: [], hidden: ["toString"], reviewed: "1.0.0" } } }],
  [true, { math: [{ version: "1.0.0" }, { version: "2.0.0" }] }],
  // `globals` is the name of a package on npm.
  [true, { globals: { functions: {} } }],
  [false, { globals: { "Math.random": { effects: [] } } }],
  [false, entry({ effect: [] })],
  [false, entry({ effects: "log" })],
  [false, entry({ effects: ["mutates"] })],
  [false, entry({ effects: ["a name"] })],
  [false, entry({ effects: [mutates(param(-1))] })],
  [false, entry({ effects: [{ ...mutates(param(0)), index: 0 }] })],
  [false, entry({ params: { first: { runs: "now" } } })],
  [false, entry({ params: { 0: { runs: "soon" } } })],
  [false, entry({ returns: "old" })],
  [false, entry({ returns: {} })],
  [false, entry({ returns: { optional: true } })],
  [false, entry({ returns: { new: false } })],
  [false, entry({ returns: { promise: { effects: ["log"] } } })],
  [false, entry({ generated: {} })],
  [false, { math: true }],
  [false, { math: [] }],
  [false, { math: [{}] }],
  [false, { math: { import: {} } }],
  [true, { math: { import: { effects: ["timer"], reasons: [{ effect: "timer", text: "calls `setInterval`", file: "math/index.js", line: 1 }] } } }],
  [true, { math: { import: { effects: [], reasons: [{ effect: mutates(global("fetch")), text: "assigns to `fetch`", file: "math/index.js", line: 1 }] } } }],
  [false, { math: { import: { effects: ["timer"], reasons: [{ effect: "timer", text: "calls `setInterval`", file: "math/index.js" }] } } }],
  [false, { math: { import: { effects: ["timer"], reasons: [{ effect: "timer", text: "calls `setInterval`", file: "math/index.js", line: 1, column: 2 }] } } }],
  [false, { math: { import: { effects: ["timer"], reasons: ["calls `setInterval`"] } } }],
  [false, { math: { platform: ["deno"] } }],
  [false, { clsx: withoutPackage }],
  [true, { clsx: { ...generated["clsx"], functions: { clsx: { effects: [], reviewed: { version: "2.1.1", digest: "sha256-a" } } } } }],
  [false, { clsx: { ...generated["clsx"], functions: { clsx: { effects: [], reviewed: { version: "2.1.1" } } } } }],
  [false, { clsx: { ...generated["clsx"], functions: { clsx: { effects: [], reviewed: { version: "2.1.1", digest: "sha256-a", date: "2026" } } } } }],
])("%j: %j", (isRight, effects) => {
  expect(isAccepted(effects)).toBe(isRight);
  expect(isValid(effects), JSON.stringify(isValid.errors)).toBe(isRight);
});
