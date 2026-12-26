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
const need2 = (/** @effects sideEffect, log */ f: () => void, /** @effects log */ g?: (item: Item) => void) => { f(); };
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

describe("@effects without `throws`", () => {
  passes(
    `/** @effects sideEffect, log, readsMutable */ const f = () => log();`,
    `/** @effects sideEffect, log, readsMutable */ const f = (text: string) => { try { return JSON.parse(text); } catch { return undefined; } };`,
    `/** @effects sideEffect, log, readsMutable */ const f = (item: Item) => rename(item);`,
  );
  fails({
    "/** @effects sideEffect, log, readsMutable */ const f = (text: string) => JSON.parse(text);": "calls `JSON.parse`, which can throw",
    "/** @effects sideEffect, log, readsMutable */ const f = () => { log(); fail(); };": "calls `fail`, which throws",
    "/** @effects sideEffect, log, readsMutable */ const f = (item: Item) => unseen(item);": "cannot be determined",
  });
  test("more than one tag", () => {
    const messages = check("/** @effects log\n * @pure */ const f = (item: Item) => { item.price = JSON.parse(item.name); };");
    expect(messages).toEqual([expect.stringContaining("must be `@effects log`"), expect.stringContaining("must be `@pure`")]);
  });
});

describe("@effects without `mutates`", () => {
  passes(
    `/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { console.log(item); };`,
    `/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { const copy = { ...item }; rename(copy); return copy; };`,
    `/** @effects log, throws, readsMutable, dom */ const f = (list: Item[]) => list.toSorted((a, b) => a.price - b.price);`,
    `/** @effects log, throws, readsMutable, dom */ const f = (list: Item[]) => { const all: Item[] = []; const put = (item: Item) => { all.push(item); }; list.forEach(put); log(); return all; };`,
    `/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => () => { item.name = "later"; };`,
    `/** @effects log, throws, readsMutable, dom */ const f = (item: Item, run: (item: Item) => void) => { log(); run(item); };`,
    `/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { fail(); };`,
  );
  const changes = "This function must be `@effects log, throws, readsMutable, dom`, but it changes ";
  const unclear = "This function must be `@effects log, throws, readsMutable, dom`, but that cannot be determined: it ";
  fails({
    // A change of something else is an effect too, which the list does not have.
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { shared.push(item); };": "calls `shared.push`",
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { document.title = item.name; };": "assigns to `document.title`",
    "let count = 0; /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { count++; return item.name + count; };": "assigns to `count`",
    "/** @effects log, throws, readsMutable, dom */ const f = (name: string) => { rename(items[0]!); };": "calls `rename`",
    "class Cart { items: Item[] = []; /** @effects log, throws, readsMutable, dom */ set(items: Item[]) { this.items = items; } }": "assigns to `this.items`",
    '/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { item.name = "b"; };': `${changes}\`item\`.`,
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => rename(item);": changes,
    "/** @effects log, throws, readsMutable, dom */ const f = (list: Item[]) => list.sort();": changes,
    '/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { item.tags.push("b"); };': `${changes}\`item.tags\`.`,
    '/** @effects log, throws, readsMutable, dom */ const f = ({ tags }: Item) => { tags.push("b"); };': changes,
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { delete (item as any).name; };": changes,
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { Object.assign(item, { price: 1 }); };": changes,
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { const same = item; same.price = 1; };": changes,
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { const g = () => { item.price = 1; }; g(); };": "it ",
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { [1].forEach((n) => { item.price = n; }); };": changes,
    "/** @effects log, throws, readsMutable, dom */ const f = (list: Item[]) => list.forEach(rename);": "it ",
    '/** @effects log, throws, readsMutable, dom */ const f = (list: Item[]) => list.forEach((item) => { item.name = "b"; });': changes,
    '/** @effects log, throws, readsMutable, dom */ const f = (list: Item[]) => { for (const item of list) item.name = "b"; };': changes,
    '/** @effects log, throws, readsMutable, dom */ const f = (list: Item[]) => { const [item] = list; item!.name = "b"; };': changes,
    "let last: Item; /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { last = item; last.price = 1; };": "it ",
    "let last: Item; const change = () => { last.price = 1; }; /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { last = item; change(); };": "it ",
    "const change = (item: Item) => () => { item.price = 1; }; /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => change(item)();": "it ",
    "const run = (item: Item, g: (item: Item) => void) => g(item); /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => run(item, rename);": "it ",
    "const run = (item: Item, g: (item: Item) => void) => g(item); /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => run(item, (other) => { other.price = 1; });": "it ",
    "const same = <T>(x: T): T => x; /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => same(rename)(item);": "@effects",
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => rename.call(null, item);": "@effects",
    "/** @effects log, throws, readsMutable, dom */ const f = (...args: [Item]) => rename(...args);": "it ",
    "class Box { constructor(public item: Item) {} change() { this.item.price = 1; } } /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => new Box(item).change();": "it ",
    "let last: Item; class Box { n = rename(last); } /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { last = item; new Box(); };": "it ",
    "const o = { set item(item: Item) { item.price = 1; } }; /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { o.item = item; };": "@effects",
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => unseen(item);": unclear,
    "class A { set item(item: Item) { item.price = 1; } } const a = new A(); /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { a.item = item; };": "@effects",
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { [item.price] = [1]; };": changes,
    "const inner = { item: items[0]! }; /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => { inner.item = item; inner.item.price = 1; };": "it ",
    "/** @effects log, throws, readsMutable, dom */ const f = async (item: Item) => { await 1; item.price = 1; };": changes,
    "/** @effects log, throws, readsMutable, dom */ const f = function* (item: Item) { yield 1; item.price = 1; };": changes,
    "const add = (item: Item, n: number): void => { if (n > 0) add(item, n - 1); else item.price = 1; }; /** @effects log, throws, readsMutable, dom */ const f = (item: Item) => add(item, 3);": changes,
    "/** @effects log, throws, readsMutable, dom */ const f = (item: Item) => setTimeout(() => { item.price = 1; });": "@effects",
    "/** @effects log, throws, readsMutable, dom */ const f = (a: Item, b: Item) => { const o = a.price ? a : b; o.price = 1; };": changes,
    "/** @effects log, throws, readsMutable, dom */ const f = (item: any) => item.change();": "@effects",
  });
});

describe("@effects with changes of an argument", () => {
  passes(
    `/** @effects throws, mutates(0) */ const f = (n: number) => n + 1;`,
    `/** @effects throws, mutates(0) */ const f = (text: string) => { if (!text) fail(); return JSON.parse(text); };`,
    `/** @effects throws, mutates(0) */ const f = (item: Item) => rename(item);`,
    `/** @effects throws, mutates(0) */ const f = (item: Item) => { item.name = "b"; };`,
    `/** @effects throws, mutates(0) */ const f = (list: Item[]) => list.sort();`,
    `/** @effects throws, mutates(0), escapes(1) */ const f = (list: Item[], item: Item) => { list.push(item); };`,
    `/** @effects throws, mutates(0) */ const f = (item: Item) => { item.tags.push("b"); };`,
    `/** @effects throws, mutates(0) */ const f = ({ tags }: Item) => { tags.push("b"); };`,
    `/** @effects throws, mutates(0) */ const f = (list: Item[]) => { for (const item of list) item.price = 0; };`,
    `/** @effects throws, mutates(0) */ const f = (list: Item[]) => { list.forEach((item) => { item.price = 0; }); };`,
    `class Box { n: number; /** @effects throws */ constructor(n: number) { this.n = n; } }`,
    `class Box { n: number; /** @pure */ constructor(n: number) { this.n = n; } }`,
  );
  fails({
    "/** @effects throws */ const f = () => log();": "must be `@effects throws`, but it calls `log` → `console.log`",
    "/** @effects throws */ const f = () => Math.random();": "calls `Math.random`",
    "/** @effects throws */ const f = () => Date.now();": "calls `Date.now`",
    "/** @effects throws */ const f = () => new Date();": "calls `Date`",
    "let count = 0; export const add = () => { count++; }; /** @effects throws */ const f = () => count;": "reads `count`, which can change",
    "let count = 0; /** @effects throws */ const f = () => { count = 1; };": "assigns to `count`",
    "/** @effects throws, mutates(0) */ const f = (item: Item) => { shared.push(item); };": "calls `shared.push`",
    "/** @effects throws, mutates(0) */ const f = (item: Item) => { log(); item.name = 'b'; };": "calls `log`",
    "/** @effects throws, mutates(0) */ const f = (item: Item) => unseen(item);": "cannot be determined",
    "class A { n = 0; /** @effects throws */ add() { this.n++; } }": "`this.n`",
    "class A { list: number[] = []; /** @effects throws */ add() { this.list.push(1); } }": "`this.list.push`",
    "const other = items[0]!; /** @effects throws, mutates(0) */ const f = (item: Item) => { item.tags = other.tags; item.tags.push('b'); };": "@effects",
    "const other = items[0]!; /** @effects throws, mutates(0) */ const f = (list: Item[]) => { list.push(other); list[0]!.price = 1; };": "@effects",
    "const other = items[0]!; const put = (list: Item[]) => { list[0] = other; }; /** @effects throws, mutates(0) */ const f = (list: Item[]) => { put(list); list[0]!.price = 1; };": "@effects",
    "const other = items[0]!; /** @effects throws, mutates(0) */ const f = (list: Item[]) => { [list[0]] = [other]; list[0]!.price = 1; };": "@effects",
    "const other = items[0]!; /** @effects throws, mutates(0) */ const f = (item: Item) => { item = other; item.tags.push('b'); };": "@effects",
    "const other = items[0]!; /** @effects throws, mutates(0) */ const f = (item: Item = other) => { item.tags.push('b'); };": "@effects",
    "const other = items[0]!; /** @effects throws, mutates(0) */ const f = ({ tags = other.tags }: Partial<Item>) => { tags.push('b'); };": "@effects",
    "const other = items[0]!; /** @effects throws, mutates(0) */ const f = (item: Item) => { const [found = other] = [item]; found.tags.push('b'); };": "@effects",
    "const other = items[0]!; const tag = (item: Item) => { item.tags.push('b'); }; /** @effects throws, mutates(0) */ const f = (item: Item) => { tag({ ...other }); };": "@effects",
  });
});

/** Each of these is not pure, for one or more reasons. */
test.each([
  `() => log()`, `() => fail()`, `(item: Item) => rename(item)`, `(item: Item) => unseen(item)`, `(item: Item) => { item.tags.push("b"); }`, `(list: Item[]) => list.forEach(rename)`,
  `(list: Item[]) => { for (const { tags } of list) tags.push("b"); }`, `(item: Item) => { shared.push(item); }`, `() => Math.random()`, `function (this: Item) { this.price = 1; }`,
  `(item: Item) => { const o = { item }; o.item.price = 1; }`, `(list: Item[]) => { const copy = [...list]; copy[0]!.price = 1; }`, `(list: Item[]) => list.reduce((a, b) => { a.price += b.price; return a; }, list[0]!)`,
])("`@pure` is an error: %s", (code) => {
  expect(check(`/** @pure */ export const f = ${code};`)).not.toEqual([]);
});

describe("callback parameters", () => {
  passes(
    `compute(() => 1);`,
    `need2(log); need2(log, (item) => { console.log(item); });`,
    `const twice = (/** @pure */ f: () => number) => compute(f);`,
    `const twice = (/** @pure */ f: () => number) => compute(() => f() + f());`,
    `const twice = (/** @pure */ f: () => number) => need(f);`,
    `const twice = (/** @pure */ f: () => number) => need2(f);`,
    `declare function other(/** @pure */ f?: () => number): void; other(); other(undefined);`,
    `const o = { compute }; o.compute(() => 1);`,
    `type Compute = <T>(/** @pure */ getter: () => T) => T; const other: Compute = compute; other(() => 1);`,
  );
  fails({
    "compute(() => log());": "This function must be `@pure`, but it calls `log`",
    "compute(log);": "calls `console.log`",
    "need2(fail);": "must be `@effects sideEffect, log`, but it throws",
    "need2(log, Object.assign);": "may change an argument with `Object.assign`",
    "need2(log, rename);": "must be `@effects log`, but it changes `item`",
    "const twice = (f: () => number) => compute(f);": "cannot be determined",
    "const twice = (f: () => number) => compute(() => f());": "calls `f`, a parameter without `@pure`",
    "const twice = (/** @effects sideEffect, log, readsMutable */ f: () => number) => compute(f);": "may have the effect `sideEffect`, according to the tag of `f`",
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
    "/** @no-throws */ const f = () => log();": "Did you mean `@effects`?",
    "/** @nothrow */ const f = () => log();": "Did you mean `@effects`?",
    "/** @noMutate */ const f = () => log();": "Did you mean `@effects`?",
    "/** @noEffect */ const f = () => log();": "There is no tag `@noEffect`. Did you mean `@pure`?",
    "/** @noEffects */ const f = () => log();": "`@pure`",
    "/** @nomutates */ const f = () => log();": "Did you mean `@effects`?",
    "/** @noThrow */ const f = () => log();": "There is no tag `@noThrow`. Did you mean `@effects`?",
    "/** @noMutation */ const f = () => log();": "There is no tag `@noMutation`. Did you mean `@effects`?",
    "// @pure\nconst f = () => log();": nothing,
    "/* @pure */ const f = () => log();": nothing,
    "/** @pure */ const n = 1;": nothing,
    "/** @pure */ declare function f(): void;": nothing,
    "interface A { /** @pure */ run(): void }": nothing,
    "/** @pure */ log();": nothing,
    "const f = (/** @effects log */ item: Item) => item;": nothing,
  });
});
