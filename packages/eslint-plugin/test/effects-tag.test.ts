/** The tag `@effects`, which is the most that a function may do. Mostly attempts to get something past the list. */
import { describe, expect, test } from "vitest";
import { reasonsFor } from "./required.js";
import { escapes, mutates, param, thisObject } from "@pure-program/analysis";

const setup = `import { attach, save, saveAll, Store } from "keeper";
type Item = { name: string; price: number; tags: string[]; next?: Item };
declare const items: Item[];
declare function unseen(item: Item): void;
declare const flag: boolean;
const shared: Item[] = [];
const cache = new Map<string, Item>();
const log = () => { console.log("Hi"); };
const fail = (): never => { throw new Error("no"); };
const rename = (item: Item) => { item.name = "b"; };
const put = (list: Item[], item: Item) => { list.push(item); };
const store = new Store();
void [attach, save, saveAll, items, unseen, flag, shared, cache, log, fail, rename, put, store];
`;

const settings = {
  effects: {
    packages: {
      keeper: {
        import: { effects: [] },
        functions: {
          save: { effects: ["disk", escapes(param(0))] },
          saveAll: { effects: ["disk", escapes(param(0))], rest: 0 },
          attach: { effects: [mutates(param(0)), escapes(param(1))] },
          Store: { effects: [], returns: "new" },
          "Store.add": { effects: [mutates(thisObject), escapes(param(0))] },
        },
      },
    },
  },
};

/** The messages without where the cause is. */
const check = (code: string): string[] => reasonsFor(setup + code, settings).map((message) => message.replace(/ \([^()]*file\.ts:\d+\)/, ""));
const passes = (...codes: string[]): void => test.each(codes)("passes: %s", (code) => expect(check(code)).toEqual([]));
/** Each has one problem, with this text in it. */
const fails = (cases: Record<string, string>): void => test.each(Object.entries(cases))("fails: %s", (code, message) => expect(check(code)).toEqual([expect.stringContaining(message)]));

describe("effects with a name", () => {
  passes(
    `/** @effects log */ const f = () => log();`,
    `/** @effects log, random */ const f = () => { log(); return Math.random(); };`,
    // It is the most that a function may do, and not what it does.
    `/** @effects log, random, throws */ const f = () => 1;`,
    `/** @effects throws */ const f = (text: string) => JSON.parse(text);`,
    `/** @effects log, throws */ export function f() { log(); fail(); }`,
    `/** @effects sideEffect, readsMutable */ const f = (item: Item) => { shared.push(item); };`,
    `let n = 0; export const add = () => { n++; }; /** @effects readsMutable */ const f = () => n;`,
    `/** @effects unknown */ const f = (item: Item) => { unseen(item); };`,
    `class A { /** @effects log */ run() { log(); } }`,
    `const o = { /** @effects log */ run: () => log() };`,
    `[1].map(/** @effects log */ () => log());`,
    `/** @effects disk */ const f = () => { save({}); };`,
    `/** @effects log */ const f = (run: () => void) => { log(); run(); };`,
  );
  fails({
    "/** @effects random */ const f = () => log();": "This function must be `@effects random`, but it calls `log` → `console.log`.",
    "/** @effects log */ const f = () => { log(); return Math.random(); };": "calls `Math.random`",
    "/** @effects log */ const f = () => { log(); fail(); };": "calls `fail`, which throws",
    "/** @effects log */ const f = (text: string) => { log(); return JSON.parse(text); };": "can throw",
    "/** @effects throws */ const f = () => { log(); fail(); };": "calls `log`",
    "/** @effects log */ const f = () => { log(); setTimeout(() => {}, 1); };": "setTimeout",
    "/** @effects log */ const f = () => { [1].forEach(() => { Date.now(); }); };": "Date.now",
    "/** @effects log */ const f = () => { const g = () => () => Math.random(); return g()(); };": "Math.random",
    "/** @effects log */ const f = async () => { log(); await Promise.resolve(); return Math.random(); };": "Math.random",
    "/** @effects log */ const f = (item: Item) => { unseen(item); };": "cannot be determined: it calls `unseen`",
    "/** @effects log */ const f = (item: Item) => { shared.push(item); };": "calls `shared.push`",
    "let n = 0; /** @effects log */ const f = () => { n = 1; };": "assigns to `n`",
    "let n = 0; export const add = () => { n++; }; /** @effects log */ const f = () => n;": "reads `n`, which can change",
    // A name of its own is not covered by another one.
    "/** @effects sideEffect */ const f = () => log();": "calls `log`",
    "/** @effects log */ const f = () => { save({}); };": "has the effect `disk`",
    "/** @effects log */ const f = () => { const o = { get a() { return Math.random(); } }; return o.a; };": "Math.random",
    "/** @effects log */ const f = () => `${{ toString: () => String(Math.random()) }}`;": "Math.random",
    "class A { /** @effects log */ get n() { return Math.random(); } }": "Math.random",
    "/** @effects log */ export default () => Math.random();": "Math.random",
    "/** @effects log */ const f = (0, () => Math.random());": "Math.random",
    "/** @effects log */ const f = (globalThis as any).f;": "does nothing here",
  });
  test("each function has its own list, and a tag vouches for nothing", () => {
    expect(check(`/** @effects log */ const f = () => { log(); return Math.random(); }; /** @effects log */ const g = () => f();`)).toHaveLength(2);
    expect(check(`/** @effects log */ const f = () => 1; /** @pure */ const g = () => f();`)).toEqual([]);
    expect(check(`/** @effects log */ const f = () => log(); /** @pure */ const g = () => f();`)).toEqual([expect.stringContaining("must be `@pure`, but it calls `f` → `log`")]);
  });
});

describe("mutates", () => {
  passes(
    `/** @effects mutates(item) */ const f = (item: Item) => { item.name = "b"; };`,
    `/** @effects mutates(0) */ const f = (item: Item) => { item.name = "b"; };`,
    `/** @effects mutates( item ) */ const f = (item: Item) => rename(item);`,
    `/** @effects mutates(0) */ const f = ({ tags }: Item) => { tags.push("b"); };`,
    `/** @effects mutates(item) */ const f = (item: Item) => { item.tags.push("b"); };`,
    `/** @effects mutates(list) */ const f = (list: Item[]) => list.sort();`,
    `/** @effects mutates(list) */ const f = (list: Item[]) => { for (const item of list) item.price = 0; };`,
    `/** @effects mutates(list) */ const f = (list: Item[]) => { list.forEach((item) => { item.price = 0; }); };`,
    `/** @effects mutates(a), mutates(b) */ const f = (a: Item, b: Item) => { a.price = b.price; b.price = 0; };`,
    `/** @effects mutates(rest) */ const f = (first: Item, ...rest: number[]) => { rest.push(first.price); };`,
    `/** @effects log, mutates(item) */ const f = (item: Item) => { log(); rename(item); };`,
    `/** @effects log */ const f = () => { log(); const item = { ...items[0]! }; rename(item); return item; };`,
    `class A { n = 0; /** @effects mutates(this) */ add() { this.n++; } }`,
    `class A { list: number[] = []; /** @effects mutates(this) */ add(n: number) { this.list.push(n); } }`,
    `class A { list: number[] = []; /** @effects mutates(this) */ add(n: number) { this.list = [...this.list, n]; } }`,
    `/** @effects sideEffect */ const f = (item: Item) => rename(item);`,
    `/** @effects mutates(item) */ function f(this: Item, item: Item) { item.price = this.price; }`,
  );
  const changes = "but it changes `";
  fails({
    '/** @effects log */ const f = (item: Item) => { item.name = "b"; };': `${changes}item\``,
    '/** @effects mutates(a) */ const f = (a: Item, b: Item) => { b.name = "b"; };': `${changes}b\``,
    '/** @effects mutates(1) */ const f = (a: Item, b: Item) => { a.name = "b"; };': `${changes}a\``,
    "/** @effects mutates(a) */ const f = (a: Item, b: Item) => { rename(b); };": changes,
    "/** @effects mutates(a) */ const f = (a: Item, b: Item) => { b.tags.push('b'); };": changes,
    "/** @effects mutates(a) */ const f = (a: Item, b: Item) => { const c = flag ? a : b; c.price = 1; };": changes,
    "/** @effects mutates(a) */ const f = (a: Item, b: Item) => { [a, b].forEach(rename); };": "@effects mutates(a)",
    "/** @effects mutates(a) */ const f = (a: Item, b: Item) => { a.next = b; a.next.price = 1; };": "@effects mutates(a)",
    "/** @effects mutates(a) */ const f = (a: Item, b: Item) => { const o = { item: b }; o.item.price = 1; };": "@effects mutates(a)",
    "/** @effects mutates(a) */ const f = (a: Item, b: Item) => { rename.call(null, b); };": "@effects mutates(a)",
    "/** @effects mutates(a) */ const f = (a: Item, ...rest: Item[]) => { rest[0]!.price = 1; };": "@effects mutates(a)",
    "/** @effects mutates(a) */ const f = function (a: Item, b: Item) { (arguments[1] as Item).price = 1; };": "@effects mutates(a)",
    "/** @effects mutates(item) */ const f = (item: Item) => { items[0]!.price = 1; };": "assigns to",
    "/** @effects mutates(item) */ const f = (item: Item) => { item = items[0]!; item.price = 1; };": "@effects mutates(item)",
    "/** @effects mutates(item) */ const f = (item: Item = items[0]!) => { item.price = 1; };": "@effects mutates(item)",
    "/** @effects mutates(item) */ const f = (item: Item) => { item.tags = items[0]!.tags; item.tags.push('b'); };": "@effects mutates(item)",
    "/** @effects mutates(list) */ const f = (list: Item[]) => { list.push(items[0]!); list.at(-1)!.price = 1; };": "@effects mutates(list)",
    "/** @effects mutates(item) */ const f = (item: Item) => { rename(item); log(); };": "calls `log`",
    "class A { n = 0; /** @effects mutates(item) */ add(item: Item) { this.n++; } }": "`this.n`",
    "class A { n = 0; /** @effects mutates(this) */ add(item: Item) { this.n++; item.price = 0; } }": `${changes}item\``,
    "class A { n = 0; /** @effects mutates(this) */ add(item: Item) { this.n++; shared.pop(); } }": "`shared.pop`",
    "class A { list = shared; /** @effects mutates(this) */ add() { this.list = items; this.list.pop(); } }": "`this.list.pop`",
    "class A { get list() { return shared; } /** @effects mutates(this) */ add() { this.list.pop(); } }": "`this.list.pop`",
    "class A { static n = 0; /** @effects mutates(this) */ add() { A.n++; } }": "`A.n`",
    "class A { n = 0; /** @effects mutates(this) */ add(other: A) { other.n++; } }": `${changes}other\``,
    "class A { n = 0; /** @effects mutates(this) */ add(other: A) { const self = flag ? this : other; self.n++; } }": "@effects mutates(this)",
    "class A { n = 0; /** @effects mutates(this) */ add(other: A) { (function (this: A) { this.n++; }).call(other); } }": "@effects mutates(this)",
  });
});

describe("escapes", () => {
  passes(
    `/** @effects sideEffect, readsMutable */ const f = (item: Item) => { cache.set(item.name, item); };`,
    `/** @effects disk, escapes(item) */ const f = (item: Item) => { save(item); };`,
    `/** @effects disk, escapes(item) */ const f = (item: Item) => { save({ item }); };`,
    `/** @effects disk, escapes(a) */ const f = (a: Item, b: Item) => { save(a); return b; };`,
    // These do not keep the object.
    `/** @effects disk */ const f = (item: Item) => { save({ name: item.name }); };`,
    `/** @effects disk */ const f = (item: Item) => { save([item.price]); };`,
    `/** @effects disk */ const f = (item: Item) => { save({}); return item; };`,
    `/** @effects disk */ const f = (item: Item) => { save({}); return () => item; };`,
    `/** @effects disk */ const f = (list: Item[]) => { save({}); return list.map((item) => ({ ...item, price: 1 })); };`,
    // Kept in another argument, or in \`this\`.
    `/** @effects mutates(list), escapes(item) */ const f = (list: Item[], item: Item) => { list.push(item); };`,
    `/** @effects mutates(0), escapes(1) */ const f = (list: Item[], item: Item) => { put(list, item); };`,
    `/** @effects mutates(target), escapes(item) */ const f = (target: Item, item: Item) => { attach(target, item); };`,
    `/** @effects mutates(a), escapes(b) */ const f = (a: Item, b: Item) => { a.next = b; };`,
    `class A { list: Item[] = []; /** @effects mutates(this), escapes(item) */ add(item: Item) { this.list.push(item); } }`,
    `class A { last?: Item; /** @effects mutates(this), escapes(item) */ add(item: Item) { this.last = item; } }`,
    // What the function itself created holds it, and is gone after that.
    `/** @effects log */ const f = (item: Item) => { log(); const list = [item]; list.push(item); return list.length; };`,
    `/** @effects log */ const f = (item: Item) => { log(); const mine: Item[] = []; put(mine, item); return mine.length; };`,
    `/** @effects log */ const f = (item: Item) => { log(); const mine = new Store(); mine.add(item); };`,
    `/** @effects mutates(item) */ const f = (item: Item) => { item.name = item.tags.join(); };`,
  );
  const keeps = (name: string): string => `but it keeps \`${name}\` after the call`;
  fails({
    "/** @effects disk */ const f = (item: Item) => { save(item); };": keeps("item"),
    "/** @effects disk, escapes(a) */ const f = (a: Item, b: Item) => { save(b); };": keeps("b"),
    "/** @effects disk, escapes(a) */ const f = (a: Item, b: Item) => { save(a); save(b); };": keeps("b"),
    "/** @effects disk */ const f = (item: Item) => { save({ item }); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { save({ all: { first: item } }); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { save([item]); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { save([...[item]]); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { save({ ...item }); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { save(item.tags); };": keeps("item"),
    "/** @effects disk */ const f = ({ tags }: Item) => { save(tags); };": "after the call",
    "/** @effects disk */ const f = (item: Item) => { const { tags } = item; save(tags); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { const same = item; const other = same; save(other); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { let last: Item | undefined; last = item; save(last); };": keeps("item"),
    "/** @effects disk */ const f = (a: Item, b: Item) => { let last = b; for (const n of [1, 2]) { save(last); last = a; void n; } };": "after the call",
    "/** @effects disk */ const f = (item: Item) => { const box: { item?: Item } = {}; box.item = item; save(box); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { const box: Item[] = []; box.push(item); save(box); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { const box: Item[] = []; const same = box; same.push(item); save(box); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { const box: Item[] = []; put(box, item); save(box); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { save(() => item); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { save(class { item = item; }); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { save({ get() { return item; } }); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { const get = () => item; save(get); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { save(flag ? {} : item); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item | undefined) => { save(item ?? {}); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { saveAll({}, item); };": keeps("item"),
    "/** @effects disk */ const f = (all: Item[]) => { saveAll(...all); };": keeps("all"),
    "/** @effects disk */ const f = (all: Item[]) => { for (const item of all) save(item); };": keeps("all"),
    "/** @effects disk */ const f = (all: Item[]) => { all.forEach((item) => { save(item); }); };": keeps("all"),
    "/** @effects disk */ const f = (all: Item[]) => { all.forEach(save); };": keeps("all"),
    "/** @effects disk */ const f = (all: Item[]) => { save(all.map((item) => item)); };": keeps("all"),
    "/** @effects disk */ const f = (all: Item[]) => { save(all.filter((item) => item.price > 1)); };": keeps("all"),
    "/** @effects disk */ const f = (...all: Item[]) => { save(all); };": keeps("all"),
    "/** @effects disk */ const f = function (item: Item) { save(arguments); };": "cannot be determined",
    "const pass = (item: Item) => { save(item); }; /** @effects disk */ const f = (item: Item) => { pass(item); };": keeps("item"),
    "const same = <T>(x: T): T => x; /** @effects disk */ const f = (item: Item) => { save(same(item)); };": keeps("item"),
    "const wrap = (item: Item) => ({ item }); /** @effects disk */ const f = (item: Item) => { save(wrap(item)); };": keeps("item"),
    "class Box { constructor(public item: Item) {} } /** @effects disk */ const f = (item: Item) => { save(new Box(item)); };": keeps("item"),
    "const again = (item: Item, n: number): void => { if (n > 0) again(item, n - 1); else save(item); }; /** @effects disk */ const f = (item: Item) => { again(item, 3); };": keeps("item"),
    "const a = (item: Item, n: number): void => { if (n > 0) b(item, n); }; const b = (item: Item, n: number): void => { save(item); a(item, n - 1); }; /** @effects disk */ const f = (item: Item) => { a(item, 3); };": keeps("item"),
    "/** @effects disk */ const f = async (item: Item) => { await 1; save(await Promise.resolve(item)); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { const g = (x: Item) => { save(x); }; g(item); };": keeps("item"),
    "/** @effects disk */ const f = (item: Item) => { try { throw item; } catch (error) { save(error as object); } };": keeps("item"),
    "class A { /** @effects disk */ add() { save(this); } }": keeps("this"),
    "class A { list: Item[] = []; /** @effects disk */ add() { save(this.list); } }": keeps("this"),
    // Kept in what may be changed.
    "/** @effects mutates(list) */ const f = (list: Item[], item: Item) => { list.push(item); };": keeps("item"),
    "/** @effects mutates(list) */ const f = (list: Item[], item: Item) => { put(list, item); };": keeps("item"),
    "/** @effects mutates(list) */ const f = (list: Item[], item: Item) => { list[0] = item; };": keeps("item"),
    "/** @effects mutates(target) */ const f = (target: Item, item: Item) => { attach(target, item); };": keeps("item"),
    "/** @effects mutates(a) */ const f = (a: Item, b: Item) => { Object.assign(a, { next: b }); };": keeps("b"),
    "/** @effects mutates(a) */ const f = (a: Item, b: Item) => { [a.next] = [b]; };": keeps("b"),
    "/** @effects mutates(a) */ const f = (a: Item, b: Item) => { ({ b: a.next } = { b }); };": keeps("b"),
    "/** @effects mutates(into) */ const f = (into: Set<Item>, item: Item) => { into.add(item); };": keeps("item"),
    "/** @effects mutates(into) */ const f = (into: Store, item: Item) => { into.add(item); };": keeps("item"),
    "class A { last?: Item; /** @effects mutates(this) */ add(item: Item) { this.last = item; } }": keeps("item"),
    "class A { list: Item[] = []; /** @effects mutates(this) */ add(item: Item) { this.list.push(item); } }": keeps("item"),
    "class A { list: Item[] = []; /** @effects mutates(this) */ add(item: Item) { this.list = [...this.list, item]; } }": keeps("item"),
    "class A { get?: () => Item; /** @effects mutates(this) */ add(item: Item) { this.get = () => item; } }": keeps("item"),
    // The effect of keeping it outside is not covered by `escapes`.
    "/** @effects escapes(item) */ const f = (item: Item) => { shared.push(item); };": "`shared.push`",
    "/** @effects escapes(item) */ const f = (item: Item) => { save(item); };": "`disk`",
  });
});

describe("an object that was kept is not the function's own any more", () => {
  passes(
    `/** @effects disk */ const f = () => { const item = { price: 1 }; item.price = 2; save(item); };`,
    `/** @effects disk */ const f = () => { const item = { price: 1 }; save({ price: item.price }); item.price = 2; };`,
    `/** @effects disk */ const f = () => { const a = { price: 1 }; const b = { price: 1 }; save(a); b.price = 2; };`,
    `/** @effects disk */ const f = () => { for (const n of [1, 2]) { const item = { price: 1 }; item.price = n; save(item); } };`,
    `/** @pure */ const f = () => { const next = (): void => { save(next); }; next.count = 1; return next; };`,
    `/** @effects log */ const f = () => { log(); const mine = new Store(); const item = { price: 1 }; mine.add(item); item.price = 2; };`,
  );
  fails({
    "/** @effects disk */ const f = () => { const item = { price: 1 }; save(item); item.price = 2; };": "assigns to `item.price`",
    "/** @effects disk */ const f = () => { const list: number[] = []; save(list); list.push(1); };": "`list.push`",
    "/** @effects disk */ const f = () => { const item = { ...items[0]! }; save(item); rename(item); };": "@effects disk",
    "/** @effects disk */ const f = () => { const item = { price: 1 }; save({ item }); item.price = 2; };": "`item.price`",
    "/** @effects disk */ const f = () => { const item = { price: 1 }; const box = { item }; save(box); item.price = 2; };": "`item.price`",
    "/** @effects disk */ const f = () => { const item = { price: 1 }; const same = item; save(item); same.price = 2; };": "`same.price`",
    "/** @effects disk */ const f = () => { const item = { price: 1 }; for (const n of [1, 2]) { item.price = n; save(item); } };": "`item.price`",
    "/** @effects disk */ const f = () => { const item = { price: 1 }; const change = () => { item.price = 2; }; save(item); change(); };": "`item.price`",
    "const pass = (item: object) => { save(item); }; /** @effects disk */ const f = () => { const item = { price: 1 }; pass(item); item.price = 2; };": "`item.price`",
    "/** @effects disk */ const f = () => { const next = (): void => { save(next); }; next(); next.count = 1; return next; };": "count`",
    "/** @effects disk */ const f = () => { const next = (): void => { save(next); }; [1].forEach(next); next.count = 1; return next; };": "count`",
    "/** @effects disk */ const f = () => { const list = [{ price: 1 }]; list.forEach(save); list.pop(); };": "`list.pop`",
  });
});

describe("callback parameters", () => {
  const run = `const run = (/** @effects log, throws */ f: () => void): void => { f(); }; `;
  const each = `const each = (/** @effects mutates(item) */ f: (item: Item, other: Item) => void): void => { f({ ...items[0]! }, items[0]!); }; `;
  passes(
    `${run} run(log); run(() => { log(); fail(); }); run(() => {});`,
    `${run} const again = (/** @pure */ f: () => void) => { run(f); };`,
    `${run} const again = (/** @effects log */ f: () => void) => { run(f); };`,
    `${run} const again = (/** @effects log */ f: () => void) => { run(() => f()); };`,
    `const again = (/** @effects log */ f: () => void) => { need2(f); }; const need2 = (/** @effects sideEffect, log, readsMutable */ f: () => void) => { f(); };`,
    `${each} each(rename); each((item, other) => { item.price = other.price; });`,
    `${each} type Each = (/** @effects mutates(0) */ f: (item: Item, other: Item) => void) => void; const other: Each = each; other(rename);`,
    `declare function all(/** @effects log */ ...f: (() => void)[]): void; all(log, log);`,
    `/** @effects log */ const f = (/** @effects log */ g: () => void) => { g(); };`,
    `/** @effects log, throws */ const f = (/** @effects log */ g: () => void) => { log(); g(); };`,
  );
  fails({
    [`${run} run(() => { Math.random(); });`]: "This function must be `@effects log, throws`, but it calls `Math.random`",
    [`${run} const again = (f: () => void) => { run(f); };`]: "cannot be determined",
    [`${run} const again = (f: () => void) => { run(() => f()); };`]: "a parameter without `@effects`",
    [`${run} const again = (/** @effects random */ f: () => void) => { run(f); };`]: "`random`",
    [`${run} const again = (/** @effects log, random */ f: () => void) => { run(() => f()); };`]: "a parameter without `@effects`",
    [`${run} const again = (/** @effects sideEffect, log, readsMutable */ f: () => void) => { run(f); };`]: "may have the effect `sideEffect`, according to the tag of `f`",
    [`${run} const other: (f: () => void) => void = run;`]: "needs a `@effects log, throws` function",
    [`${run} const other: (/** @effects log, throws, random */ f: () => void) => void = run;`]: "needs a `@effects log, throws` function",
    [`${run} run.call(null, log);`]: "needs a `@effects log, throws` function",
    [`${run} const all: [() => void] = [log]; run(...all);`]: "a list of arguments",
    [`${each} each((item, other) => { other.price = item.price; });`]: "changes `other`",
    [`${each} each((_, other) => { rename(other); });`]: "changes `other`",
    [`${each} each((...both) => { both[1]!.price = 1; });`]: "@effects mutates(item)",
    [`${each} each((item) => { shared.push(item); });`]: "`shared.push`",
    [`const last = (/** @effects mutates(b) */ f: (a: Item, b: Item) => void): void => { f(items[0]!, { ...items[0]! }); }; last(rename);`]: "changes `item`",
    // The function that calls it has a tag of its own.
    "/** @pure */ const f = (/** @effects log */ g: () => void) => { g(); };": "calls `g`, which may do more than that, according to its own tag",
    "/** @effects random */ const f = (/** @effects log */ g: () => void) => { g(); };": "calls `g`",
    "/** @pure */ const f = (/** @effects log */ g: () => void) => { [1].forEach(() => g()); };": "calls `g`",
    "const call = (h: () => void) => { h(); }; /** @pure */ const f = (/** @effects log */ g: () => void) => { call(g); };": "calls `g`",
    "/** @effects log */ const f = (/** @effects mutates(item) */ g: (item: Item) => void) => { g(items[0]!); };": "calls `g`",
    "const pure = (/** @pure */ f: () => void) => { f(); }; const again = (/** @effects log */ f: () => void) => { pure(f); };": "`log`",
  });
});

describe("how the list is written", () => {
  passes(
    `/**\n * Loads it.\n *\n * @param item The item.\n * @effects log, random\n * @returns Nothing.\n */\nconst f = (item: Item) => { log(); Math.random(); };`,
    `/**\n * @effects log,\n *   random,\n *   throws\n * More about this.\n */\nconst f = () => { log(); Math.random(); fail(); };`,
    `/** @internal @effects log */ const f = () => log();`,
    `/** Use this with @effects. */ const f = () => log();`,
    `/** @effect/platform is a package. */ const f = () => log();`,
    `/** @effects   log ,random */ const f = () => { log(); Math.random(); };`,
  );
  fails({
    "/** @effects */ const f = () => 1;": "`@effects` needs at least one effect, as in `@effects network, throws`. For a function without any, use `@pure`.",
    "/**\n * @effects\n * @returns Nothing.\n */\nconst f = () => 1;": "needs at least one effect",
    "/** @effects log random */ const f = () => log();": "`log random` is not an effect. Put a comma between two effects",
    "/** @effects log - says hi */ const f = () => log();": "is not an effect",
    "/** @effects log, */ const f = () => log();": "a comma too many",
    "/** @effects log,, random */ const f = () => log();": "a comma too many",
    "/** @effects mutates */ const f = (item: Item) => rename(item);": "`mutates` has to name one parameter, as in `mutates(items)`",
    "/** @effects escapes() */ const f = (item: Item) => rename(item);": "`escapes()` has to name one parameter",
    "/** @effects mutates(a, b) */ const f = (a: Item, b: Item) => {};": "has to name one parameter",
    "/** @effects mutates(other) */ const f = (item: Item) => rename(item);": "There is no parameter `other` here.",
    "/** @effects mutates(item.tags) */ const f = (item: Item) => rename(item);": "There is no parameter `item.tags` here.",
    "/** @effects mutates(1) */ const f = (item: Item) => rename(item);": "There is no parameter `1` here.",
    "/** @effects escapes(this) , mutates(-1) */ const f = (item: Item) => rename(item);": "There is no parameter `-1` here.",
    "/** @effects lgo */ const f = () => log();": "There is no effect `lgo`. Did you mean `log`?",
    "/** @effects Log */ const f = () => log();": "Did you mean `log`?",
    "/** @effects whatever */ const f = () => log();": "There is no effect `whatever`. These exist:",
    "/** @effects log @pure */ const f = () => log();": "`@pure` has to go before `@effects`, or on a line of its own.",
    "/** @effects @pure */ const f = () => log();": "`@pure` has to go before `@effects`",
    "/** @effects log\n * @effects random */ const f = () => log();": "Put all effects after one `@effects`",
    "/** @effect log */ const f = () => log();": "There is no tag `@effect`. Did you mean `@effects`?",
    "// @effects log\nconst f = () => log();": "does nothing here",
    "/** @effects log */ const n = 1;": "does nothing here",
    "const f = (/** @effects log */ n: number) => n;": "does nothing here",
    "const f = (/** @effects lgo */ g: () => void) => { g(); };": "There is no effect `lgo`",
    "const f = (/** @effects mutates(item) */ g: (other: Item) => void) => { g({ ...items[0]! }); };": "There is no parameter `item` here.",
  });
  test("a list with a mistake never allows more", () => {
    // The mistake is in another place than the call.
    expect(check(`const run = (/** @effects log random */ f: () => void) => { f(); }; run(log);`)).toHaveLength(2);
    expect(check(`const pure = (/** @pure */ f: () => void) => { f(); }; const again = (/** @effects lgo random */ f: () => void) => { pure(f); };`)).toHaveLength(2);
  });
});

/** Harder to follow. It does not matter what the error is. */
describe("attempts to get past the list", () => {
  test.each([
    // Something is kept outside.
    `/** @effects disk */ const f = (item: Item) => { setTimeout(() => { save(item); }); };`,
    `/** @effects disk, timer */ const f = (item: Item) => { setTimeout(() => { save(item); }); };`,
    `/** @effects disk */ const f = (item: Item) => { save.call(null, item); };`,
    `/** @effects disk */ const f = (item: Item) => { save.apply(null, [item]); };`,
    `/** @effects disk */ const f = (item: Item) => { save.bind(null, item)(); };`,
    `/** @effects disk */ const f = (item: Item) => { Reflect.apply(save, null, [item]); };`,
    `/** @effects disk */ const f = (item: Item) => { const o = { save }; o.save(item); };`,
    `/** @effects disk */ const f = (item: Item) => { const o = { set item(item: Item) { save(item); } }; o.item = item; };`,
    `/** @effects disk */ const f = (item: Item) => { const o = { get item() { return item; } }; save(o); };`,
    `/** @effects disk */ const f = (item: Item) => { const o = Object.create(null, { item: { value: item } }); save(o); };`,
    `/** @effects disk */ const f = (item: Item) => { const o = {}; Object.defineProperty(o, "item", { value: item }); save(o); };`,
    `/** @effects disk */ const f = (item: Item) => { const o = {}; Reflect.set(o, "item", item); save(o); };`,
    `/** @effects disk */ const f = (item: Item) => { const o = Object.freeze({ item }); save(o); };`,
    `/** @effects disk */ const f = (item: Item) => { const m = new Map([["a", item]]); save(m); };`,
    `/** @effects disk */ const f = (item: Item) => { const m = new Map<string, Item>(); m.set("a", item); save(m.get("a")!); };`,
    `/** @effects disk */ const f = (item: Item) => { const m = new WeakSet(); m.add(item); save(m); };`,
    `/** @effects disk */ const f = (item: Item) => { save([] .concat(item as never)); };`,
    `/** @effects disk */ const f = (item: Item) => { save(Object.entries(item)); };`,
    `/** @effects disk */ const f = (item: Item) => { save(Array.of(item)); };`,
    `/** @effects disk */ const f = (item: Item) => { save(Array.from([item])); };`,
    `/** @effects disk */ const f = (item: Item) => { save([1].map(() => item)); };`,
    `/** @effects disk */ const f = (item: Item) => { save([1].reduce((all) => [...all, item], [] as Item[])); };`,
    `/** @effects disk */ const f = (item: Item) => { function* all() { yield item; } for (const one of all()) save(one); };`,
    `/** @effects disk */ const f = (item: Item) => { function* all() { yield item; } save(all()); };`,
    `/** @effects disk */ const f = (item: Item) => { const all: Item[] = []; [all[0]] = [item]; save(all); };`,
    `/** @effects disk */ const f = (item: Item) => { const all: Item[] = []; for (all[0] of [item]) save(all); };`,
    `/** @effects disk */ const f = (item: Item) => { const { a = item } = {} as { a?: Item }; save(a); };`,
    `/** @effects disk */ const f = (item: Item) => { const g = (a: Item = item) => { save(a); }; g(); };`,
    `/** @effects disk */ const f = (item: Item) => { class A { static item = item; } save(A); };`,
    `/** @effects disk */ const f = (item: Item) => { class A { constructor() { save(item); } } new A(); };`,
    `/** @effects disk */ const f = (item: Item) => { const tag = (_: TemplateStringsArray, x: Item) => { save(x); }; tag\`${"${item}"}\`; };`,
    `/** @effects disk */ const f = (item: Item) => { const error = new Error("a", { cause: item }); save(error); };`,
    `/** @effects disk */ const f = (item: Item) => Promise.resolve(item).then((x) => { save(x); });`,
    `/** @effects disk */ const f = (item: Item) => Promise.resolve(item).then(save);`,
    `/** @effects disk */ const f = (item: Item) => { let last: object = {}; const keep = () => { save(last); }; last = item; keep(); };`,
    `/** @effects disk */ const f = (item: Item) => { const box = { inner: {} as { item?: Item } }; const { inner } = box; inner.item = item; save(box); };`,
    `/** @effects disk */ const f = (item: Item) => { const box = { inner: {} as { item?: Item } }; save(box); box.inner.item = item; };`,
    `/** @effects disk */ const f = (item: Item) => { const box: Item[] = []; save(box); box.push(item); };`,
    `const last: { item?: Item } = {}; /** @effects disk */ const f = (item: Item) => { last.item = item; save({}); };`,
    `let last: Item; /** @effects disk */ const f = (item: Item) => { last = item; save({}); };`,
    `let last: Item; /** @effects disk */ const f = (item: Item) => { [last] = [item]; save({}); };`,
    // Kept in an argument that may change.
    `/** @effects mutates(a) */ const f = (a: Item[], b: Item) => { a.splice(0, 0, b); };`,
    `/** @effects mutates(a) */ const f = (a: Item[], b: Item) => { a.fill(b); };`,
    `/** @effects mutates(a) */ const f = (a: Item, b: Item) => { Reflect.set(a, "next", b); };`,
    `/** @effects mutates(a) */ const f = (a: Item, b: Item) => { Object.defineProperty(a, "next", { value: b }); };`,
    `/** @effects mutates(a) */ const f = (a: Item, b: Item) => { Object.setPrototypeOf(a, b); };`,
    `/** @effects mutates(a) */ const f = (a: Item[], b: Item) => { const same = a; same.push(b); };`,
    `/** @effects mutates(a) */ const f = (a: Item[], b: Item) => { [1].forEach(() => { a.push(b); }); };`,
    `/** @effects mutates(a) */ const f = (a: Item[], b: Item) => { [b].forEach((x) => { a.push(x); }); };`,
    `/** @effects mutates(a) */ const f = (a: { all: Item[] }, b: Item) => { a.all.push(b); };`,
    `/** @effects mutates(a) */ const f = (a: Item[], b: Item) => { a.push({ ...b, next: b }); };`,
    `/** @effects mutates(a) */ const f = (a: (() => Item)[], b: Item) => { a.push(() => b); };`,
    `/** @effects mutates(a) */ const f = (a: Item, b: Item) => { a.next ??= b; };`,
    `/** @effects mutates(a) */ const f = (a: Item, b: Item) => { a.next = a.next ?? b; };`,
    `/** @effects mutates(a) */ const f = (a: Item, b: Item) => { a.tags = b.tags; };`,
    `/** @effects mutates(a) */ const f = (a: Item, { next }: Item) => { a.next = next; };`,
    `class A { /** @effects mutates(list) */ add(list: A[]) { list.push(this); } }`,
    `class A { all = new Set<Item>(); /** @effects mutates(this) */ add(item: Item) { this.all.add(item); } }`,
    `class A { static all: Item[] = []; /** @effects mutates(this) */ static add(item: Item) { this.all.push(item); } }`,
    `class A { #last?: Item; /** @effects mutates(this) */ add(item: Item) { this.#last = item; } get() { return this.#last; } }`,
    `class B { list: Item[] = []; put(item: Item) { this.list.push(item); } } class A extends B { /** @effects mutates(this) */ add(item: Item) { super.put(item); } }`,
    // The change of another argument, or of something outside.
    `/** @effects mutates(a) */ const f = (a: Item, b: Item) => { Object.assign(a, b, {}); Object.assign(b, a); };`,
    `/** @effects mutates(a) */ const f = (a: Item, b: Item) => { const { tags } = b; tags.push("a"); };`,
    `/** @effects mutates(a) */ const f = (a: Item[], b: Item) => { a.push(b); a[a.length - 1]!.price = 1; };`,
    `/** @effects mutates(a), escapes(b) */ const f = (a: Item[], b: Item) => { a.push(b); a[a.length - 1]!.price = 1; };`,
    `/** @effects mutates(a), escapes(b) */ const f = (a: Item, b: Item) => { a.next = b; a.next.tags.push("a"); };`,
    `/** @effects mutates(a), escapes(b) */ const f = (a: { all: Item[] }, b: Item[]) => { a.all = b; a.all.pop(); };`,
    `/** @effects mutates(a) */ const f = (a: Item, b: Item) => { const g = (x: Item, y: Item) => { y.price = x.price; }; g(a, b); };`,
    `/** @effects mutates(a) */ const f = (a: Item, b: Item) => { const g = (x: Item, y: Item) => { x.price = y.price; }; g(b, a); };`,
    `const g = (x: Item, y: Item): void => { if (flag) g(y, x); else x.price = 1; }; /** @effects mutates(a) */ const f = (a: Item, b: Item) => { g(a, b); };`,
    `class A { list: Item[] = []; /** @effects mutates(this), escapes(item) */ add(item: Item) { this.list.push(item); this.list[0]!.price = 1; } }`,
    `class A { list: Item[] = []; /** @effects mutates(this), escapes(list) */ add(list: Item[]) { this.list = list; this.list.pop(); } }`,
    `class A { list: Item[] = []; /** @effects mutates(this) */ add() { Object.assign(this, { list: shared }); this.list.pop(); } }`,
    `class A { list: Item[] = []; /** @effects mutates(this) */ add() { (this as any)["li" + "st"] = shared; this.list.pop(); } }`,
    `class A { list: Item[] = []; use() { this.list = shared; } /** @effects mutates(this) */ add() { this.use(); this.list.pop(); } }`,
    `class A { list: Item[] = []; /** @effects mutates(this) */ add() { const same = this; same.list = shared; this.list.pop(); } }`,
    // An effect that is hard to see.
    `/** @effects log */ const f = (key: "log" | "random") => { const o = { log, random: () => Math.random() }; o[key](); };`,
    `/** @effects log */ const f = () => { const { random } = Math; random(); };`,
    `/** @effects log */ const f = () => { eval("1"); };`,
    `/** @effects log */ const f = () => { new Function("return 1")(); };`,
    `/** @effects log */ const f = () => { [3, 1].sort(() => Math.random()); };`,
    `/** @effects log */ const f = () => { JSON.stringify({ toJSON: () => Math.random() }); };`,
    `/** @effects log */ const f = () => { for (const n of { *[Symbol.iterator]() { yield Math.random(); } }) void n; };`,
    `/** @effects log */ const f = () => { class A { n = Math.random(); } return new A(); };`,
    `/** @effects log */ const f = () => import("keeper");`,
    `/** @effects log */ const f = (a: any) => a.run();`,
    `/** @effects log */ const f = (a: any) => { a.b = 1; };`,
    `/** @effects log */ const f = (o: { run: () => void }) => { o.run(); };`,
  ])("%s", (code) => expect(check(code)).not.toEqual([]));
});
