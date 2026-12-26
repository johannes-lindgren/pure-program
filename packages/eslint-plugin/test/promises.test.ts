/** A promise can be rejected, which is something else than a function that throws right away. */
import { relative } from "node:path";
import { RuleTester } from "@typescript-eslint/rule-tester";
import { afterAll, describe, expect, it, test } from "vitest";
import { browser } from "@pure-program/presets";
import plugin from "../src/index.js";
import { fullFunctions } from "./full.js";
import { reasonsFor } from "./required.js";

RuleTester.afterAll = afterAll;
RuleTester.describe = describe;
RuleTester.it = it;

const setup = `
declare const flag: boolean;
const load = async (): Promise<number> => { throw new Error("no"); };
const fine = async (): Promise<number> => 1;
const fail = (): number => { throw 1; };
const log = (...all: unknown[]): void => {};
const keep: Promise<number>[] = [];
const outer = load();
const outerFine = fine();
class Box { p = fine(); get q(): Promise<number> { return fine(); } }
class Bad { get r(): Promise<number> { return load(); } get bad(): number { throw 1; } }
declare const bad: Bad;
const waits = async (p: Promise<number>) => { try { return await p; } catch { return 0; } };
const catches = (p: Promise<number>) => p.catch(() => 0);
const passesOn = (p: Promise<number>) => waits(p);
const waitsLate = async (p: Promise<number>) => { await fine(); try { return await p; } catch { return 0; } };
const waitsMaybe = async (p: Promise<number>) => { if (flag) return 1; try { return await p; } catch { return 0; } };
const ignores = (p: Promise<number>) => 1;
const waitsBare = async (p: Promise<number>) => await p;
const waitsTwice = async (p: Promise<number>) => { try { await p; } catch {} return p; };
const waitsAll = async (...ps: Promise<number>[]) => { try { return await Promise.all(ps); } catch { return []; } };
const waitsDefault = async (p: Promise<number>, n = fail()) => { try { return await p; } catch { return 0; } };
const safe = async (/** @pure */ p: Promise<number>) => await p;
`;

/** What `@effects` says without `throws` about these functions. */
const check = (name: string, { pure = [], throws = [] }: { pure?: string[]; throws?: string[] }): void => {
  describe(name, () => {
    const isReported = (code: string): boolean => reasonsFor(`${setup} const mustNotThrow = (/** @effects sideEffect, log, readsMutable */ f: Function) => 1; mustNotThrow(${code});`).length > 0;
    test.each(pure)("fine: %s", (code) => expect(isReported(code)).toBe(false));
    test.each(throws)("throws: %s", (code) => expect(isReported(code)).toBe(true));
  });
};

check("a promise that comes from elsewhere", {
  pure: [
    `async (p: Promise<number>) => { try { return await p; } catch { return 1; } }`,
    `(p: Promise<number>) => p.catch(() => 1)`,
    `(p: Promise<number>) => p.then((n) => n, () => 1)`,
    `(p: Promise<number>) => Promise.allSettled([p])`,
    `(ps: Promise<number>[]) => Promise.allSettled(ps)`,
    `(p: Promise<number>) => p`,
    `(p: Promise<number>) => [p]`,
    `(p: Promise<number>) => ({ p })`,
    `(p: Promise<number>) => { log(p); }`,
    `async (n: number) => await n`,
    `async <T>(value: T) => await value`,
    `async (n: number | string) => { return n; }`,
    `async (/** @pure */ p: Promise<number>) => await p`,
    `async (/** @effects sideEffect, log, readsMutable */ p: Promise<number>) => await p`,
    `(/** @effects network */ p: Promise<number>) => p.then((n) => n + 1)`,
    `async (/** @pure */ p: Promise<number>) => { const q = p; return await q; }`,
    `async () => await new Box().q`,
    `async (p: Promise<number>) => { try { return await Promise.all([p, p]); } catch { return 1; } }`,
    `async (p: Promise<number> | undefined) => { try { return await p; } catch { return 1; } }`,
    `async (ps: AsyncIterable<number>) => { try { for await (const n of ps) { n; } } catch {} }`,
  ],
  throws: [
    `async (p: Promise<number>) => await p`,
    `async (p: Promise<number>) => p`,
    `async (p: Promise<number>) => { return p; }`,
    `async (p: Promise<number>) => { return flag ? p : 1; }`,
    `async (p: Promise<number>) => (p)`,
    `(p: Promise<number>) => p.then((n) => n + 1)`,
    `(p: Promise<number>) => p.finally(() => 1)`,
    `(p: Promise<number>) => { p.then((n) => n); }`,
    `(p: Promise<number>) => p.catch()`,
    `(p: Promise<number>) => Promise.all([p])`,
    `(p: Promise<number>) => Promise.race([1, p])`,
    `(ps: Promise<number>[]) => Promise.all(ps)`,
    `(ps: Promise<number>[]) => Promise.any(ps)`,
    `(p: Promise<number>) => Promise.resolve(p)`,
    `async (p?: Promise<number>) => await p`,
    `async (p: Promise<number> | number) => await p`,
    `async (p: PromiseLike<number>) => await p`,
    `async (o: { p: Promise<number> }) => await o.p`,
    `async (o: { p: Promise<number> }) => await o["p"]`,
    `async ({ p }: { p: Promise<number> }) => await p`,
    `async (o: { p: Promise<number> }) => { const { p } = o; await p; }`,
    `async (ps: Promise<number>[]) => await ps[0]`,
    `async (ps: Promise<number>[]) => { for (const p of ps) await p; }`,
    `async (ps: AsyncIterable<number>) => { for await (const n of ps) { n; } }`,
    `async (ps: Promise<number>[]) => { for await (const n of ps) { n; } }`,
    `async () => await outer`,
    `async () => await keep[0]`,
    `async () => await new Box().p`,
    `async () => await bad.r`,
    `async (p: Promise<number>) => { let q = fine(); q = p; return await q; }`,
    `async (/** @pure */ p: Promise<number>, q: Promise<number>) => { p = q; return await p; }`,
    `async (p: Promise<number>) => { const q = p; return await q; }`,
    `async (/** @effects throws */ p: Promise<number>) => await p`,
    `async (p: Promise<number>) => { try { return p; } catch { return 1; } }`,
    `(p: Promise<number>) => { try { return p.then((n) => n); } catch { return 1; } }`,
  ],
});

check("a promise in a variable", {
  pure: [
    `async () => { const p = load(); try { return await p; } catch { return 1; } }`,
    `async () => { try { const p = load(); return await p; } catch { return 1; } }`,
    `() => { const p = load(); return p.catch(() => 1); }`,
    `() => { const p = load(); const q = p.then((n) => n); return q.catch(() => 1); }`,
    `async () => { const a = load(); const b = load(); try { return await Promise.all([a, b]); } catch { return []; } }`,
    `async () => { const a = load(), b = load(); try { return await Promise.all([a, b]); } catch { return []; } }`,
    `async () => { const a = load(); const b = load(); return await Promise.allSettled([a, b]); }`,
    `async () => { const p = load(); const n = 1; try { return (await p) + n; } catch { return n; } }`,
    `async () => { const p = load(); { try { return await p; } catch { return 1; } } }`,
    `async () => { const p = load(); try { await p; } catch {} try { await p; } catch {} }`,
    `async () => { const p = fine(); return await p; }`,
    `async () => { const p = fine(); await fine(); return await p; }`,
  ],
  throws: [
    `async () => { const p = load(); return await p; }`,
    `async () => { const p = load(); }`,
    `async () => { const p = load(); return p; }`,
    `() => { const p = load(); return p; }`,
    `async () => { const p = load(); await fine(); try { return await p; } catch { return 1; } }`,
    `async () => { const a = load(); const b = load(); try { await a; await b; } catch {} }`,
    `async () => { const p = load(); if (flag) return 1; try { return await p; } catch { return 1; } }`,
    `async () => { const p = load(); if (flag) { try { return await p; } catch {} } return 1; }`,
    `async () => { const p = load(); try { fail(); await p; } catch {} }`,
    `async () => { const p = load(); try { bad.bad; await p; } catch {} }`,
    `async () => { const p = load(); try { await p; } catch {} return p; }`,
    `async () => { const p = load(); try { await p; } catch { await p; } }`,
    `async () => { const p = load(); try { 1; } catch { await p; } }`,
    `async () => { const p = load(); try { 1; } finally { try { await p; } catch {} } }`,
    `async () => { let p = load(); try { return await p; } catch { return 1; } }`,
    `async () => { const p = load(); while (flag) { try { return await p; } catch { return 1; } } }`,
    `async () => { const p = load(); flag && await p.catch(() => 1); }`,
    `async () => { const p = load(); flag ? await p.catch(() => 1) : 1; }`,
    `async () => { const p = load(); const f = async () => { try { await p; } catch {} }; await fine(); await f(); }`,
    `async () => { const { p } = { p: load() }; try { return await p; } catch { return 1; } }`,
    `async () => { const p = load(); try { log(await fine(), await p); } catch {} }`,
    `async () => { const p = load(); try { log(fail(), await p); } catch {} }`,
    `async () => { const p = load(); throw 1; try { await p; } catch {} }`,
  ],
});

check("a promise that is passed to a function of the project", {
  pure: [
    `() => waits(load())`,
    `() => catches(load())`,
    `() => passesOn(load())`,
    `async () => { const p = load(); return await waits(p); }`,
    `() => ignores(fine())`,
    `() => waitsBare(load()).catch(() => 1)`,
    `(p: Promise<number>) => waits(p)`,
  ],
  throws: [
    `() => waitsLate(load())`,
    `() => waitsMaybe(load())`,
    `() => ignores(load())`,
    `() => waitsBare(load())`,
    `() => waitsBare(fine())`,
    `() => waitsTwice(load())`,
    `() => waitsAll(load())`,
    `() => waitsDefault(load())`,
    `() => waits(...[load()] as const)`,
  ],
});

describe("a parameter that needs a promise that is never rejected", () => {
  const isReported = (code: string): boolean => reasonsFor(`${setup} ${code}`).length > 0;
  test.each([
    `safe(fine());`,
    `safe(load().catch(() => 1));`,
    `safe(load().then((n) => n, () => 1));`,
    `safe(Promise.resolve(1));`,
    `safe(waits(load()));`,
    `safe(waits(outer));`,
    `safe(outerFine);`,
    `safe(new Promise<number>((resolve) => resolve(1)));`,
    `const p = load().catch(() => 1); safe(p);`,
    `const p = fine(); const q = p; safe(q);`,
    `const f = (/** @pure */ p: Promise<number>) => safe(p); f(fine());`,
    `const f = (/** @effects sideEffect, log, readsMutable */ p: Promise<number>) => safe(p.then((n) => n + 1)); f(fine());`,
    `const f = (p: Promise<number>) => safe(p.catch(() => 1)); f(load());`,
    `const f = (/** @pure */ g: () => Promise<number>) => safe(g()); f(fine);`,
    `const f = (/** @effects sideEffect, log, readsMutable */ g: () => Promise<number>) => safe(g()); f(fine);`,
    `const f = (g: () => Promise<number>) => safe(g().catch(() => 1)); f(load);`,
    `const f = async (/** @effects sideEffect, log, readsMutable */ p?: Promise<number>) => await p; f(); f(undefined); f(fine());`,
    `const f = async (/** @effects sideEffect, log, readsMutable */ p: Promise<number> | number) => await p; f(1); f(fine());`,
    `safe(flag ? fine() : load().catch(() => 1));`,
    `const f = async (/** @effects network */ p: Promise<number>) => await p; f(fine());`,
    `const f = async (/** @effects throws */ p: Promise<number>) => p; f(load());`,
    `const all = async (/** @pure */ ...ps: Promise<number>[]) => 1; all(fine(), fine());`,
  ])("fine: %s", (code) => expect(isReported(code)).toBe(false));
  test.each([
    `safe(load());`,
    `safe(load().then((n) => n));`,
    `safe(load().then((n) => n, () => { throw 1; }));`,
    `safe(fine().then(() => { throw 1; }));`,
    `safe(load().catch(() => load()));`,
    `safe(load().finally(() => 1));`,
    `safe(outer);`,
    `const p = load(); safe(p);`,
    `let p = fine(); p = load(); safe(p);`,
    `const p = load(); const q = p; safe(q);`,
    `const ps = [load()]; safe(Promise.all(ps).then(() => 1));`,
    `const a = fine(); const b = load(); safe(Promise.race([a, b]));`,
    `safe(new Box().p);`,
    `safe(keep[0]!);`,
    `safe(Promise.reject(1));`,
    `safe(new Promise<number>((resolve, reject) => reject(1)));`,
    `safe(flag ? fine() : load());`,
    `const f = (p: Promise<number>) => safe(p); f(load());`,
    `const f = (p: Promise<number>) => safe(p.then((n) => n)); f(load());`,
    `const f = (g: () => Promise<number>) => safe(g()); f(load);`,
    `const f = (g: () => Promise<number>) => safe((async () => await g())()); f(load);`,
    `const f = (g: () => number) => safe(fine().then(g)); f(fail);`,
    `const f = (g: () => number) => safe(fine().then(() => g())); f(fail);`,
    `declare const x: any; safe(x);`,
    `declare const x: any; safe(x.load());`,
    `declare const g: () => Promise<number>; safe(g());`,
    `safe(...([load()] as const));`,
    `const all = async (/** @pure */ ...ps: Promise<number>[]) => 1; all(fine(), load());`,
    `const f = async (/** @effects network */ p: Promise<number>) => await p; f(load());`,
    `class Reader { read(/** @effects sideEffect, log, readsMutable */ p: Promise<number>) { return p; } } new Reader().read(load());`,
    `class Reader { constructor(/** @effects sideEffect, log, readsMutable */ p: Promise<number>) {} } new Reader(load());`,
  ])("reported: %s", (code) => expect(isReported(code)).toBe(true));

  test("says why", () => {
    expect(reasonsFor(`${setup} safe(load());`)[0]).toMatch(/calls `load`, which throws/);
    expect(reasonsFor(`${setup} need(async (p: Promise<number>) => await p);`)[0]).toMatch(/uses `p`, a promise that can be rejected/);
  });
  test("once, also with two tags", () => expect(reasonsFor(`${setup} const f = (/** @effects log\n * @pure */ p: Promise<number>) => 1; f(load());`)).toHaveLength(1));
});

const languageOptions = { parserOptions: { project: "./tsconfig.cases.json", tsconfigRootDir: import.meta.dirname } };
const imports = `declare const flag: boolean; import { run, memo } from "library"; const load = async (): Promise<number> => { throw 1; }; const fine = async (): Promise<number> => 1;\n`;
const settings = (functions: object) => ({ "pure-program": { effects: { platform: browser, packages: { library: { import: { effects: [] }, functions: fullFunctions(functions) } } } } });
const never = settings({ run: { effects: [], params: { 0: { runs: "later", promise: { effects: [] } } } } });
const returning = (callback: object) => settings({ run: { effects: [], params: { 0: { runs: "now", ...callback } } } });
const any = settings({ run: { effects: [], params: { 0: { runs: "later", promise: { effects: ["throws"] } } } } });

new RuleTester({ languageOptions, settings: { "pure-program": { effects: { platform: browser } } } }).run("allowed-effects for promises", plugin.rules["allowed-effects"], {
  valid: [
    { name: "never rejected", code: `${imports}run(fine());`, settings: never },
    { name: "caught", code: `${imports}run(load().catch(() => 1));`, settings: never },
    { name: "may be rejected", code: `${imports}run(load());`, settings: any },
    { name: "something else", code: `${imports}run(1);`, settings: never },
    { name: "a callback that may only reject", code: `${imports}run(() => load());`, settings: returning({ effects: [], returns: { promise: { effects: ["throws"] } } }) },
    { name: "a callback that may only throw", code: `${imports}run(() => { if (flag) throw 1; return fine(); });`, settings: returning({ effects: ["throws"], returns: { promise: { effects: [] } } }) },
    { name: "anything else in a callback", code: `${imports}run(() => { console.log(1); return fine(); });`, settings: returning({ returns: { promise: { effects: [] } } }) },
  ],
  invalid: [
    { name: "a callback that throws", code: `${imports}run(() => { if (flag) throw 1; return load(); });`, settings: returning({ effects: [], returns: { promise: { effects: ["throws"] } } }), errors: [{ messageId: "impure" }] },
    { name: "a callback that rejects", code: `${imports}run(async () => { await load(); });`, settings: returning({ effects: ["throws"], returns: { promise: { effects: [] } } }), errors: [{ messageId: "impure" }] },
    { name: "only the promise of a callback", code: `${imports}run(load);`, settings: returning({ returns: { promise: { effects: [] } } }), errors: [{ messageId: "impure" }] },
    { name: "a promise in an object", code: `${imports}run({ p: load() });`, settings: settings({ run: { effects: [], params: { 0: { runs: "later", inside: { p: { runs: "later", promise: { effects: [] } } } } } } }), errors: [{ messageId: "impure" }] },
    { name: "rejected", code: `${imports}const p = load(); run(p);`, settings: never, errors: [{ messageId: "impure", data: { callee: "run", needed: "a promise that is never rejected", reason: `calls \`p\` → \`load\`, which throws \`1\` (${relative("/", import.meta.dirname).replaceAll("\\", "/")}/file.ts:1)` } }] },
  ],
} as never);

describe("what a library returns", () => {
  const reasons = (entry: object, code: string): string[] => reasonsFor(`import { remote } from "library"; need(${code});`, { effects: { packages: { library: { import: { effects: [] }, functions: { remote: entry } } } } } as never);
  const rejects = { effects: [], returns: { promise: { effects: ["throws"] } } };
  const throws = { effects: ["throws"], returns: { promise: { effects: [] } } };
  const both = { effects: ["throws"] };
  const neither = { effects: [] };
  const [bare, tried, caught] = [`() => remote()`, `() => { try { return remote(); } catch { return 1; } }`, `() => remote().catch(() => 1)`];
  test.each([
    ["rejects", rejects, [false, false, true]],
    ["throws", throws, [false, true, false]],
    ["both", both, [false, false, false]],
    ["neither", neither, [true, true, true]],
  ] as const)("%s", (_, entry, expected) => expect([bare, tried, caught].map((code) => reasons(entry, code).length === 0)).toEqual(expected));
});
