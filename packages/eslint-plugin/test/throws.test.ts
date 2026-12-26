/** An error that can leave a function makes it impure, since its type does not tell. */
import { describedIn } from "../../checker/test/described.js";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { afterAll, describe, expect, test } from "vitest";
import { reasonsFor } from "./required.js";

const packages = join(import.meta.dirname, "node_modules");
afterAll(() => rmSync(packages, { recursive: true, force: true }));

/** Writes packages that these tests can import. */
const write = (files: Record<string, string>): void => {
  for (const [path, code] of Object.entries(files)) {
    const file = join(packages, path);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, code);
    writeFileSync(join(dirname(file), "index.d.ts"), "export declare const f: (value: object) => unknown;");
    writeFileSync(join(dirname(file), "package.json"), JSON.stringify({ name: dirname(path), type: "module", main: "index.js", types: "index.d.ts" }));
  }
};

const setup = `
type Shape = { kind: "circle"; radius: number } | { kind: "square"; side: number };
declare const shape: Shape;
declare const text: string;
declare const count: number;
declare const flag: boolean;
declare const anything: any;
const fail = (): number => { throw new Error("no"); };
const failLater = async (): Promise<number> => { throw new Error("no"); };
const never = (value: never): never => { throw new Error(String(value)); };
const run = <T>(f: () => T): T => f();
const attempt = <T>(f: () => T): T | undefined => { try { return f(); } catch { return undefined; } };
class Broken { constructor() { throw new Error("no"); } }
class Box { get size(): number { throw new Error("no"); } }
`;

const check = (name: string, cases: { pure?: string[]; throws?: string[] }): void => {
  describe(name, () => {
    if (cases.pure) test.each(cases.pure)("pure: %s", (code) => expect(reasonsFor(`${setup}need(${code});`)).toEqual([]));
    // An error that is caught in a way that cannot be followed may be reported in other words.
    if (cases.throws) test.each(cases.throws)("throws: %s", (code) => expect(reasonsFor(`${setup}need(${code});`)).not.toEqual([]));
  });
};

check("throw", {
  pure: [
    `() => { try { throw new Error("no"); } catch { return 1; } }`,
    `() => { try { if (flag) throw 1; } catch (error) { return String(error); } return 2; }`,
    `() => () => { throw new Error("later"); }`,
    `() => { try { try { throw 1; } finally { Math.max(1); } } catch { return 1; } }`,
    `() => { try { throw 1; } catch { try { throw 2; } catch { return 1; } } }`,
  ],
  throws: [
    `() => { throw new Error("no"); }`,
    `() => { if (flag) throw 1; return 2; }`,
    `() => { try { throw 1; } finally { Math.max(1); } }`,
    `() => { try { throw 1; } catch (error) { throw error; } }`,
    `() => { try { Math.max(1); } catch { throw 1; } finally { throw 2; } }`,
    `() => { try { throw 1; } catch { return 1; } finally { throw 2; } }`,
    `() => { try { Math.max(1); } catch { return 1; } throw 2; }`,
    `() => { try { throw 1; } catch { if (flag) throw 2; } }`,
    `() => { for (const n of [1, 2]) { if (n > 1) throw n; } }`,
    `() => { switch (text) { case "a": return 1; default: throw 1; } }`,
    `() => (() => { throw 1; })()`,
  ],
});

check("functions that throw", {
  pure: [
    `() => { try { return fail(); } catch { return 1; } }`,
    `() => attempt(() => { try { return fail(); } catch { return 1; } })`,
    `() => { try { return [1].map(fail); } catch { return []; } }`,
    `() => { try { return new Broken(); } catch { return undefined; } }`,
  ],
  throws: [
    `() => fail()`,
    `fail`,
    `() => [1].map(() => fail())`,
    `() => [1].map(fail)`,
    `() => run(fail)`,
    `() => run(() => run(fail))`,
    `() => new Broken()`,
    `() => new Box().size`,
    `() => { try { fail(); } catch {} return fail(); }`,
    `() => { fail(); try { return fail(); } catch { return 1; } }`,
    `() => { try { return () => fail(); } catch { return 1; } finally { fail(); } }`,
    `() => ({ get a() { return fail(); } })`,
  ],
});

check("a circle of functions", {
  pure: [`() => { const a = (n: number): number => { try { return n > 9 ? fail() : b(n + 1); } catch { return 1; } }; const b = (n: number): number => a(n); return b(1); }`],
  throws: [`() => { const a = (n: number): number => n > 9 ? fail() : b(n + 1); const b = (n: number): number => a(n); return b(1); }`],
});

check("promises", {
  pure: [
    `async () => { try { return await failLater(); } catch { return 1; } }`,
    `() => failLater().catch(() => 1)`,
    `() => Promise.allSettled([1])`,
    `async () => 1`,
  ],
  throws: [
    `async () => { throw 1; }`,
    `failLater`,
    `() => failLater()`,
    `async () => await failLater()`,
    // Nothing waits for it inside the block.
    `async () => { try { return failLater(); } catch { return 1; } }`,
    `() => failLater().catch(undefined)`,
    `() => failLater().catch(() => { throw 1; })`,
    `() => failLater().then(() => 1)`,
    `() => failLater().finally(() => 1)`,
    `() => failLater().catch(() => 1).then(() => { throw 1; })`,
    `() => Promise.reject(1)`,
    `() => new Promise(() => { throw 1; })`,
  ],
});

check("code that cannot run", {
  pure: [
    `() => { switch (shape.kind) { case "circle": return 1; case "square": return 2; default: return never(shape); } }`,
    `() => { switch (shape.kind) { case "circle": return 1; case "square": return 2; default: { const rest: never = shape; throw new Error(rest); } } }`,
    `() => { if (shape.kind === "circle") return 1; if (shape.kind === "square") return 2; return never(shape); }`,
  ],
  throws: [
    `() => { switch (shape.kind) { case "circle": return 1; default: return never(shape as never); } }`,
    `() => never(anything)`,
    `() => never(null!)`,
    `(value?: never) => { throw new Error(value); }`,
    `() => { const value = text as never; return never(value); }`,
    `() => { switch (shape.kind) { case "circle": return 1; default: throw new Error("other"); } }`,
  ],
});

check("standard functions", {
  pure: [
    `() => JSON.parse("[1]")`,
    `() => { try { return JSON.parse(text); } catch { return undefined; } }`,
    `() => JSON.stringify({ a: 1, b: [text, count], c: { d: null } })`,
    `() => JSON.stringify(text)`,
    `() => new RegExp("^a+$", "g")`,
    `() => count.toFixed(2)`,
    `() => count.toString(16)`,
    `() => "ab".repeat(3)`,
    `() => [1].reduce((a, b) => a + b, 0)`,
    `() => new Array(3)`,
    `() => new Array<number>([1].length)`,
    `() => new Intl.NumberFormat("en", { style: "percent" }).format(1)`,
    `() => count.toLocaleString("de-DE")`,
    `() => count.toLocaleString()`,
    `() => new Date(0).toLocaleDateString("en", { dateStyle: "short" })`,
    `() => text.localeCompare(text)`,
    `() => text.localeCompare(text, "sv", { numeric: true })`,
    `() => [text].toSorted((a, b) => a.localeCompare(b))`,
    `() => text.toLocaleUpperCase("sv")`,
    `() => Intl.getCanonicalLocales("en")`,
    `() => new Intl.Collator("sv").compare(text, text)`,
    `() => decodeURIComponent("a%20b")`,
    `() => 4n / 2n`,
    `() => count / 0`,
    `() => BigInt(3)`,
    `() => text.normalize("NFC")`,
    `() => text.replaceAll("a", "b")`,
    `() => { const digits = 2; return count.toFixed(digits); }`,
  ],
  throws: [
    `() => JSON.parse(text)`,
    `() => JSON.parse("{")`,
    `() => [text].map((part) => JSON.parse(part))`,
    `() => [text].map(JSON.parse)`,
    `() => JSON.stringify(anything)`,
    `() => JSON.stringify({ a: 1n })`,
    `() => { interface Tree { next?: Tree } const tree: Tree = {}; return JSON.stringify(tree); }`,
    `() => new RegExp(text)`,
    `() => new RegExp("(")`,
    `() => count.toFixed(count)`,
    `() => count.toFixed(101)`,
    `() => count.toString(1)`,
    `() => text.repeat(count)`,
    `() => text.repeat(-1)`,
    `() => [count].reduce((a, b) => a + b)`,
    `() => new Array(count)`,
    `() => new Array(-1)`,
    `() => new Intl.NumberFormat(text)`,
    `() => new Intl.NumberFormat("not a locale")`,
    `() => new Intl.NumberFormat("en", { style: "currency" })`,
    `() => new Date(0).toLocaleDateString(text)`,
    `() => text.localeCompare(text, text)`,
    `() => text.localeCompare(text, "not a locale")`,
    `() => text.localeCompare(text, "sv", { sensitivity: "none" as "base" })`,
    `() => text.toLocaleUpperCase(text)`,
    `() => Intl.getCanonicalLocales(text)`,
    `() => decodeURIComponent(text)`,
    `() => 4n / BigInt(count | 0)`,
    `() => { let a = 4n; a /= 0n; return a; }`,
    `() => 2n ** -1n`,
    `() => BigInt(count)`,
    `() => new Date(count).toISOString()`,
    `() => structuredClone(anything)`,
    `() => { let digits = 2; digits = count; return count.toFixed(digits); }`,
  ],
});

test("knows what an internal function of a library gets, without types", () => {
  // `JSON.stringify` can only throw for some kinds of values.
  const quote = `const quote = (text) => JSON.stringify(text);`;
  write({
    "text/index.js": `${quote} export const f = (o) => Object.keys(o).map((key) => quote(key));`,
    "any/index.js": `${quote} export const f = (o) => quote(o);`,
    "shared/index.js": `${quote} export { quote }; export const f = (o) => Object.keys(o).map((key) => quote(key));`,
    "changed/index.js": `const quote = (text, o) => { text = o; return JSON.stringify(text); }; export const f = (o) => quote("a", o);`,
  });
  const reasons = (name: string) => reasonsFor(`import { f } from "${name}"; need(() => f({}));`, { effects: { packages: describedIn(import.meta.dirname, [name]) } });
  expect(reasons("text")).toEqual([]);
  for (const name of ["any", "shared", "changed"]) expect(reasons(name), name).toEqual([expect.stringContaining("which can throw")]);
});

test("says what can throw", () => {
  expect(reasonsFor(`need(() => { throw new Error("no"); });`)).toEqual(['This function must be `@pure`, but it throws `new Error("no")` (file.ts:3).']);
  expect(reasonsFor(`declare const text: string; const read = () => JSON.parse(text);\nneed(() => read());`)).toEqual([
    "This function must be `@pure`, but it calls `read` → `JSON.parse`, which can throw (file.ts:3).",
  ]);
});
