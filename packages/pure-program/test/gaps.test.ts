/** What a person leaves out comes from what was generated, or from the code. If neither tells, the function could do anything. */
import { describe, expect, test } from "vitest";
import type { Effects, LibraryEffects, WrittenEffects } from "../src/index.js";
import { createRepo, library } from "./repo.js";

const repo = createRepo({
  "package.json": { name: "app", dependencies: { gaps: "1.0.0", dark: "1.0.0" } },
  "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, types: [] }, include: ["src"] },
  "src/own.ts": `const cache = new Map<string, unknown>();
    export const list: number[] = [];
    export const quiet = (text: string): string => { console.log(text); return text; };
    export const strict = (text: string): string => { console.log(text); if (!text) throw new Error("empty"); return text; };
    export const extend = (list: string[]): void => { console.log(list); list.push("a"); };
    export const memo = <T>(key: string, make: () => T): T => { if (!cache.has(key)) cache.set(key, make()); return cache.get(key) as T; };
    export const outer = (text: string): string => inner(text, 1);
    export const inner = (text: string, depth: number): string => (depth > 3 ? text : outer(text));`,
  ...library("gaps", "1.0.0", {
    "index.js": `
      export const log = (text) => { console.log(text); return text; };
      export const parse = (text) => { console.log(text); if (!text) throw new Error("empty"); return text; };
      export const fill = (list) => { console.log(list); list[0] = 1; };
      export const run = (f) => { console.log(1); return f(); };
      export const later = (f) => { console.log(1); return () => f(); };
      export const open = (f) => { console.log(1); f(() => { console.log(2); }, () => 1); };
      export const make = () => { console.log(1); return () => Math.random(); };`,
    "index.d.ts": `
      export declare const log: (text: string) => string;
      export declare const parse: (text: string) => string;
      export declare const fill: (list: number[]) => void;
      export declare const run: <T>(f: () => T) => T;
      export declare const later: (f: () => number) => () => number;
      export declare const open: (f: (first: () => void, second: () => number) => void) => void;
      export declare const make: () => () => number;`,
  }),
  // Nothing can be found out about these.
  ...library("dark", "1.0.0", {
    "index.js": `const all = globalThis.dark; export const { act, run, open, make, keep } = all;`,
    "index.d.ts": `
      export declare const act: (list: number[]) => void;
      export declare const run: <T>(f: () => T) => T;
      export declare const open: (f: (first: () => void) => void) => void;
      export declare const make: () => () => number;
      export declare const keep: (f: () => number) => () => number;`,
  }),
});
repo.generate("gaps", "dark");
const generated = `import effects from "./effects/index.js"; export default { effects };`;

const imports = `import { log, parse, fill, run, later, open, make } from "gaps"; import * as dark from "dark"; import * as own from "./own"; export { log, parse, fill, run, later, open, make, dark, own };\n`;
/** What is wrong with `f`, if it has to be pure. */
const lint = async (body: string, functions: Record<string, WrittenEffects>, { key = "gaps", isGenerated = true } = {}): Promise<string[]> => {
  repo.write({ "pure-program.config.ts": isGenerated ? generated : "export default {};", "src/main.ts": `${imports}/** @pure */ export const f = (text: string) => { ${body} };` });
  const effects: Effects = { gaps: { import: { effects: [] } } as LibraryEffects, dark: { import: { effects: [] } }, [key]: { import: { effects: [] }, functions } };
  return repo.lint("src/main.ts", { effects }, ".", { "pure-program/require-pure": "error" });
};

describe("from what was generated", () => {
  const PURE = { effects: [] } as const;
  test.each<[code: string, functions: Record<string, WrittenEffects>]>([
    [`log(text);`, { log: PURE }],
    [`log(text);`, { "*": PURE }],
    [`run(() => 1);`, { run: PURE }],
    [`later(() => Math.random());`, { later: PURE }],
    [`later(() => 1)();`, { later: PURE }],
    [`open((first, second) => { second(); });`, { open: PURE }],
    // Also deeper inside.
    [`open((first, second) => { first(); second(); });`, { open: { effects: [], params: { 0: { params: { 0: PURE } } } } }],
    [`make()();`, { make: { effects: [], returns: PURE } }],
    [`parse(text);`, { parse: { effects: [], throws: false } }],
    [`fill([]);`, { fill: PURE }],
  ])("accepts %s with %j", async (code, functions) => expect(await lint(code, functions)).toEqual([]), 60_000);

  test.each<[code: string, functions: Record<string, WrittenEffects>, message: string]>([
    [`log(text);`, {}, "`log`"],
    [`log(text);`, { log: { throws: false, mutates: [] } }, "log"],
    [`parse(text);`, { parse: PURE }, "throw"],
    [`fill(own.list);`, { fill: PURE }, "changes `own.list`"],
    [`run(() => Math.random());`, { run: PURE }, "Math.random"],
    [`later(() => Math.random())();`, { later: PURE }, "Math.random"],
    [`open((first) => { first(); });`, { open: PURE }, "first"],
    [`open((first) => { first(); });`, { open: { effects: [], params: { 0: { params: { 1: PURE } } } } }, "first"],
    [`make()();`, { make: PURE }, "make"],
  ])("rejects %s with %j", async (code, functions, message) => {
    const problems = await lint(code, functions);
    expect(problems.length).toBeGreaterThan(0);
    expect(problems.join("\n")).toContain(message);
  }, 60_000);

  test("not from what was generated for another version", async () => {
    const repo = createRepo({ "package.json": { name: "app", dependencies: { gaps: "1.0.0" } }, "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, types: [] }, include: ["src"] }, ...library("gaps", "1.0.0", { "index.js": `export const log = () => { console.log(1); };`, "index.d.ts": `export declare const log: () => void;` }) });
    repo.generate("gaps");
    repo.write({ "pure-program.config.ts": generated, "src/main.ts": `import { log } from "gaps"; log();` });
    const settings = { effects: { gaps: { import: { effects: [] }, functions: { log: { effects: [] } } } } };
    expect(await repo.lint("src/main.ts", settings)).toEqual([]);
    repo.write(library("gaps", "1.1.0", { "index.js": `export const log = () => { throw 1; };`, "index.d.ts": `export declare const log: () => void;` }));
    expect(await repo.lint("src/main.ts", settings)).toEqual([expect.stringContaining("that does not say `throws`, `mutates`: add that, or run `pure-program generate gaps`")]);
  }, 60_000);
});

describe("from the code of the project", () => {
  test("what the entry does not say", async () => {
    expect(await lint(`own.quiet(text);`, { quiet: { effects: [] } }, { key: "src/own.ts" })).toEqual([]);
    expect(await lint(`own.strict(text);`, { strict: { effects: [] } }, { key: "src/own.ts" })).toEqual([expect.stringContaining("throw")]);
    expect(await lint(`own.extend(["a"]);`, { extend: { effects: [] } }, { key: "src/own.ts" })).toEqual([]);
    expect(await lint(`own.memo(text, () => 1);`, { memo: { effects: [] } }, { key: "src/own.ts" })).toEqual([]);
    expect(await lint(`own.memo(text, () => Math.random());`, { memo: { effects: [] } }, { key: "src/own.ts" })).toEqual([expect.stringContaining("Math.random")]);
  }, 60_000);

  test("not for functions that call each other, since what one does is not known before the other", async () => {
    const lintOuter = (entry: WrittenEffects) => lint(`own.outer(text);`, { outer: { effects: [] }, inner: entry }, { key: "src/own.ts" });
    expect(await lintOuter({ effects: [] })).toEqual([expect.stringContaining("does not say `throws`, `mutates`")]);
    expect(await lintOuter({ effects: [], throws: false, mutates: [] })).toEqual([]);
  }, 60_000);
});

describe("if nothing tells, a function could do anything", () => {
  const FULL = { effects: [], throws: false, mutates: [] } as const;
  const inDark = (body: string, functions: Record<string, WrittenEffects>) => lint(body, functions, { key: "dark" });

  test.each<[missing: string, entry: WrittenEffects]>([
    ["`throws`, `mutates`", { effects: [] }],
    ["`mutates`", { effects: [], throws: false }],
    ["`throws`", { effects: [], mutates: [] }],
    ["`effects`", { throws: false, mutates: [] }],
    ["`effects`, `throws`, `mutates`", {}],
  ])("without %s", async (missing, act) => {
    expect(await inDark(`dark.act([]);`, { act })).toEqual([expect.stringContaining(`has an entry in \`effects\` of the config that does not say ${missing}: add that`)]);
    expect(await inDark(`dark.act([]);`, { "*": act })).toHaveLength(1);
  }, 60_000);

  test("with everything, it is known", async () => {
    expect(await inDark(`dark.act([]);`, { act: FULL })).toEqual([]);
  }, 60_000);

  test.each<[code: string, functions: Record<string, WrittenEffects>, isAccepted: boolean]>([
    // It calls what it gets, and what that returns.
    [`dark.run(() => Math.random());`, { run: FULL }, false],
    [`dark.run(() => () => Math.random());`, { run: FULL }, false],
    [`dark.run(() => () => () => Math.random());`, { run: FULL }, false],
    [`dark.run(() => () => () => 1);`, { run: FULL }, true],
    [`dark.run(() => () => Math.random());`, { run: { ...FULL, params: { 0: {} } } }, false],
    [`dark.run(() => () => Math.random());`, { run: { ...FULL, params: { 0: { returns: { runs: "later" } } } } }, true],
    [`dark.run(() => { const again = () => again; return again; });`, { run: FULL }, true],
    // What it passes to a callback.
    [`dark.open((first) => { first(); });`, { open: FULL }, false],
    [`dark.open((first) => { first(); });`, { open: { ...FULL, params: { 0: { params: { 0: { effects: [] } } } } } }, false],
    [`dark.open((first) => { first(); });`, { open: { ...FULL, params: { 0: { params: { 0: FULL } } } } }, true],
    // What it returns.
    [`dark.make()();`, { make: FULL }, false],
    [`dark.make()();`, { make: { ...FULL, returns: { effects: [] } } }, false],
    [`dark.make()();`, { make: { ...FULL, returns: { params: {} } } }, false],
    [`dark.make()();`, { make: { ...FULL, returns: FULL } }, true],
    // Without `keeps`, what it returns can call what it got.
    [`dark.keep(() => Math.random())();`, { keep: { ...FULL, params: { 0: { runs: "later" } }, returns: FULL } }, false],
    [`dark.keep(() => 1)();`, { keep: { ...FULL, params: { 0: { runs: "later" } }, returns: FULL } }, true],
    [`dark.keep(() => Math.random())();`, { keep: { ...FULL, params: { 0: { runs: "later" } }, returns: { ...FULL, keeps: [], keepsInside: [] } } }, true],
  ])("%s with %j", async (code, functions, isAccepted) => {
    const problems = await inDark(code, functions);
    expect(problems.length === 0, problems.join("\n")).toBe(isAccepted);
  }, 60_000);

  test.each([
    ["@noThrow", { effects: [], mutates: [] }],
    ["@noMutation", { effects: [], throws: false }],
    ["@noEffect", { throws: false, mutates: [] }],
  ])("for %s", async (tag, act) => {
    const lintTagged = async (code: string, entry: WrittenEffects) => {
      repo.write({ "src/main.ts": `import { act } from "dark"; ${code}` });
      return repo.lint("src/main.ts", { effects: { dark: { import: { effects: [] }, functions: { act: entry } } } }, ".", { "pure-program/require-pure": "error" });
    };
    for (const code of [`/** ${tag} */ export const f = (list: number[]) => { act(list); };`, `const use = (/** ${tag} */ f: (list: number[]) => void) => { f([]); }; use(act);`]) {
      expect(await lintTagged(code, act)).toHaveLength(1);
      expect(await lintTagged(code, FULL)).toEqual([]);
      expect(await lintTagged(code, { ...FULL, throws: tag === "@noThrow", mutates: tag === "@noMutation" ? [0] : [], effects: tag === "@noEffect" ? ["log"] : [] })).toHaveLength(1);
    }
  }, 60_000);

  test("in a file that was made", async () => {
    const old = repo.read("effects/gaps.ts");
    const change = (entry: string) => repo.write({ "effects/gaps.ts": old.replace(/^ {4}log: .*$/m, `    log: ${entry},`) });
    change(`{ effects: [], reviewed: "*" }`);
    expect(await lint(`log(text);`, {})).toEqual([expect.stringContaining("does not say `throws`, `mutates`")]);
    // What is found is written next to it.
    repo.run(["generate", "gaps"]);
    expect(repo.read("effects/gaps.ts")).toMatch(/log: \{ effects: \[\], reviewed: "\*", generated: \{ effects: \["log"\]/);
    expect(await lint(`log(text);`, {})).toEqual([]);
    repo.write({ "effects/gaps.ts": old });
  }, 60_000);
});
