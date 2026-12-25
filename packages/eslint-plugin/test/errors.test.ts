/** Attempts to get a function that can throw past the checker: errors that `try` around a call does not catch. */
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, describe, expect, test } from "vitest";
import { reasonsFor } from "./required.js";

const packages = join(import.meta.dirname, "node_modules");
const library = "loses-errors";
afterAll(() => rmSync(join(packages, library), { recursive: true, force: true }));

const setup = `
declare const text: string; declare const flag: boolean;
const fail = (): number => { throw new Error("no"); };
const failLater = async (): Promise<number> => { throw new Error("no"); };
const fine = async (): Promise<number> => 1;
const run = <T>(f: () => T): T => f();
class LazyBox { get size(): Promise<number> { return failLater(); } }
class Broken { constructor() { throw 1; } }
class Later { p = failLater(); }
const make = () => ({ p: failLater() });
const makeList = () => [failLater()];
const hide = (): unknown => failLater();
const hideAny = (): any => failLater();
const lose = (): void => { void failLater(); };
const later = (f: () => void): void => { void Promise.resolve().then(f); };
const laterAsync = (f: () => void): void => { void (async () => { await 1; f(); })(); };
const keep = (f: () => number) => ({ run: f });
const wrap = (f: () => number) => () => f();
function* gen(): Generator<number> { yield 1; throw 1; }
async function* agen(): AsyncGenerator<number> { yield 1; throw 1; }
const thenable = { then(ok: (n: number) => void) { throw 1; } };
const box = { p: failLater };
const attempt = <T>(f: () => T): T | undefined => { try { return f(); } catch { return undefined; } };
const attemptLater = async <T>(f: () => Promise<T>): Promise<T | undefined> => { try { return await f(); } catch { return undefined; } };
const load = failLater; const show = (n: number) => n;
const attemptAll = (fs: (() => number)[]) => { try { return fs.map((f) => f()); } catch { return []; } };
const attemptDefer = (f: () => void) => { try { [1].forEach(() => { void Promise.resolve().then(f); }); } catch {} };
const attemptReturn = (f: () => number) => { try { return f; } catch { return () => 1; } };
const attemptTwice = (f: () => number) => { try { f(); } catch {} return f(); };
const attemptOnce = (f: () => number, on: boolean) => { if (on) return f(); try { return f(); } catch { return 1; } };
const attemptObj = ({ f }: { f: () => number }) => { try { return f(); } catch { return 1; } };
const attemptObj2 = (o: { f: () => number }) => { try { return o.f(); } catch { return 1; } };
const attemptNoAwait = async (f: () => Promise<number>) => { try { return f(); } catch { return 1; } };
const attemptVia = (f: () => number) => attempt(f);
const attemptViaBad = (f: () => number) => { attempt(f); return run(f); };
const attemptAlias = (f: () => number) => { const g = f; try { g(); } catch {} return g(); };
const attemptArgs = function (f: () => number): number { try { f(); } catch {} return arguments[0](); };
const attemptAssign = (f: () => number) => { let g = () => 1; try { g = f; } catch {} return g(); };
const attemptFinally = (f: () => number) => { try { return 1; } catch { return 1; } finally { f(); } };
const attemptCatch = (f: () => number) => { try { return 1; } catch { return f(); } };
const attemptDefault = (f: () => number, x = f()) => { try { return x; } catch { return 1; } };
const attemptRec = (f: () => number, n: number): number => { if (n > 3) return attemptRec(f, n - 1); try { return f(); } catch { return 1; } };
const attemptRecBad = (f: () => number, n: number): number => { if (n > 3) { try { return attemptRecBad(f, n - 1); } catch { return 1; } } return f(); };
const attemptPromise = (f: () => Promise<number>) => f().catch(() => 1);
const attemptPromiseBad = (f: () => Promise<number>) => { f().catch(() => 1); return f(); };
const attemptOpt = (f?: () => number) => { try { return f ? f() : 1; } catch { return 1; } };
const wrapLater = (f: () => number) => async () => f();
const wrapLose = (f: () => number) => () => { void Promise.resolve().then(f); };
class Runner { constructor(private f: () => number) {} go() { return this.f(); } }
class Eager { x: number; constructor(f: () => number) { try { this.x = f(); } catch { this.x = 1; } } }
class Field { x = fail(); }
class Field2 { x = fail(); constructor() { flag; } }
class Res { [Symbol.dispose]() { throw 1; } }
class Tag { static [Symbol.hasInstance]() { throw 1; } }
const it = { [Symbol.iterator]() { return { next() { return { done: true, value: 1 }; }, return() { throw 1; } }; } };
`;

const check = (name: string, cases: { pure?: string[]; throws?: string[] }): void => {
  describe(name, () => {
    test.each(cases.pure ?? [])("pure: %s", (code) => expect(reasonsFor(`${setup}need(${code});`)).toEqual([]));
    // An error in code that cannot be followed is reported in other words.
    test.each(cases.throws ?? [])("throws: %s", (code) => expect(reasonsFor(`${setup}need(${code});`)).not.toEqual([]));
  });
};

check("try, catch and finally", {
  pure: [
    `() => { try { return [3, 1].sort(() => { throw 1; }); } catch { return 1; } }`,
    `() => { const inner = () => fail(); const outer = () => inner(); try { return outer(); } catch { return 1; } }`,
    `() => { try { fail(); } catch { return 1; } finally { flag; } }`,
    `() => { try { try { fail(); } catch (e) { throw e; } } catch { return 1; } }`,
    `() => { try { try { flag; } finally { fail(); } } catch { return 1; } }`,
    `() => fine().then(() => 1)`,
    `() => fine()`,
    `() => { try { return (() => ({ a: fail() }))().a; } catch { return 1; } }`,
    `() => { try { return JSON.parse(text) as unknown; } catch { return 1; } }`,
  ],
  throws: [
    `() => fine().then(() => { throw 1; }, () => 0)`,
    `() => fine().then(show, () => { throw 1; })`,
    `() => { try { return 1; } finally { fail(); } }`,
    `() => { try { fail(); } finally { flag; } }`,
    `() => { try { fail(); } catch { fail(); } }`,
    `() => { try { fail(); } catch { return 1; } finally { fail(); } }`,
    `() => { try { try { fail(); } catch (e) { throw e; } } finally { flag; } }`,
    `() => { try { try { fail(); } finally { flag; } } catch { throw 1; } }`,
    `() => { let k = () => 1; try { k = () => { throw 1; }; } catch {} return k(); }`,
    `() => { try { return () => fail(); } catch { return () => 1; } finally { fail(); } }`,
    `() => fine().then(fail)`,
    `() => fine().finally(fail)`,
    `() => ({} instanceof Tag)`,
    `() => { label: try { break label; } finally { fail(); } }`,
    `() => { try { fail(); } catch { try { flag; } finally { fail(); } } }`,
    `(a = fail()) => { try { return a; } catch { return 1; } }`,
    `({ a = fail() }: { a?: number }) => { try { return a; } catch { return 1; } }`,
    `() => ({ [fail()]: 1 })`,
    `() => { switch (1) { case fail(): return 1; } }`,
    "() => `${{ toString() { throw 1; } }}`",
    `() => { const o = { valueOf() { throw 1; } }; return +(o as any); }`,
    `() => fail.call(null)`,
    `() => fail.apply(null, [])`,
    `() => fail.bind(null)()`,
    `() => { const f = fail.bind(null); try { f(); } catch {} return f(); }`,
    `() => Reflect.apply(fail, null, [])`,
    `() => [3, 1].sort(() => { throw 1; })`,
    `() => "a".replace(/a/, () => { throw 1; })`,
    `() => JSON.parse("[1]", () => { throw 1; })`,
    `() => JSON.stringify({ toJSON() { throw 1; } })`,
    `() => { try { queueMicrotask(() => { throw 1; }); } catch { return 1; } }`,
    `() => { const f = flag ? fail : () => 1; return f(); }`,
    `() => { const o = { a: { b: fail } }; return o.a.b(); }`,
    `() => { const o = { a: fail }; return o["a"]?.(); }`,
    `() => box.p()`,
    `() => { const e = () => { throw 1; }; try { flag; } catch { e(); } e(); }`,
  ],
});

check("promises", {
  pure: [
    `() => load().then(show).catch(() => null)`,
    `() => load().then(show, () => 0)`,
    `() => load().catch(() => null).then(() => 1)`,
    `() => load().then(() => { throw 1; }).catch(() => 1)`,
    `() => load().then(() => { throw 1; }, () => 0).catch(() => 1)`,
    `() => load().catch((e) => { throw e; }).catch(() => 1)`,
    `() => load().finally(() => { throw 1; }).catch(() => 1)`,
    `() => load().then(() => load()).catch(() => 1)`,
    `() => new Promise<number>((ok, no) => no(1)).catch(() => 1)`,
    `() => new Promise<number>((ok, no) => ok(1))`,
    `() => new Promise<number>((ok, no) => { throw 1; }).catch(() => 1)`,
    `async () => { const inner = async () => await failLater(); const outer = () => inner(); try { return await outer(); } catch { return 1; } }`,
    `async () => { const inner = () => failLater().then(show); try { return await inner(); } catch { return 1; } }`,
    `() => { const inner = () => failLater(); return inner().catch(() => 1); }`,
    `async () => { try { return await Promise.all([failLater(), failLater()]); } catch { return 1; } }`,
    `async () => { try { return await Promise.all([1].map(() => failLater())); } catch { return 1; } }`,
    `async () => { try { return await Promise.all([1].map(async () => { throw 1; })); } catch { return 1; } }`,
    `async () => { try { for await (const n of agen()) { n; } } catch { return 1; } }`,
    `async () => { try { await new Promise((ok, no) => no(1)); } catch { return 1; } }`,
    `() => new Promise((ok) => ok(1))`,
    `() => failLater().then(() => 1, () => 1)`,
    `() => failLater().then(() => 1).catch(() => 1)`,
    `async () => await fine()`,
    `async () => (await Promise.all([fine(), fine()])).length`,
    `() => failLater().finally(() => 1).catch(() => 1)`,
    `() => Promise.allSettled([failLater()])`,
    `() => Promise.allSettled([1].map(() => failLater()))`,
    `async () => { try { await failLater(); } catch { return 1; } }`,
    `async () => { try { const [a, b] = await Promise.all([failLater(), fine()]); return a + b; } catch { return 1; } }`,
    `async () => { try { return await failLater().then((n) => n + 1); } catch { return 1; } }`,
    `async () => { try { return (await failLater()) + 1; } catch { return 1; } }`,
    `async () => { try { return await (flag ? failLater() : fine()); } catch { return 1; } }`,
    `async () => { try { return await (flag && failLater()); } catch { return 1; } }`,
  ],
  throws: [
    `() => load().then(show)`,
    `() => load().catch(() => null).then(() => { throw 1; })`,
    `() => load().catch((e) => { throw e; })`,
    `() => load().finally(() => 1)`,
    `() => load().then(() => { throw 1; }, () => 0)`,
    `() => fine().then(show, () => failLater())`,
    `() => load().then(show, () => 0).then(fail)`,
    `() => load().then((n) => load().then(show)).then(show)`,
    `() => { load().catch(() => 1); load(); }`,
    `() => load().catch(() => 1).finally(() => { throw 1; })`,
    `async () => { load().then(show); }`,
    `async () => { try { load().then(show); await fine(); } catch { return 1; } }`,
    `async () => { const p = load(); await fine(); try { return await p; } catch { return 1; } }`,
    `() => { try { return [1].map(async () => { throw 1; }); } catch { return []; } }`,
    `async () => { try { return await Promise.all([1].filter(async () => { throw 1; })); } catch { return 1; } }`,
    `() => { let make = () => 1 as unknown; try { class A { x = fail(); } make = () => new A(); } catch {} return make(); }`,
    `() => { try { return [1].map(fail).map(() => failLater()); } catch { return 1; } }`,
    `() => new Promise(function (ok) { arguments[1](1); })`,
    `() => new Promise((...both) => { both[1](1); })`,
    `() => { const start = (ok: (n: number) => void, no: (n: number) => void) => { no(1); }; return new Promise(start); }`,
    `() => { const d = Promise.withResolvers<number>(); d.reject(1); return d.promise; }`,
    `async () => { try { lose(); await fine(); } catch { return 1; } }`,
    `async () => { const inner = async () => { void failLater(); }; try { await inner(); } catch { return 1; } }`,
    `async () => { const inner = async () => { [1].forEach(async () => { throw 1; }); }; try { await inner(); } catch { return 1; } }`,
    `() => { const inner = () => lose(); const outer = () => inner(); try { outer(); } catch { return 1; } }`,
    `() => { const inner = (n: number): void => { if (n) inner(n - 1); void failLater(); }; try { inner(2); } catch { return 1; } }`,
    `() => { try { return fail.call(null) + 1; } catch { lose(); } }`,
    `() => { try { return new LazyBox().size; } catch { return 1; } }`,
    `() => { try { const { size } = new LazyBox(); return size; } catch { return 1; } }`,
    `() => { try { return new Later(); } catch { return 1; } }`,
    `() => { try { new Later(); } catch { return 1; } }`,
    `() => { try { return make(); } catch { return 1; } }`,
    `() => { try { return makeList(); } catch { return 1; } }`,
    `() => { try { return hide(); } catch { return 1; } }`,
    `() => { try { return hideAny(); } catch { return 1; } }`,
    `() => { try { lose(); } catch { return 1; } }`,
    `() => { try { void failLater(); } catch { return 1; } }`,
    `() => { try { failLater(); } catch { return 1; } }`,
    `async () => { try { return failLater(); } catch { return 1; } }`,
    `async () => { try { const p = failLater(); return p; } catch { return 1; } }`,
    `async () => { try { return [failLater()]; } catch { return 1; } }`,
    `async () => { try { return await [failLater()]; } catch { return 1; } }`,
    `async () => { try { return await Promise.all([1].map(() => failLater())); } catch { throw 1; } }`,
    `async () => { try { [1].map(async () => { throw 1; }); } catch { return 1; } }`,
    `async () => { try { [1].forEach(async () => { throw 1; }); } catch { return 1; } }`,
    `async () => { try { await fine().then(() => { void failLater(); }); } catch { return 1; } }`,
    `async () => { try { (async () => { throw 1; })(); } catch { return 1; } }`,
    `() => failLater().catch(() => failLater())`,
    `() => failLater().catch(async () => { throw 1; })`,
    `() => failLater().catch(fail)`,
    `() => failLater().then(() => 1, () => { throw 1; })`,
    `() => failLater().then(undefined, undefined)`,
    `() => fine().finally(() => failLater())`,
    `() => failLater().catch(() => 1).finally(fail)`,
    `() => { const p = failLater(); p.catch(() => 1); return p; }`,
    `() => Promise.all([failLater()])`,
    `() => Promise.race([failLater(), fine()])`,
    `() => Promise.any([failLater()])`,
    `() => Promise.resolve(failLater())`,
    `() => new Promise((ok, no) => { no(1); })`,
    `() => new Promise((ok, no) => no(1))`,
    `() => new Promise((ok) => { ok(failLater()); })`,
    `() => new Promise((_, no) => { [1].forEach(() => no(1)); })`,
    `() => { const { promise, reject } = Promise.withResolvers<number>(); reject(1); return promise; }`,
    `async function* () { yield failLater(); }`,
    `async () => { for await (const n of agen()) { n; } }`,
    `async () => { try { return agen(); } catch { return 1; } }`,
    `async () => { const all = []; for await (const n of [failLater()]) all.push(n); return all; }`,
    `async () => { try { for await (const n of agen()) { n; } } finally { flag; } }`,
    `async () => { try { return thenable; } catch { return 1; } }`,
    `async () => await thenable`,
    `() => Promise.resolve(thenable)`,
    `async (a = fail()) => { try { return a; } catch { return 1; } }`,
    `async function f() { await failLater().finally(() => 1); }`,
    `async () => { try { flag; } catch { await failLater(); } }`,
    `async () => { try { flag; } finally { await failLater(); } }`,
    `async () => { await Promise.all([failLater().catch(() => 1), failLater()]); }`,
    `async () => { const [a] = await Promise.allSettled([failLater()]); if (a.status === "rejected") throw a.reason; return a; }`,
    `() => { try { return [1].map(() => failLater()); } catch { return []; } }`,
    `() => { try { return [1].map(failLater); } catch { return []; } }`,
  ],
});

check("callbacks", {
  pure: [
    `() => attemptAll([() => 1])`,
    `() => attemptObj2({ f: () => fail() })`,
    `() => attemptObj2({ f: fail })`,
    `() => attemptObj({ f: fail })`,
    `() => attemptVia(fail)`,
    `() => attemptCatch(() => 1)`,
    `() => attemptRec(fail, 3)`,
    `() => attemptPromise(failLater)`,
    `() => attemptOpt(fail)`,
    `() => attempt(wrap(fail))`,
    `() => new Eager(fail)`,
    `() => { try { return new Eager(fail); } catch { return 1; } }`,
    `() => { try { return wrap(fail)(); } catch { return 1; } }`,
    `() => { try { return [1].map(wrap(fail)); } catch { return 1; } }`,
    `() => { try { return run(wrap(fail)); } catch { return 1; } }`,
    `() => { try { return run(run.bind(null, () => 1)); } catch { return 1; } }`,
    `async () => { try { return await wrapLater(fail)(); } catch { return 1; } }`,
    `() => attempt(fail)`,
    `() => attempt(() => fail())`,
    `() => attemptLater(failLater)`,
    `() => attemptLater(async () => { throw 1; })`,
    `async () => { try { return await run(failLater); } catch { return 1; } }`,
  ],
  throws: [
    `() => attemptDefer(fail)`,
    `() => attemptReturn(fail)()`,
    `() => attemptTwice(fail)`,
    `() => attemptOnce(fail, flag)`,
    `() => attemptNoAwait(failLater)`,
    `() => attemptViaBad(fail)`,
    `() => attemptAlias(fail)`,
    `() => attemptArgs(fail)`,
    `() => attemptAssign(fail)`,
    `() => attemptFinally(fail)`,
    `() => attemptFinally(() => { throw 1; })`,
    `() => attemptDefault(fail)`,
    `() => attemptRecBad(fail, 3)`,
    `() => attemptPromiseBad(failLater)`,
    `() => attempt(wrapLater(fail))`,
    `() => { try { return wrapLater(fail)(); } catch { return 1; } }`,
    `() => { try { return wrapLose(fail)(); } catch { return 1; } }`,
    `() => { try { return [1].map(wrapLater(fail)); } catch { return 1; } }`,
    `() => { try { return run(wrapLose(fail)); } catch { return 1; } }`,
    `() => { const r = new Runner(() => 1); return r.go(); }`,
    `() => { try { new Runner(fail); } catch {} return new Runner(fail).go(); }`,
    `() => { try { later(() => { throw 1; }); } catch { return 1; } }`,
    `() => { try { later(fail); } catch { return 1; } }`,
    `() => { try { laterAsync(() => { throw 1; }); } catch { return 1; } }`,
    `() => { let k = keep(() => 1); try { k = keep(() => { throw 1; }); } catch {} return k.run(); }`,
    `() => { let k = keep(() => 1); try { k = keep(fail); } catch {} return k.run(); }`,
    `() => { let k = () => 1; try { k = wrap(() => { throw 1; }); } catch {} return k(); }`,
    `async () => { try { run(async () => { throw 1; }); } catch { return 1; } }`,
    `async () => { try { return run(failLater); } catch { return 1; } }`,
    `async () => { try { await run(() => { void failLater(); }); } catch { return 1; } }`,
    `async () => { try { return attempt(failLater); } catch { return 1; } }`,
    `() => attempt(failLater)`,
    `() => attempt(async () => { throw 1; })`,
    `() => { const r = attempt(() => failLater()); return r; }`,
    `async () => { try { await attempt(() => { later(fail); }); } catch { return 1; } }`,
  ],
});

check("iterators", {
  pure: [
    `() => { try { return [...gen()]; } catch { return []; } }`,
    `() => { try { for (const n of gen()) { n; } } catch { return 1; } }`,
  ],
  throws: [
    `() => [...gen()]`,
    `() => { for (const n of gen()) { n; } }`,
    `() => { const g = gen(); try { g.next(); } catch {} return g.next(); }`,
    `() => { let g; try { g = gen(); } catch { return 1; } return [...g]; }`,
    `() => { try { return gen(); } catch { return 1; } }`,
    `() => { const g = gen(); return [...g]; }`,
    `() => gen().next()`,
    `() => gen().throw(1)`,
    `() => { function* own() { yield 1; } return own().throw(1); }`,
    `() => Array.from(gen())`,
    `() => { const [a, b] = gen(); return b; }`,
    `() => { try { return { a: gen() }; } catch { return 1; } }`,
    `function* () { yield 1; throw 1; }`,
    `function* () { yield* gen(); }`,
    `function* () { try { yield 1; } finally { throw 1; } }`,
    `() => { for (const n of it) { return n; } return 1; }`,
    `() => { const [a] = it; return a; }`,
  ],
});

check("classes and hidden calls", {
  pure: [
    `() => { try { return new Field2(); } catch { return 1; } }`,
    `() => { try { return new Field(); } catch { return 1; } }`,
    `() => { try { return new Broken(); } catch { return 1; } }`,
    `() => { try { class A { static { throw 1; } } } catch { return 1; } }`,
    `() => { try { class A { x = fail(); } new A(); return A; } catch { } }`,
  ],
  throws: [
    `() => new Field()`,
    `() => new Field2()`,
    `() => { using r = new Res(); return 1; }`,
    `() => { try { return 1; } catch { using r = new Res(); return 1; } }`,
    `() => { class A { static x = fail(); } return A; }`,
    `() => { try { class A { static { throw 1; } } } catch { throw 1; } }`,
    `() => { class A { x = fail(); } return new A(); }`,
    `() => { class A { constructor() { fail(); } } class B extends A {} return new B(); }`,
    `() => { class A { m() { return fail(); } } return new A().m(); }`,
    `() => { class A { m() { return fail(); } } let a = new A(); try { a = new A(); } catch {} return a.m(); }`,
    `() => { class A { [fail()] = 1; } return A; }`,
    `() => { try { return { get a() { return fail(); } }; } catch { return 1; } }`,
  ],
});

// These do not throw, but that is not found out.
check("errors that are caught in a way that is not followed", {
  throws: [
    `() => { try { return keep(fail).run(); } catch { return 1; } }`,
    `() => { try { fail(); } finally { return 1; } }`,
    `() => { try { throw 1; } finally { return 1; } }`,
    `async () => { const p = failLater(); try { return await p; } catch { return 1; } }`,
    `async () => { try { const p = failLater(); return await p; } catch { return 1; } }`,
    `() => { try { const g = gen(); return g.next().value; } catch { return 1; } }`,
    `() => { try { using r = new Res(); } catch { return 1; } }`,
    `() => { try { return ({ get v() { return fail(); } }).v; } catch { return 1; } }`,
  ],
});

// See "What it cannot promise" in the README. TypeScript should prevent most of these.
check("mistakes of which only running the code can tell", {
  pure: [
    `() => Object.defineProperty(Object.freeze({}), "a", { value: 1 })`,
    `() => { const frozen: any = Object.freeze({ a: 1 }); frozen.a = 2; return frozen; }`,
    `() => (null as any).a`,
    `() => { const a: string[] = []; return a[0]!.length; }`,
    `() => { const x = y; const y = 1; return x; }`,
    `() => Symbol() + ""`,
    `() => { const f = () => f(); return f(); }`,
  ],
});

// Whoever makes a promise that is rejected answers for it, as for a callback that throws.
check("promises that are passed to the function", {
  pure: [
    `async (p: Promise<number>) => await p`,
    `(p: Promise<number>) => p.then((n) => n + 1)`,
    `async (p: AsyncIterable<number>) => { for await (const n of p) { n; } }`,
    `(o: { a: Promise<number> }) => o.a.finally(() => 1)`,
  ],
});

test("a library that loses an error", () => {
  const folder = join(packages, library);
  mkdirSync(folder, { recursive: true });
  writeFileSync(join(folder, "package.json"), JSON.stringify({ name: library, type: "module", main: "index.js", types: "index.d.ts" }));
  writeFileSync(join(folder, "index.d.ts"), `
export declare const throws: () => void;
export declare const loses: () => void;
export declare const keeps: () => { p: Promise<number> };
export declare const rejects: () => Promise<number>;
export declare const generate: () => Generator<number>;`);
  writeFileSync(join(folder, "index.js"), `
const fail = async () => { throw 1; };
export const throws = () => { throw 1; };
export const loses = () => { fail(); };
export const keeps = () => ({ p: fail() });
export const rejects = () => fail();
export function* generate() { yield 1; throw 1; }`);
  const reasons = (code: string) => reasonsFor(`import { throws, loses, keeps, rejects, generate } from "${library}"; need(${code});`, { maxDependencyDepth: 1 });
  for (const code of ["() => { try { throws(); } catch {} }", "() => rejects().catch(() => 1)", "async () => { try { return await rejects(); } catch { return 1; } }"]) expect(reasons(code), code).toEqual([]);
  for (const name of ["loses", "keeps", "rejects", "generate"]) expect(reasons(`() => { try { return ${name}(); } catch { return 1; } }`), name).not.toEqual([]);
});
