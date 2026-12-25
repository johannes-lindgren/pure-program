/** A `.d.pts` file says the same as the JSON, and nothing in it is ignored. */
import { describe, expect, test } from "vitest";
import { readDpts, writeDpts, type Effects } from "../src/index.js";

const read = (text: string): Effects => readDpts(text, "file.d.pts");
/** What a file with these functions has for the first library. */
const functionsIn = (text: string): unknown => (read(`module "lib" {\n${text}\n}`).lib as { functions: unknown }).functions;

test.each<[string, object]>([
  [`add(a, b) ⊨ { effects: [] }`, { add: { effects: [] } }],
  [`sort(items) ⊨ { effects: [{ mutates: 0 }] }`, { sort: { effects: [{ mutates: 0 }] } }],
  [`load(id, onDone: (user) ⊨ { runs: "later", effects: ["dom"] }) ⊨ { effects: ["network", "throws"] }`, { load: { effects: ["network", "throws"], params: { 1: { runs: "later", effects: ["dom"] } } } }],
  [`makeCounter() => () ⊨ { effects: [{ mutates: "this" }] }`, { makeCounter: { returns: { effects: [{ mutates: "this" }] } } }],
  // Without a signature, for something that can be no function.
  [`on(name, f ⊨ { runs: "later" }) ⊨ { effects: [] }`, { on: { effects: [], params: { 1: { runs: "later" } } } }],
  [`all(* ⊨ { runs: "later" })`, { all: { params: { "*": { runs: "later" } } } }],
  [`all(first: (), * ⊨ { runs: "later" })`, { all: { params: { 0: {}, "*": { runs: "later" } } } }],
  [`all(first, ...others ⊨ { runs: "now" }) ⊨ { effects: [] }`, { all: { effects: [], rest: 1, params: { 1: { runs: "now" } } } }],
  // What a function gives.
  [`copy(list) ⊨ { effects: [] } => new`, { copy: { effects: [], returns: "new" } }],
  [`count(list) => primitive`, { count: { returns: "primitive" } }],
  [`useCallback(f, deps) => f`, { useCallback: { returns: { param: 0 } } }],
  [`chain(a) => this`, { chain: { returns: { param: "this" } } }],
  [`cache(f) => ⊨ { new: true }`, { cache: { returns: { new: true } } }],
  [`curry(f) => (a) => a`, { curry: { returns: { returns: { param: 0 } } } }],
  [`watch(f) => { stop: () ⊨ { effects: ["timer"] }, 0: new, *: primitive }`, { watch: { returns: { inside: { stop: { effects: ["timer"] }, 0: "new", "*": "primitive" } } } }],
  [`context() => () & { Provider: () ⊨ { effects: [] } } ⊨ { effects: [], keeps: [] }`, { context: { returns: { effects: [], keeps: [], inside: { Provider: { effects: [] } } } } }],
  // What a callback gets, with a parameter that is mentioned before it is there.
  [`withLock(run: (release: () ⊨ { effects: ["lock"] }) ⊨ { runs: "now" })`, { withLock: { params: { 0: { runs: "now", params: { 0: { effects: ["lock"] } } } } } }],
  [`produce(recipe: (draft: new, base: state) ⊨ { runs: "now" }, state)`, { produce: { params: { 0: { runs: "now", params: { 0: "new", 1: { param: 1 } } } } } }],
  [`memo(f: () ⊨ { runs: "now" } => ⊨ { runs: "later" })`, { memo: { params: { 0: { runs: "now", returns: { runs: "later" } } } } }],
  [`listen(handlers: {} ⊨ { runs: "later" }, more: { "on-end": () ⊨ { runs: "later" } })`, { listen: { params: { 0: { runs: "later", inside: {} }, 1: { inside: { "on-end": { runs: "later" } } } } } }],
  // Promises.
  [`load(id) ⊨ { effects: ["network"] } => Promise ⊨ { effects: ["throws"] }`, { load: { effects: ["network"], returns: { promise: { effects: ["throws"] } } } }],
  [`show(user: Promise ⊨ { effects: [] })`, { show: { params: { 0: { promise: { effects: [] } } } } }],
  [`open() => Promise ⊨ { effects: [] } & { stop: () ⊨ { effects: ["timer"] } }`, { open: { returns: { promise: { effects: [] }, inside: { stop: { effects: ["timer"] } } } } }],
  [`copy(a) => Promise ⊨ { effects: [] } & a`, { copy: { returns: { promise: { effects: [] }, param: 0 } } }],
  [`retry(f: () ⊨ { runs: "now", effects: [] } => Promise ⊨ { effects: [] })`, { retry: { params: { 0: { runs: "now", effects: [], returns: { promise: { effects: [] } } } } } }],
  [`make() => () ⊨ { effects: [] } => Promise ⊨ { effects: ["throws"] }`, { make: { returns: { effects: [], returns: { promise: { effects: ["throws"] } } } } }],
  // Names.
  [`Dayjs.prototype.add() * () "#x"() generated() "a b.c"()`, { "Dayjs.prototype.add": {}, "*": {}, "#x": {}, generated: {}, "a b.c": {} }],
  [`f() ⊨ { effects: [], reviewed: "1.0.0" } generated f(g ⊨ { runs: "now" }) ⊨ { effects: ["unknown"] }`, { f: { effects: [], reviewed: "1.0.0", generated: { effects: ["unknown"], params: { 0: { runs: "now" } } } } }],
  // JSON5.
  [`f() ⊨ { /* why */ 'effects': ["a", 'b',], "throws": true, new: null, x: [-1, +2, .5, 0x10, 1e3], } // end`, { f: { effects: ["a", "b"], throws: true, new: null, x: [-1, 2, 0.5, 16, 1000] } }],
])("reads %s", (text, functions) => {
  expect(functionsIn(text)).toEqual(functions);
  // The way that it is written has the same content.
  const effects = { lib: { functions } } as Effects;
  expect(read(writeDpts(effects))).toEqual(effects);
});

test("reads modules, and the functions of JavaScript", () => {
  const text = `// A comment
    module "*.css" ⊨ { import: { effects: [] } }
    module "old" ⊨ false
    module "empty" {}
    globals { Math.random() ⊨ { effects: ["math:random"] } "new Date"() ⊨ { effects: [] } }`;
  const effects = { "*.css": { import: { effects: [] } }, old: false, empty: { functions: {} }, globals: { "Math.random": { effects: ["math:random"] }, "new Date": { effects: [] } } };
  expect(read(text)).toEqual(effects);
  expect(read(writeDpts(effects as Effects))).toEqual(effects);
  expect(read("")).toEqual({});
});

test("the names of parameters come from the caller, if there are any", () => {
  const names = { parameters: ["state", "a b", "type"], parameter: () => undefined, returned: () => undefined, inside: () => undefined };
  expect(writeDpts({ lib: { functions: { f: { effects: [], returns: { param: 0 } } } } }, () => names)).toContain("f(state, b, type) ⊨ { effects: [] } => state\n");
});

test("a kind of fact that does not exist yet is read, so that whoever checks it can report it", () => {
  expect(functionsIn(`f() ⊨ { effects: [], total: { proof: ["x"] } }`)).toEqual({ f: { effects: [], total: { proof: ["x"] } } });
});

describe("reports", () => {
  test.each([
    // A mistake must not make something disappear.
    [`f() ⊨ { effects: [], effects: ["network"] }`, `"effects" is there twice`],
    [`f() ⊨ { effects: ["network"] } f() ⊨ { effects: [] }`, "f is described twice"],
    [`f() ⊨ { effects: [] } "f"() ⊨ { effects: [] }`, "f is described twice"],
    [`f(a ⊨ { runs: "now" }, a ⊨ { runs: "later" })`, "two parameters with the name a"],
    [`f() => { a: new, "a": primitive }`, "a is described twice"],
    [`f(...a, b)`, "Only * can come after"],
    [`f(* ⊨ { runs: "later" }, b)`, "it is the last one"],
    [`f(*)`, "* needs a description"],
    [`f(...a) ⊨ { rest: 0 }`, `"rest" is there twice`],
    [`f(g: (...a) ⊨ { runs: "now" })`, "... is only for"],
    [`f() ⊨ { effects: [], params: {} }`, `"params" does not go in the block`],
    [`f() ⊨ { returns: "new" }`, `"returns" does not go in the block`],
    [`f() => ⊨ { inside: {} }`, `"inside" does not go in the block`],
    [`f() ⊨ { generated: {} }`, `"generated" does not go in the block`],
    [`generated f() ⊨ { effects: [] }`, "there is no entry for f"],
    [`f() ⊨ { effects: [] } ⊨ { effects: ["network"] }`, "The name of a function was expected"],
    // Types, and names that mean nothing.
    [`f(id: string)`, `"string" does not say what happens`],
    [`f() => void`, `"void" is not "new"`],
    [`f() => a`, `"a" is not "new"`],
    [`f(a) => () => a`, `"a" is not "new"`],
    [`f(g: (a: b, b) ⊨ { runs: "now" })`, `"b" is not "new"`],
    [`f(g: g)`, `"g" does not say`],
    [`f(new)`, `cannot be called "new"`],
    [`f => new`, "come its parameters"],
    [`f() => { a: ⊨ { effects: [] } }`, "no colon"],
    [`f() => { a }`, "a needs a description"],
    [`f() => { a: () } => new`, "Only a function can return something"],
    [`f() => () { a: new }`, "comes &"],
    [`f(a b)`, "a comma"],
    // Other characters, and what is not JSON5.
    [`f() ⊧ { effects: [] }`, "This is ⊧ (U+22A7), which only looks like ⊨ (U+22A8)"],
    [`f() ⊢ { effects: [] }`, "U+22A2"],
    [`f() { effects: [] }`, "comes &"],
    [`f() ⊨ { effects: [network] }`, `A text needs quotes: "network"`],
    [`f() ⊨ { effects: ["a" "b"] }`, ", was expected"],
    [`f() ⊨ { effects: [,] }`, "A value was expected"],
    [`f() ⊨ { effects: [\`a\`] }`, "A value was expected"],
    [`f() ⊨ { effects: [...others] }`, "A value was expected"],
    [`f() ⊨ { x: 1_000 }`, "is not a number in JSON5"],
    [`f() ⊨ { x: 010 }`, "Octal literals"],
    [`f() ⊨ { effects: ["a] }`, "Unterminated string"],
    [`f() ⊨ { effects: [] } /* `, "expected"],
    [`f() ⊨ `, "but this is"],
  ])("%s", (text, message) => expect(() => functionsIn(text)).toThrow(message));

  test.each([
    [`module "a" {} module "a" {}`, "a is described twice"],
    [`module "globals" {}`, "without module"],
    [`module a {}`, "comes an import path"],
    [`declare module "a" {}`, "A file has blocks"],
    [`module "a" ⊨ { functions: {} }`, `"functions" does not go in the block`],
    [`module "a" {`, "the end of the file"],
    [`module "a" {} }`, "A file has blocks"],
  ])("%s", (text, message) => expect(() => read(text)).toThrow(message));

  test("where it is", () => expect(() => read(`module "a" {\r\n  f() ⊨ { effects: [] }\r\n  g() ⊨ [] }`)).toThrow(/^file\.d\.pts:3:9: /));
});

test("a name such as `__proto__` is only a name", () => {
  const effects = read(`module "__proto__" { __proto__() ⊨ { effects: [], __proto__: { throws: false } } => { __proto__: new } }`);
  expect(Object.keys(effects)).toEqual(["__proto__"]);
  expect(Object.getPrototypeOf(effects)).toBe(Object.prototype);
  expect(read(writeDpts(effects))).toEqual(effects);
  const library = Object.entries(effects)[0]![1] as { functions: object };
  expect(Object.keys(Object.values(library.functions)[0])).toEqual(["effects", "__proto__", "returns"]);
});

test("writing and reading gives the same again, for anything", () => {
  let seed = 1;
  const random = (): number => (seed = (seed * 48_271) % 2_147_483_647) / 2_147_483_647;
  const pick = <T>(all: readonly T[]): T => all[Math.floor(random() * all.length)]!;
  const maybe = (chance: number, make: () => object): object => (random() < chance ? make() : {});
  const NAMES = ["a", "b", "f", "*", "0", "12", "007", "new", "primitive", "this", "generated", "module", "Box.add", "a.b.c", "new Date", "#x", "", "é", "a\u2028b", "\\", `"'`, "⊨", "// x", "x\ny", "constructor", ".", "a."];
  const some = <T>(max: number, key: () => string, make: () => T): Record<string, T> => Object.fromEntries(Array.from({ length: Math.floor(random() * (max + 1)) }, () => [key(), make()]));
  const place = (): number | string => pick([0, 1, 2, 3, 300, "this"]);
  const positions = (): string => pick(["0", "1", "2", "5", "30", "*"]);
  const effects = (): unknown[] => Array.from({ length: Math.floor(random() * 3) }, () => pick<unknown>(["network", "throws", "react:hook", `odd"'\\`, { mutates: place() }, { escapes: place() }]));
  const passed = (depth: number): object => ({
    ...maybe(0.7, () => ({ runs: pick(["now", "later"]) })),
    ...maybe(0.3, () => ({ effects: effects() })),
    ...(depth > 0 && { ...maybe(0.4, () => notEmpty("params", some(3, positions, () => given(depth - 1)))), ...maybe(0.2, () => ({ returns: passed(depth - 1) })), ...maybe(0.2, () => ({ inside: some(3, () => pick(NAMES), () => passed(depth - 1)) })) }),
  });
  /** No parameters are the same as nothing about them. */
  const notEmpty = (key: string, value: object): object => (Object.keys(value).length > 0 ? { [key]: value } : {});
  const called = (depth: number): object => ({
    ...maybe(0.8, () => ({ effects: effects() })),
    ...maybe(0.2, () => ({ throws: pick([true, false]) })),
    ...maybe(0.2, () => ({ mutates: [place()] })),
    ...maybe(0.2, () => ({ rest: pick([0, 1, 2, 7, 300]) })),
    ...maybe(0.2, () => ({ passesOn: [place()] })),
    ...(depth > 0 && { ...maybe(0.6, () => notEmpty("params", some(4, positions, () => passed(depth - 1)))), ...maybe(0.6, () => ({ returns: given(depth - 1) })) }),
  });
  const given = (depth: number): unknown =>
    pick([
      () => "new",
      () => "primitive",
      () => ({ param: place() }),
      () => ({ ...called(depth), ...maybe(0.3, () => ({ param: place() })), ...maybe(0.3, () => ({ new: true })), ...maybe(0.3, () => ({ keeps: ["*", 0] })), ...(depth > 0 && maybe(0.4, () => ({ inside: some(3, () => pick(NAMES), () => given(depth - 1)) }))) }),
    ])();
  const entry = (): object => ({ ...called(4), ...maybe(0.2, () => ({ reviewed: "1.0.0" })), ...maybe(0.2, () => ({ generated: called(3) })) });

  for (let round = 0; round < 3_000; round++) {
    const all = { lib: { ...maybe(0.5, () => ({ version: "1", import: { effects: [] } })), functions: some(4, () => pick(NAMES), entry) } } as unknown as Effects;
    const text = writeDpts(all);
    expect(read(text), text).toEqual(all);
    expect(writeDpts(read(text))).toBe(text);
  }
});

test("a promise has facts of its own", () => {
  expect(functionsIn(`load() => Promise ⊨ { effects: [] } & new`)).toEqual({ load: { returns: { new: true, promise: { effects: [] } } } });
  expect(() => functionsIn(`load() => Promise`)).toThrow("⊨");
  expect(() => functionsIn(`load() => Promise ⊨ { effects: [] } & primitive`)).toThrow("A promise is not a primitive value");
  expect(() => functionsIn(`load(Promise)`)).toThrow('A parameter cannot be called "Promise"');
  expect(() => functionsIn(`load() => ⊨ { promise: { effects: [] } }`)).toThrow('"promise" does not go in the block');
});
