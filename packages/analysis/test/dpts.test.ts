/** A `.d.pts` file says what the JSON says about a library. */
import { expect, test } from "vitest";
import { mutates, param, thisObject, writeDpts, type Effects } from "../src/index.js";

/** What a file has for a library with these functions. */
const linesOf = (functions: object): string => writeDpts({ lib: { functions } } as Effects);

test.each<[string, object]>([
  [`add() ⊨ { effects: [] }`, { add: { effects: [] } }],
  [`sort(a) ⊨ { effects: [mutates(param(0))] }`, { sort: { effects: [mutates(param(0))] } }],
  [`load(a, b: () ⊨ { runs: "later", effects: ["dom"] }) ⊨ { effects: ["network", "throws"] }`, { load: { effects: ["network", "throws"], params: { 1: { runs: "later", effects: ["dom"] } } } }],
  [`makeCounter() => () ⊨ { effects: [mutates(thisObject)] }`, { makeCounter: { returns: { effects: [mutates(thisObject)] } } }],
  // Without a signature, for something that can be no function.
  [`on(a, b ⊨ { runs: "later" }) ⊨ { effects: [] }`, { on: { effects: [], params: { 1: { runs: "later" } } } }],
  [`all(* ⊨ { runs: "later" })`, { all: { params: { "*": { runs: "later" } } } }],
  [`all(a: (), * ⊨ { runs: "later" })`, { all: { params: { 0: {}, "*": { runs: "later" } } } }],
  [`all(a, ...b ⊨ { runs: "now" }) ⊨ { effects: [] }`, { all: { effects: [], rest: 1, params: { 1: { runs: "now" } } } }],
  // What a function gives.
  [`copy() ⊨ { effects: [] } => new`, { copy: { effects: [], returns: "new" } }],
  [`count() => primitive`, { count: { returns: "primitive" } }],
  [`useCallback(a) => a`, { useCallback: { returns: { param: 0 } } }],
  [`chain() => this`, { chain: { returns: { param: "this" } } }],
  [`cache() => ⊨ { new: true }`, { cache: { returns: { new: true } } }],
  [`curry() => (a) => a`, { curry: { returns: { returns: { param: 0 } } } }],
  [`watch() => { 0: new, stop: () ⊨ { effects: ["timer"] }, *: primitive }`, { watch: { returns: { inside: { stop: { effects: ["timer"] }, 0: "new", "*": "primitive" } } } }],
  [`context() => () & { Provider: () ⊨ { effects: [] } } ⊨ { effects: [], keeps: [] }`, { context: { returns: { effects: [], keeps: [], inside: { Provider: { effects: [] } } } } }],
  // What a callback gets, which can mention a parameter.
  [`withLock(a: (a: () ⊨ { effects: ["lock"] }) ⊨ { runs: "now" })`, { withLock: { params: { 0: { runs: "now", params: { 0: { effects: ["lock"] } } } } } }],
  [`produce(a: (a: new, b ⊨ { param: 1 }) ⊨ { runs: "now" })`, { produce: { params: { 0: { runs: "now", params: { 0: "new", 1: { param: 1 } } } } } }],
  [`memo(a: () ⊨ { runs: "now" } => ⊨ { runs: "later" })`, { memo: { params: { 0: { runs: "now", returns: { runs: "later" } } } } }],
  [`listen(a: {} ⊨ { runs: "later" }, b: { "on-end" ⊨ { runs: "later" } })`, { listen: { params: { 0: { runs: "later", inside: {} }, 1: { inside: { "on-end": { runs: "later" } } } } } }],
  // Promises.
  [`load() ⊨ { effects: ["network"] } => Promise ⊨ { effects: ["throws"] }`, { load: { effects: ["network"], returns: { promise: { effects: ["throws"] } } } }],
  [`show(a: Promise ⊨ { effects: [] })`, { show: { params: { 0: { promise: { effects: [] } } } } }],
  [`open() => Promise ⊨ { effects: [] } & { stop: () ⊨ { effects: ["timer"] } }`, { open: { returns: { promise: { effects: [] }, inside: { stop: { effects: ["timer"] } } } } }],
  [`copy(a) => Promise ⊨ { effects: [] } & a`, { copy: { returns: { promise: { effects: [] }, param: 0 } } }],
  [`retry(a: () ⊨ { runs: "now", effects: [] } => Promise ⊨ { effects: [] })`, { retry: { params: { 0: { runs: "now", effects: [], returns: { promise: { effects: [] } } } } } }],
  [`make() => () ⊨ { effects: [] } => Promise ⊨ { effects: ["throws"] }`, { make: { returns: { effects: [], returns: { promise: { effects: ["throws"] } } } } }],
  // Names.
  [`Dayjs.prototype.add()\n*()\n"#x"()\ngenerated()\n"a b.c"()`, { "Dayjs.prototype.add": {}, "*": {}, "#x": {}, generated: {}, "a b.c": {} }],
  [`f() ⊨ { effects: [], reviewed: "1.0.0" }\ngenerated f(a ⊨ { runs: "now" }) ⊨ { effects: ["unknown"] }`, { f: { effects: [], reviewed: "1.0.0", generated: { effects: ["unknown"], params: { 0: { runs: "now" } } } } }],
  // Any fact.
  [`f(a, b, c) ⊨ { effects: ["a", "b"], throws: true, new: null, x: [-1, 2, 0.5] }`, { f: { effects: ["a", "b"], throws: true, new: null, x: [-1, 2, 0.5] } }],
])("writes %s", (text, functions) => {
  expect(linesOf(functions)).toBe(`module "lib" {\n${text.replace(/^/gm, "  ")}\n}\n`);
});

test("writes modules, and the functions of JavaScript", () => {
  const effects: Effects = {
    "*.css": { import: { effects: [] } },
    old: false,
    empty: { functions: {} },
    twice: [{ version: "1.0.0", import: { effects: [] } }, { version: "2.0.0", functions: { f: { effects: [] } } }],
    globals: { "Math.random": { effects: ["math:random"] }, "new Date": { effects: [] } },
  };
  expect(writeDpts(effects)).toBe(`module "*.css" ⊨ { import: { effects: [] } }

module "old" ⊨ false

module "empty" {}

module "twice" ⊨ { version: "1.0.0", import: { effects: [] } }

module "twice" ⊨ { version: "2.0.0" } {
  f() ⊨ { effects: [] }
}

globals {
  Math.random() ⊨ { effects: ["math:random"] }
  "new Date"() ⊨ { effects: [] }
}
`);
});

test("the names of parameters come from the caller, if there are any", () => {
  const names = { parameters: ["state", "a b", "type"], parameter: () => undefined, returned: () => undefined, inside: () => undefined };
  expect(writeDpts({ lib: { functions: { f: { effects: [], returns: { param: 0 } } } } }, () => names)).toContain("f(state, b, type) ⊨ { effects: [] } => state\n");
});

test("a kind of fact that does not exist yet is written too", () => {
  expect(linesOf({ f: { effects: [], total: { proof: ["x"] } } })).toContain(`f() ⊨ { effects: [], total: { proof: ["x"] } }\n`);
});

test("how the declaration was made is left out", () => {
  const made = (version: string, dependencies: Record<string, string>) =>
    ({ package: "lib", version, checker: "0.0.0", format: 10, productionOnly: true, environment: ["browser"], dependencies, files: { ".": { digest: "x", names: ["a.js"] } }, import: { effects: [] }, commonJs: true, functions: {} }) as const;
  expect(writeDpts({ lib: made("1.0.0", { other: "2.0.0" }) })).toBe(`module "lib" ⊨ { version: "1.0.0", import: { effects: [] }, commonJs: true } {}\n`);
  // Unless nothing else tells two of them apart.
  const text = writeDpts({ lib: [made("1.0.0", { other: "2.0.0" }), made("1.0.0", { other: "3.0.0" }), made("2.0.0", {})] });
  expect(text.match(/dependencies: .*?\}/g)).toEqual([`dependencies: { other: "2.0.0" }`, `dependencies: { other: "3.0.0" }`]);
});
