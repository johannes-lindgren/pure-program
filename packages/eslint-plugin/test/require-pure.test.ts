import { join, parse, relative } from "node:path";
import { RuleTester } from "@typescript-eslint/rule-tester";
import { afterAll, describe, it } from "vitest";
import { requirePure } from "../src/require-pure.js";

RuleTester.afterAll = afterAll;
RuleTester.describe = describe;
RuleTester.it = it;

const tester = new RuleTester({
  languageOptions: {
    parserOptions: { project: "./tsconfig.json", tsconfigRootDir: import.meta.dirname },
  },
});

const setup = `
import type { Pure } from "@pure-program/types";
declare function computed<T>(getter: Pure<() => T>): T;
const log = () => console.log("hi");
const apply = <T>(f: () => T): T => f();
let count = 0;
`;

const valid = (name: string, code: string) => ({ name, code: setup + code });
const invalid = (name: string, code: string, messageId: "impure" | "unknown" = "impure") => ({
  name,
  code: setup + code,
  errors: [{ messageId }],
});

tester.run("require-pure", requirePure, {
  valid: [
    valid("impure where nothing is required", `log(); [1].map(log);`),
    valid("arithmetic", `computed(() => 1 + 2);`),
    valid("pure standard library", `computed(() => [1, 2].map((n) => Math.max(n, 1)).join(" ").trim());`),
    valid("standard library function as a callback", `computed(() => ["1"].map(Number));`),
    valid("local variable", `computed(() => { let sum = 0; for (const n of [1, 2]) sum += n; return sum; });`),
    valid("pure callback", `computed(() => apply(() => 1));`),
    valid("recursion", `const f = (n: number): number => n < 1 ? 0 : f(n - 1); computed(() => f(3));`),
    valid("passing on a Pure parameter", `const g = (f: Pure<() => number>) => computed(f);`),
    valid("calling a part that is Pure", `const g = ({ f }: { f: Pure<() => number> }) => computed(() => f());`),
    valid("using data of a parameter", `const g = (n: number, list: number[]) => computed(() => list.map((item) => item + n).length);`),
    valid("calling a Pure parameter", `const g = (f: Pure<() => number>) => computed(() => f());`),
    valid("Map and Set", `const m = new Map([[1, 2]]); const s = new Set([1]); computed(() => m.get(1) ?? [...s.values()].length + (s.has(1) ? 1 : 0));`),
    valid("JSON", `computed(() => JSON.stringify({ a: [1] }) + String(JSON.parse("1")));`),
    valid("dates with a given time", `computed(() => new Date(0).getTime() + new Date(2020, 1).getFullYear() + Date.UTC(2020));`),
    valid("promises", `computed(async () => { const [a] = await Promise.all([Promise.resolve(1)]); return a; }); computed(() => new Promise((resolve) => resolve(1)).then(() => 2));`),
    valid("regular expressions", `computed(() => "a".replace(/a/g, "b").match(/b/) ?? /c/.test("c"));`),
    valid("errors as values", `computed(() => new Error("no"));`),
    valid("Object functions", `computed(() => Object.entries({ a: 1 }).map(([k]) => k).concat(Object.keys({})));`),
    valid("building an array", `computed(() => { const list: number[] = []; for (const n of [1, 2]) list.push(n); return list; });`),
    valid("building an array in a variable", `computed(() => { let list: number[] = []; list.push(1); return list; });`),
    valid("building an array in a callback", `computed(() => { const list: number[] = []; [1, 2].forEach((n) => list.push(n)); return list; });`),
    valid("building an object", `computed(() => { const o: Record<string, number> = {}; o.a = 1; o["b"] = 2; delete o.a; return o; });`),
    valid("building a Map", `computed(() => { const m = new Map<number, number>(); m.set(1, 2).set(3, 4); return m; });`),
    valid("sorting a copy", `const list = [2, 1]; computed(() => [...list].sort()); computed(() => list.slice().sort().reverse()); computed(() => list.map((n) => n).sort());`),
    valid("Object.assign to a new object", `computed(() => Object.assign({}, { a: 1 }));`),
    valid("changing a local variable in a callback", `computed(() => { let sum = 0; [1].forEach((n) => { sum += n; }); return sum; });`),
    valid("constructor", `class C { a = 1; b: number; constructor() { this.b = 2; } } computed(() => new C().b);`),
    valid("defining an impure function", `computed(() => () => console.log("later"));`),
  ],
  invalid: [
    // Where purity is required
    invalid("inline argument", `computed(() => Math.random());`),
    invalid("argument by name", `computed(log);`),
    invalid("standard library function", `computed(Math.random);`),
    invalid("argument by property", `const o = { log() { console.log(1); } }; computed(o.log);`),
    invalid("annotated constant", `const f: Pure<() => void> = () => console.log(1);`),
    invalid("closure that calls a parameter", `const g = (f: () => number) => computed(() => f()); g(log);`, "unknown"),
    invalid("closure that calls a parameter further out", `const g = (f: () => number) => () => computed(() => f());`, "unknown"),
    invalid("closure that calls a parameter in another closure", `const g = (f: () => number) => computed(() => [1].map(() => f()));`, "unknown"),
    invalid("named closure that calls a parameter", `const g = (f: () => number) => { const h = () => f(); return computed(h); };`, "unknown"),
    invalid("closure that passes on a parameter", `const g = (f: () => number) => computed(() => [1].map(f));`, "unknown"),
    invalid("closure that calls a part of a parameter", `const g = ({ f }: { f: () => number }) => computed(() => f());`, "unknown"),
    invalid("closure that calls a method of a parameter", `const g = (o: { f(): number }) => computed(() => o.f());`, "unknown"),
    invalid("satisfies", `log satisfies Pure<typeof log>;`),
    invalid("property", `const o: { f: Pure<() => void> } = { f: () => console.log(1) };`),
    invalid("shorthand property", `const o: { log: Pure<() => void> } = { log };`),
    invalid("method", `const o: { f: Pure<() => void>; g(): void } = { f() { log(); }, g() { log(); } };`),
    invalid("method in a record", `const o: Record<string, Pure<() => void>> = { f() { log(); } };`),
    invalid("optional parameter", `declare function g(f?: Pure<() => void>): void; g(log);`),

    // What is impure
    invalid("reading a variable that changes", `const bump = () => { count++; }; computed(() => count);`),
    invalid("throwing an error", `computed(() => { throw new Error("no"); });`),
    invalid("side effect further down", `const a = () => log(); const b = () => a(); computed(() => b());`),
    invalid("impure callback to the standard library", `computed(() => [1].map((n) => console.log(n)));`),
    invalid("impure callback to a pure function", `computed(() => apply(log));`),
    invalid("write to a variable outside", `computed(() => count++);`),
    invalid("write to a property", `const o = { n: 1 }; computed(() => { o.n = 2; });`),
    invalid("sort in place", `const list = [2, 1]; computed(() => list.sort());`),
    invalid("the current time", `computed(() => new Date());`),
    invalid("the current time as text", `computed(() => Date());`),
    invalid("changing an array from outside", `const list: number[] = []; computed(() => list.push(1));`),
    invalid("changing a parameter", `const list: number[] = []; const add = (list: number[]) => { list.push(1); }; computed(() => add(list));`),
    invalid("changing an outside array under another name", `const list: number[] = []; computed(() => { const mine = list; mine.push(1); });`),
    invalid("changing an object inside an own object", `const inner = { n: 1 }; computed(() => { const o = { inner }; o.inner.n = 2; });`),
    invalid("changing an element of a copy", `const list = [{ n: 1 }]; computed(() => { const copy = [...list]; copy[0]!.n = 2; });`),
    invalid("Object.assign to an outside object", `const o = {}; computed(() => Object.assign(o, { a: 1 }));`),
    invalid("a variable that no longer holds the own object", `const list: number[] = []; computed(() => { let mine: number[] = []; mine = list; mine.push(1); });`),
    invalid("generator that shares its array", `function* f() { const list: number[] = []; yield list; list.push(1); } computed(() => f());`),
    invalid("this in a method", `class C { n = 0; add() { this.n++; } } const c = new C(); computed(() => c.add());`),
    invalid("impure field initializer", `class C { n = Math.random(); constructor() {} } computed(() => new C());`),

    // What cannot be determined
    invalid("function without source", `declare function f(): number; computed(() => f());`, "unknown"),
    invalid("callback without a requirement", `const g = (f: () => number) => computed(f);`, "unknown"),
    invalid("any", `declare const x: any; computed(() => x.y());`, "unknown"),
  ],
});

// RuleTester runs in the root directory, and paths are relative to where ESLint runs.
const file = relative(parse(import.meta.dirname).root, join(import.meta.dirname, "file.ts")).replaceAll("\\", "/");

const explained = (name: string, code: string, messageId: "impure" | "unknown", reason: string) => ({
  name,
  code: setup + code,
  errors: [{ messageId, data: { reason } }],
});

tester.run("require-pure explanations", requirePure, {
  valid: [],
  invalid: [
    explained("direct call", `computed(() => Math.random());`, "impure", `calls \`Math.random\` (${file}:7)`),
    explained(
      "call further down",
      `const a = () => log(); computed(() => a());`,
      "impure",
      `calls \`a\` → \`log\` → \`console.log\` (${file}:4)`,
    ),
    explained("callback in place", `computed(() => [1].map(() => Math.random()));`, "impure", `calls \`Math.random\` (${file}:7)`),
    explained("assignment", `computed(() => count++);`, "impure", `assigns to \`count\` (${file}:7)`),
    explained(
      "assignment further down",
      `const a = () => { count = 1; }; computed(() => a());`,
      "impure",
      `calls \`a\`, which assigns to \`count\` (${file}:7)`,
    ),
    explained(
      "untraceable",
      `declare const x: any; computed(() => x.y());`,
      "unknown",
      `uses a function that cannot be traced: \`x.y\` (${file}:7)`,
    ),
    explained("listed function itself", `computed(Math.random);`, "impure", "is not known to be free of side effects"),
  ],
});

const text = `
const isText = (x: unknown): x is string => typeof x === "string";
const noisy = (x: unknown): x is string => { console.log(x); return true; };
type Guard = (x: unknown) => boolean;
const arrayOf = (item: Guard): Guard => (xs) => Array.isArray(xs) && xs.every(item);
const objectOf = (guards: Record<string, Guard>): Guard => (x) => Object.entries(guards).every(([key, guard]) => guard((x as Record<string, unknown>)[key]));
const anyOf = (...guards: Guard[]): Guard => (x) => guards.some((guard) => guard(x));
const allOf = (guards: Guard[]): Guard => (x) => { for (const guard of guards) if (!guard(x)) return false; return true; };
const log2 = (x: unknown): Guard => { console.log(x); return isText; };
function named(item: Guard) { function check(x: unknown) { return item(x); } return check; }
const compose = <A, B, C>(f: (b: B) => C, g: (a: A) => B) => (a: A) => f(g(a));
const same = <T>(x: T): T => x;
const curry = (a: Guard) => (b: Guard) => (x: unknown) => a(x) && b(x);
declare const secret: () => Guard;
declare const unseen: Guard;
declare const y: unknown;
`;

tester.run("functions that return functions", requirePure, {
  valid: [
    ...[
      `const isTexts = arrayOf(isText); computed(() => isTexts(y));`,
      `computed(() => arrayOf(isText)(y));`,
      `computed(() => arrayOf(arrayOf(isText))(y));`,
      `computed(() => arrayOf((x) => x === 1)(y));`,
      `computed(() => named(isText)(y));`,
      `computed(() => objectOf({ id: isText, tags: arrayOf(isText), more: objectOf({ a: isText }) })(y));`,
      `const guards = { id: isText }; computed(() => objectOf({ ...guards, b: isText })(y));`,
      `computed(() => anyOf(isText, arrayOf(isText))(y));`,
      `computed(() => allOf([isText, arrayOf(isText)])(y));`,
      `const list = [isText]; computed(() => allOf(list)(y));`,
      `const guards = { text: arrayOf(isText), bad: noisy }; computed(() => guards.text(y));`,
      `computed(() => curry(isText)(isText)(y));`,
      `computed(() => compose((n: number) => n + 1, (s: string) => s.length)("a"));`,
      `computed(() => same(arrayOf(isText))(y));`,
      `computed(() => same(same(isText))(y));`,
      `const optional = (item: Guard) => anyOf((x) => x === undefined, item); computed(() => optional(isText)(y));`,
      `const entity = (guards: Record<string, Guard>) => objectOf({ id: isText, ...guards }); computed(() => entity({ a: isText })(y));`,
      `const pick = (strict: boolean) => strict ? isText : arrayOf(isText); computed(() => pick(true)(y));`,
      `const isTexts = arrayOf(isText); const f: Pure<Guard> = isTexts;`,
      `const f: Pure<Guard> = arrayOf(isText);`,
      `computed(() => [[1], [2]].map(arrayOf(isText)));`,
      `computed(() => isText.bind(null)(y)); computed(() => isText.call(null, y));`,
      // Building a function does not call what it keeps.
      `computed(() => objectOf({ id: noisy }));`,
      `const g = (options: { check: Guard }) => 1; computed(() => g({ check: noisy }));`,
      `const g = (guards: Guard[]) => guards.every((guard) => guard(1)); computed(() => g([isText]));`,
      `const tree = (depth: number): Guard => depth > 0 ? arrayOf(isText) : isText; computed(() => tree(1)(y));`,
      // Nor does passing on a function that is only kept.
      `const later = (f: Guard) => ({ f }); computed(() => later(noisy));`,
      `class Box { constructor(private f: Guard) {} } computed(() => new Box(noisy));`,
      `const lazy = (f: Guard) => () => arrayOf(f); computed(() => lazy(noisy)());`,
      `const down = (n: number, f: Guard): number => n > 0 ? down(n - 1, f) : 0; computed(() => down(1, noisy));`,
      `const sum = (list: number[]) => { let n = 0; const add = same((x: number) => { n += x; }); list.forEach(add); return n; }; computed(() => sum([1]));`,
    ].map((code) => valid(code, text + code)),
  ],
  invalid: [
    ...[
      `const isTexts = arrayOf(noisy); computed(() => isTexts(y));`,
      `computed(() => arrayOf(noisy)(y));`,
      `computed(() => arrayOf(arrayOf(noisy))(y));`,
      `computed(() => named(noisy)(y));`,
      `computed(() => objectOf({ id: noisy })(y));`,
      `computed(() => objectOf({ id(x) { console.log(x); return true; } })(y));`,
      `computed(() => objectOf({ a: objectOf({ id: noisy }) })(y));`,
      `const guards = { id: noisy }; computed(() => objectOf({ ...guards })(y));`,
      `const guards = { id: noisy }; const isUser = objectOf(guards); computed(() => isUser(y));`,
      `computed(() => anyOf(isText, noisy)(y));`,
      `computed(() => allOf([isText, noisy])(y));`,
      `const guards = { bad: arrayOf(noisy) }; computed(() => guards.bad(y));`,
      `computed(() => curry(noisy)(isText)(y));`,
      `computed(() => curry(isText)(noisy)(y));`,
      `computed(() => same(arrayOf(noisy))(y));`,
      `computed(() => log2(1)(y));`,
      `const optional = (item: Guard) => anyOf((x) => x === undefined, item); computed(() => optional(noisy)(y));`,
      `const entity = (guards: Record<string, Guard>) => objectOf({ id: isText, ...guards }); computed(() => entity({ a: noisy })(y));`,
      `const pick = (strict: boolean) => strict ? isText : noisy; computed(() => pick(true)(y));`,
      `const f: Pure<Guard> = arrayOf(noisy);`,
      `const f: Pure<Guard> = objectOf({ id: noisy });`,
      `computed(() => noisy.bind(null)(y));`,
      `const g = (guards: Guard[]) => guards.every((guard) => guard(1)); computed(() => g([noisy]));`,
      `const g = (options: { check: Guard }) => options.check(1); computed(() => g({ check: noisy }));`,
      `const run = (f: Guard) => { const inner = () => f(1); return inner(); }; computed(() => run(noisy));`,
      `const run = (f: Guard) => { const inner = () => f(1); return [1].map(inner); }; computed(() => run(noisy));`,
      `const run = (f: Guard) => { const g = f; return g(1); }; computed(() => run(noisy));`,
      `const make = (f: Guard = noisy) => () => f(1); computed(() => make()());`,
      `const run = ({ f }: { f: Guard }) => f(1); computed(() => run({ f: noisy }));`,
      `const run = (...all: Guard[]) => all[0](1); computed(() => run(noisy));`,
      `const run = (n: number, f: Guard) => f(n); const all: [number, Guard] = [1, noisy]; computed(() => run(...all));`,
      `const even = (n: number, f: Guard): boolean => n > 0 ? odd(n - 1, f) : true; const odd = (n: number, f: Guard): boolean => n > 0 ? even(n - 1, f) : f(n); computed(() => even(2, noisy));`,
      `const outer = (f: Guard) => arrayOf(f)([1]); computed(() => outer(noisy));`,
      `const wrap = (f: Guard) => { return function again(x: unknown): boolean { return same(f)(x); }; }; computed(() => wrap(noisy)(1));`,
      `const tag = (text: TemplateStringsArray, f: Guard) => f(1); computed(() => tag\`${"${noisy}"}\`);`,
      `class Box { constructor(f: Guard) { f(1); } } computed(() => new Box(noisy));`,
      `const counter = () => { let n = 0; return () => ++n; }; const next = counter(); computed(() => next());`,
    ].map((code) => invalid(code, text + code)),
    ...[
      `computed(() => secret()(y));`,
      `computed(() => arrayOf(unseen)(y));`,
      `computed(() => objectOf({ id: unseen })(y));`,
      `const g = (guards: Record<string, Guard>) => objectOf(guards)(1); declare const guards: Record<string, Guard>; computed(() => g(guards));`,
      `const guards: Record<string, Guard> = { id: isText }; guards.id = noisy; computed(() => objectOf(guards)(y));`,
      `const guards = [isText]; guards.push(noisy); computed(() => allOf(guards)(y));`,
      `let isTexts = arrayOf(isText); isTexts = noisy; computed(() => isTexts(y));`,
      `const loop = (): Guard => loop(); computed(() => loop()(y));`,
      `const f: Pure<(options: { check: Guard }) => boolean> = (options) => options.check(1);`,
      `class Box { constructor(private f: Guard) {} run() { return this.f(1); } } computed(() => new Box(noisy).run());`,
      `const later = (f: Guard) => ({ f }); computed(() => later(noisy).f(1));`,
      `const run = (f: Guard) => { f = noisy; return () => f(1); }; computed(() => run(isText)());`,
      `declare const guards: Guard[]; computed(() => guards.every((guard) => guard(1)));`,
      `computed(() => [isText, unseen].every((guard) => guard(1)));`,
    ].map((code) => invalid(code, text + code, "unknown")),
  ],
});

const own = `
type Item = { name: string; tags: string[] };
const shared: Item = { name: "a", tags: [] };
const add = (list: number[], n: number) => { list.push(n); };
const rename = (item: Item) => { item.name = "b"; return item; };
const make = (): Item => ({ name: "a", tags: [] });
declare const items: Item[];
declare const key: string;
`;

tester.run("changing objects", requirePure, {
  valid: [
    ...[
      `computed(() => { const list: number[] = []; add(list, 1); return list; });`,
      `computed(() => add([], 1));`,
      `const addTwo = (list: number[]) => { add(list, 1); add(list, 2); }; computed(() => { const list: number[] = []; addTwo(list); return list; });`,
      `computed(() => rename({ name: "a", tags: [] }));`,
      `computed(() => { const item = make(); item.name = "b"; return item; });`,
      `computed(() => { const item = rename(make()); item.name = "c"; return item; });`,
      `computed(() => { const item = rename({ ...shared }); item.name = "c"; return item; });`,
      `computed(() => { let list; if (count) list = [1]; else list = [2]; list.push(3); return list; });`,
      `computed(() => { const list: number[] = []; { { list.push(1); } } for (const n of [1]) { if (n) list.push(n); } return list; });`,
      `computed(() => { const list: number[] = []; const put = (n: number) => { list.push(n); }; put(1); return list; });`,
      `computed(() => { let n = 0; const next = () => ++n; next(); return next(); });`,
      `const counter = () => { const o = { n: 0 }; const next = () => { o.n++; }; next(); return next; }; computed(() => counter());`,
      `computed(() => { const o = (() => ({ a: 1 }))(); o.a = 2; return o; });`,
      `computed(() => ((o: { a: number }) => { o.a = 1; return o; })({ a: 0 }));`,
      `computed(() => { function A() {} A.prototype.run = () => 1; return A; });`,
      `class Sum { n = 0; add(n: number) { this.n += n; return this; } twice(n: number) { return this.add(n).add(n); } } computed(() => { const sum = new Sum(); sum.add(1); return sum.twice(2).n; });`,
      `class Sum { n: number; constructor() { this.n = 0; this.reset(); } reset() { this.n = 1; } } computed(() => new Sum().n);`,
      // What is inside is new as well.
      `computed(() => { const groups = new Map<string, Item[]>(); for (const item of items) { if (!groups.has(item.name)) groups.set(item.name, []); groups.get(item.name)!.push(item); } return groups; });`,
      `computed(() => { const groups = new Map<string, Item[]>(); for (const item of items) { const group = groups.get(item.name) ?? []; group.push(item); groups.set(item.name, group); } return groups; });`,
      `computed(() => { const groups: Record<string, Item[]> = Object.create(null); for (const item of items) { groups[item.name] ??= []; groups[item.name]!.push(item); } return groups; });`,
      `computed(() => { const rows: number[][] = [[], []]; rows[0]!.push(1); for (const row of rows) row.push(2); return rows; });`,
      `computed(() => { const o = { list: [] as number[], n: 1 }; o.list.push(1); return o; });`,
    ].map((code) => valid(code, own + code)),
  ],
  invalid: [
    ...[
      `const list: number[] = []; computed(() => add(list, 1));`,
      `const addTwo = (list: number[]) => { add(list, 1); }; const list: number[] = []; computed(() => addTwo(list));`,
      `computed(() => rename(shared));`,
      `computed(() => { const item = rename(shared); return item; });`,
      `computed(() => { const same = (item: Item) => item; const item = same(shared); item.name = "c"; });`,
      `computed(() => { let item = make(); item = shared; item.name = "c"; });`,
      `computed(() => { const item = count ? make() : shared; item.name = "c"; });`,
      `const f: Pure<(list: number[]) => void> = (list) => { list.push(1); };`,
      `const f: Pure<(item: Item) => Item> = rename;`,
      `computed(() => items.map(rename));`,
      `computed(() => items.forEach((item) => { item.name = "b"; }));`,
      `computed(() => { for (const item of items) item.name = "b"; });`,
      `computed(() => { const [item] = items; item!.name = "b"; });`,
      `computed(() => { const copy = [...items]; copy[0]!.name = "b"; });`,
      `computed(() => { const copy = { ...shared }; copy.tags.push("b"); });`,
      `computed(() => { const list = [make()]; list.push(shared); list[0]!.name = "b"; });`,
      `computed(() => { const o = { item: make() }; o.item = shared; o.item.name = "b"; });`,
      `computed(() => { const o = { item: make() }; Object.assign(o, { item: shared }); o.item.name = "b"; });`,
      `const put = (o: { item: Item }) => { o.item = shared; }; computed(() => { const o = { item: make() }; put(o); o.item.name = "b"; });`,
      `computed(() => { const o = { item: make() }; const other = o; other.item = shared; o.item.name = "b"; });`,
      `const cached = (() => { const item = make(); return () => item; })(); computed(() => { cached().name = "b"; });`,
      `class Sum { n = 0; add(n: number) { this.n += n; return this; } } const sum = new Sum(); computed(() => sum.add(1));`,
      `class Sum { n = 0; add(n: number) { this.n += n; return this; } } const sum = new Sum(); const more = (sum: Sum) => sum.add(1); computed(() => more(sum));`,
      `const run = (f: () => void) => f(); computed(() => run.call(null, () => console.log(1)));`,
      `const run = (f: () => void) => f(); computed(() => run.apply(null, [() => console.log(1)]));`,
      `const run = (f: () => void) => () => f(); computed(() => run.call(null, () => console.log(1))());`,
      `computed(() => add.call(null, shared as any, 1));`,
      `class A { at = Date.now(); } class B extends A {} computed(() => new B());`,
      // Everything has the same prototype.
      `computed(() => { ([] as any[]).constructor.prototype.last = 1; });`,
      `computed(() => { const o: Record<string, any> = {}; o[key] ??= {}; o[key].polluted = 1; });`,
      `computed(() => { const o: Record<string, any> = {}; o.__proto__.polluted = 1; });`,
      `computed(() => { function A() {} A.prototype = Array.prototype; A.prototype.last = 1; });`,
      `computed(() => { function A() {} Object.assign(A, { prototype: Array.prototype }); A.prototype.last = 1; });`,
      `computed(() => { const g = globalThis as any; g.x = 1; });`,
    ].map((code) => invalid(code, own + code)),
  ],
});
