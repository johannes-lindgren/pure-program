import { describe, expect, test } from "vitest";
import { reasonsFor } from "./required.js";

const setup = `
type Item = { name: string; price: number; tags: string[] };
declare const items: Item[];
declare const document: { title: string };
declare function unseen(item: Item): void;
const shared: Item[] = [];
const log = () => { console.log("Hi"); return 1; };
const rename = (item: Item) => { item.name = "b"; };
const fail = () => { throw new Error("no"); };
const compute = <T>(/** @pure */ getter: () => T): T => getter();
const need2 = (/** @nothrow */ f: () => void, /** @nomutate */ g?: (item: Item) => void) => { f(); };
`;

/** The messages without where the cause is. */
const check = (code: string): string[] => reasonsFor(setup + code).map((message) => message.replace(/ \([^()]*file\.ts:\d+\)/, ""));

const passes = (...codes: string[]): void => test.each(codes)("%s", (code) => expect(check(code)).toEqual([]));
const fails = (cases: Record<string, string>): void => test.each(Object.entries(cases))("%s", (code, message) => expect(check(code)).toEqual([expect.stringContaining(message)]));

describe("@pure", () => {
  passes(
    `/** @pure */ const f = (list: Item[]) => list.map((item) => item.price * 2);`,
    `/** @pure */ export function f(n: number) { return n + 1; }`,
    `/** Adds one.\n * @param n A number.\n * @pure\n */\nexport const f = (n: number) => n + 1;`,
    `/** @pure */ const f = <T>(run: () => T) => run();`,
    `const f = () => log();`,
    `// About @pure functions.\nconst f = () => log();`,
  );
  fails({
    "/** @pure */ const f = () => log();": "This function must be `@pure`, but it calls `log` → `console.log`.",
    "/** @pure */ export function f() { log(); }": "calls `log`",
    "/** See https://example.com/a.\n * @pure */\nconst f = () => log();": "calls `log`",
    "/** @pure */ export default () => log();": "calls `log`",
    "/** @pure */ const f = () => fail();": "calls `fail`, which throws `new Error(\"no\")`",
    "/** @pure */ const f = (item: Item) => unseen(item);": "cannot be determined: it calls `unseen`",
    "class A { /** @pure */ run() { log(); } }": "calls `log`",
    "class A { /** @pure */ run = () => { log(); }; }": "calls `log`",
    "class A { /** @pure */ get n() { return log(); } }": "calls `log`",
    "const o = { /** @pure */ run() { log(); } };": "calls `log`",
    "const o = { /** @pure */ run: () => log() };": "calls `log`",
    "const o = {\n  /** @pure */\n  log,\n};": "calls `console.log`",
    "[1].map(/** @pure */ () => log());": "calls `log`",
    "/** @pure */ function f(a: string): void; function f(a: number): void; function f(a: unknown) { log(); }": "calls `log`",
    "/** Says hi.\n *\n * @pure\n */\nconst f = () => log();": "calls `log`",
    "/** @pure */\n// More.\nconst f = () => log();": "calls `log`",
    "const wrap = (f: () => number) => { /** @pure */ const g = () => f(); return g; };": "calls `f`, a parameter without `@pure`",
  });
});

describe("@nothrow", () => {
  passes(
    `/** @nothrow */ const f = () => log();`,
    `/** @nothrow */ const f = (text: string) => { try { return JSON.parse(text); } catch { return undefined; } };`,
    `/** @nothrow */ const f = (item: Item) => rename(item);`,
  );
  fails({
    "/** @nothrow */ const f = (text: string) => JSON.parse(text);": "calls `JSON.parse`, which can throw",
    "/** @nothrow */ const f = () => { log(); fail(); };": "calls `fail`, which throws",
    "/** @nothrow */ const f = (item: Item) => unseen(item);": "cannot be determined",
  });
  test("more than one tag", () => {
    const messages = check("/** @nothrow @nomutate */ const f = (item: Item) => { item.price = JSON.parse(item.name); };");
    expect(messages).toEqual([expect.stringContaining("must be `@nothrow`"), expect.stringContaining("must be `@nomutate`")]);
  });
});

describe("@nomutate", () => {
  passes(
    `/** @nomutate */ const f = (item: Item) => { console.log(item); };`,
    `/** @nomutate */ const f = (item: Item) => { shared.push(item); };`,
    `/** @nomutate */ const f = (item: Item) => { const copy = { ...item }; rename(copy); return copy; };`,
    `/** @nomutate */ const f = (list: Item[]) => list.toSorted((a, b) => a.price - b.price);`,
    `/** @nomutate */ const f = (list: Item[]) => { const all: Item[] = []; const put = (item: Item) => { all.push(item); }; list.forEach(put); log(); return all; };`,
    `/** @nomutate */ const f = (item: Item) => { document.title = item.name; };`,
    `let count = 0; /** @nomutate */ const f = (item: Item) => { count++; return item.name + count; };`,
    `/** @nomutate */ const f = (name: string) => { rename(items[0]!); };`,
    `/** @nomutate */ const f = (item: Item) => () => { item.name = "later"; };`,
    `class Cart { items: Item[] = []; /** @nomutate */ set(items: Item[]) { this.items = items; } }`,
    `/** @nomutate */ const f = (item: Item, run: (item: Item) => void) => { log(); run(item); };`,
    `/** @nomutate */ const f = (item: Item) => { fail(); };`,
  );
  const changes = "This function must be `@nomutate`, but it changes ";
  const unclear = "This function must be `@nomutate`, but that cannot be determined: it ";
  fails({
    '/** @nomutate */ const f = (item: Item) => { item.name = "b"; };': `${changes}\`item\`.`,
    "/** @nomutate */ const f = (item: Item) => rename(item);": changes,
    "/** @nomutate */ const f = (list: Item[]) => list.sort();": changes,
    '/** @nomutate */ const f = (item: Item) => { item.tags.push("b"); };': `${changes}\`item.tags\`.`,
    '/** @nomutate */ const f = ({ tags }: Item) => { tags.push("b"); };': changes,
    "/** @nomutate */ const f = (item: Item) => { delete (item as any).name; };": changes,
    "/** @nomutate */ const f = (item: Item) => { Object.assign(item, { price: 1 }); };": changes,
    "/** @nomutate */ const f = (item: Item) => { const same = item; same.price = 1; };": changes,
    "/** @nomutate */ const f = (item: Item) => { const g = () => { item.price = 1; }; g(); };": changes,
    "/** @nomutate */ const f = (item: Item) => { [1].forEach((n) => { item.price = n; }); };": changes,
    "/** @nomutate */ const f = (list: Item[]) => list.forEach(rename);": unclear,
    '/** @nomutate */ const f = (list: Item[]) => list.forEach((item) => { item.name = "b"; });': unclear,
    '/** @nomutate */ const f = (list: Item[]) => { for (const item of list) item.name = "b"; };': unclear,
    '/** @nomutate */ const f = (list: Item[]) => { const [item] = list; item!.name = "b"; };': unclear,
    "let last: Item; /** @nomutate */ const f = (item: Item) => { last = item; last.price = 1; };": unclear,
    "let last: Item; const change = () => { last.price = 1; }; /** @nomutate */ const f = (item: Item) => { last = item; change(); };": unclear,
    "const change = (item: Item) => () => { item.price = 1; }; /** @nomutate */ const f = (item: Item) => change(item)();": unclear,
    "const run = (item: Item, g: (item: Item) => void) => g(item); /** @nomutate */ const f = (item: Item) => run(item, rename);": unclear,
    "const run = (item: Item, g: (item: Item) => void) => g(item); /** @nomutate */ const f = (item: Item) => run(item, (other) => { other.price = 1; });": unclear,
    "const same = <T>(x: T): T => x; /** @nomutate */ const f = (item: Item) => same(rename)(item);": "@nomutate",
    "/** @nomutate */ const f = (item: Item) => rename.call(null, item);": "@nomutate",
    "/** @nomutate */ const f = (...args: [Item]) => rename(...args);": unclear,
    "class Box { constructor(public item: Item) {} change() { this.item.price = 1; } } /** @nomutate */ const f = (item: Item) => new Box(item).change();": unclear,
    "let last: Item; class Box { n = rename(last); } /** @nomutate */ const f = (item: Item) => { last = item; new Box(); };": unclear,
    "const o = { set item(item: Item) { item.price = 1; } }; /** @nomutate */ const f = (item: Item) => { o.item = item; };": "@nomutate",
    "/** @nomutate */ const f = (item: Item) => unseen(item);": unclear,
    "class A { set item(item: Item) { item.price = 1; } } const a = new A(); /** @nomutate */ const f = (item: Item) => { a.item = item; };": "@nomutate",
    "/** @nomutate */ const f = (item: Item) => { [item.price] = [1]; };": changes,
    "const inner = { item: items[0]! }; /** @nomutate */ const f = (item: Item) => { inner.item = item; inner.item.price = 1; };": unclear,
    "/** @nomutate */ const f = async (item: Item) => { await 1; item.price = 1; };": changes,
    "/** @nomutate */ const f = function* (item: Item) { yield 1; item.price = 1; };": changes,
    "const add = (item: Item, n: number): void => { if (n > 0) add(item, n - 1); else item.price = 1; }; /** @nomutate */ const f = (item: Item) => add(item, 3);": changes,
    "/** @nomutate */ const f = (item: Item) => setTimeout(() => { item.price = 1; });": "@nomutate",
    "/** @nomutate */ const f = (a: Item, b: Item) => { const o = a.price ? a : b; o.price = 1; };": changes,
    "/** @nomutate */ const f = (item: any) => item.change();": "@nomutate",
  });
});

describe("callback parameters", () => {
  passes(
    `compute(() => 1);`,
    `need2(log); need2(log, (item) => { console.log(item); });`,
    `const twice = (/** @pure */ f: () => number) => compute(f);`,
    `const twice = (/** @pure */ f: () => number) => compute(() => f() + f());`,
    `const twice = (/** @pure */ f: () => number) => need(f);`,
    `const twice = (/** @pure */ f: () => number) => need2(f);`,
    `const pass = (f: Pure<() => number>) => compute(f);`,
    `declare function other(/** @pure */ f?: () => number): void; other(); other(undefined);`,
    `const o = { compute }; o.compute(() => 1);`,
    `type Compute = <T>(/** @pure */ getter: () => T) => T; const other: Compute = compute; other(() => 1);`,
  );
  fails({
    "compute(() => log());": "This function must be `@pure`, but it calls `log`",
    "compute(log);": "calls `console.log`",
    "need2(fail);": "must be `@nothrow`, but it throws",
    "need2(log, Object.assign);": "may change an argument with `Object.assign`",
    "need2(log, rename);": "must be `@nomutate`, but it changes `item`",
    "const twice = (f: () => number) => compute(f);": "cannot be determined",
    "const twice = (f: () => number) => compute(() => f());": "calls `f`, a parameter without `@pure`",
    "const twice = (/** @nothrow */ f: () => number) => compute(f);": "cannot be determined",
    "const twice = (/** @pure */ f: () => number) => { f = log; compute(f); };": "@pure",
    "declare function other(/** @pure */ f: () => number): void; other(log);": "calls `console.log`",
    "declare function other(/** @pure */ ...f: (() => number)[]): void; other(() => 1, log);": "calls `console.log`",
    "declare const all: [() => number]; compute(...all);": "a list of arguments",
    "class Box { constructor(/** @pure */ f: () => number) {} } new Box(log);": "calls `console.log`",
    "const o = { compute }; o.compute(log);": "calls `console.log`",
    "type Compute = (/** @pure */ getter: () => number) => number; declare const other: Compute; other(log);": "calls `console.log`",
    // Then nothing would check what is passed.
    "const other: (f: () => number) => number = compute;": "needs a `@pure` function",
    "[log].map(compute);": "needs a `@pure` function",
    "compute.call(null, log);": "needs a `@pure` function",
    "const other: (f: () => number) => number = (/** @pure */ f) => f();": "needs a `@pure` function",
  });
});

describe("mistakes in tags", () => {
  passes(
    `/** @param n A number.\n * @returns A number.\n * @throws Never.\n * @public\n * @pre n > 0\n * @impure */ const f = (n: number) => n;`,
    `/** Use this in functions with @pure. */ const f = () => log();`,
  );
  const nothing = "does nothing here";
  fails({
    "/** @pur */ const f = () => log();": "There is no tag `@pur`. Did you mean `@pure`?",
    "/** @prue */ const f = () => log();": "`@pure`",
    "/** @Pure */ const f = () => log();": "`@pure`",
    "/** @noThrow */ const f = () => log();": "`@nothrow`",
    "/** @no-throws */ const f = () => log();": "`@nothrow`",
    "/** @nomutates */ const f = () => log();": "`@nomutate`",
    "// @pure\nconst f = () => log();": nothing,
    "/* @pure */ const f = () => log();": nothing,
    "/** @pure */ const n = 1;": nothing,
    "/** @pure */ declare function f(): void;": nothing,
    "interface A { /** @pure */ run(): void }": nothing,
    "/** @pure */ log();": nothing,
    "const f = (/** @nomutate */ item: Item) => item;": nothing,
  });
});
