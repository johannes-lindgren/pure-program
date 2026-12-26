/** What a person writes about a library has to fit its types. */
import { expect, test } from "vitest";
import type { LibraryEffects, WrittenEffects } from "../src/index.js";
import { createRepo, library } from "./repo.js";
import { escapes, mutates, param } from "../src/index.js";

const PURE = { effects: [] } as const;

const repo = createRepo({
  "package.json": { name: "app", dependencies: { shapes: "1.0.0" } },
  "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, esModuleInterop: true, types: [] }, include: ["src"] },
  "src/own.ts": `export const run = (f: () => void): void => { f(); }; const inner = (): void => {}; export class Box { get(): number { inner(); return 1; } }`,
  "src/types.d.ts": `declare module "ambient" { export const act: () => void; }`,
  ...library("shapes", "1.0.0", {
    "index.js": "",
    "index.d.ts": `
      export declare const act: (text: string) => void;
      export declare const run: (f: () => void) => void;
      export declare const open: (f: (api: { release: () => void; name: string }, count: number) => void, ...others: (() => void)[]) => void;
      export declare const load: (options: { done?: () => void; retries: number } | undefined) => Promise<{ stop: () => void }>;
      export declare const show: (user?: Promise<string>) => void;
      export declare const each: <T>(items: readonly T[], f: (item: T) => void) => void;
      export declare const pass: <T>(value: T) => T;
      export declare function mixed(text: string): string;
      export declare function mixed(text: string, f: () => void): void;
      export declare const loose: any;
      export declare const wrap: (value: any) => any;
      export declare const produce: (f: () => (() => void)) => () => () => void;
      export declare const size: number;
      export declare const dates: { add(n: number): Date; parts: { day: (d: Date) => number } };
      export declare class Box { constructor(f: () => void); get(): number; static of(n: number): Box }
      interface Later { cancel(): void }
      export declare const wait: () => Later;
      export type Dispatch<A> = (value: A) => void;`,
  }),
  ...library("whole", "1.0.0", { "index.js": "", "index.d.ts": `declare function whole(): whole.Item; declare namespace whole { interface Item { add(): Item } const one: () => void; } export = whole;` }),
  ...library("record", "1.0.0", { "index.js": "", "index.d.ts": `declare const record: { one: () => number }; export = record;` }),
  "node_modules/untyped/package.json": { name: "untyped", version: "1.0.0", main: "index.js" },
  "node_modules/untyped/index.js": "exports.act = () => {};",
});

/** What goes wrong with these entries. */
const mistakeIn = async (functions: Record<string, WrittenEffects>, key = "shapes", others: Partial<LibraryEffects> = {}): Promise<string | undefined> => {
  repo.write({ "src/main.ts": `import * as shapes from "shapes"; import whole from "whole"; import record from "record"; import * as own from "./own"; import * as ambient from "ambient"; // @ts-ignore\nimport * as untyped from "untyped";\nexport { shapes, whole, record, own, ambient, untyped };` });
  try {
    await repo.lint("src/main.ts", { effects: { packages: { [key]: { import: { effects: [] }, functions, ...others } } } });
    return undefined;
  } catch (error) {
    return (error as Error).message.split("\n")[0]!;
  }
};

const now = (params: WrittenEffects["params"]): WrittenEffects => ({ ...PURE, ...(params && { params }) });

test.each<[Record<string, WrittenEffects>, string?]>([
  [{ act: PURE, run: now({ 0: { runs: "now" } }), "*": PURE }],
  [{ open: now({ 0: { runs: "now", params: { 0: { inside: { release: PURE } }, 1: "primitive" } }, 3: { runs: "now" }, "*": { runs: "later" } }) }],
  [{ load: { ...PURE, params: { 0: { runs: "later", inside: { done: { runs: "later" }, "*": { runs: "later" } } } }, returns: { inside: { stop: PURE } } } }],
  [{ load: now({ 0: { runs: "later" } }) }],
  [{ load: { ...PURE, returns: { promise: { effects: ["throws"] } } }, show: now({ 0: { promise: { effects: [] } } }), pass: now({ 0: { promise: { effects: [] } } }) }],
  [{ each: now({ 0: { runs: "later" }, 1: { runs: "now", params: { 0: PURE } } }) }],
  [{ pass: { ...PURE, params: { 0: { runs: "now", params: { 4: PURE } } }, returns: { param: 0 } } }],
  [{ mixed: now({ 1: { runs: "now" } }) }],
  [{ loose: now({ 7: { runs: "now" } }), "loose.some.thing": PURE, wrap: { ...now({ 0: { params: { 0: PURE } } }), returns: { inside: { a: PURE } } } }],
  [{ produce: { ...PURE, params: { 0: { runs: "now", returns: { runs: "now" } } }, returns: { ...PURE, returns: PURE } } }],
  [{ run: now({ 0: { runs: "now", returns: { runs: "later" } } }) }],
  [{ "dates.add": PURE, "dates.parts.day": PURE, Box: now({ 0: { runs: "later" } }), "Box.get": PURE, "Box.of": PURE, "Later.cancel": PURE }],
  [{ Dispatch: now({ 0: { runs: "later" } }) }],
  [{ default: PURE, one: PURE, "Item.add": PURE, "default.one": PURE }, "whole"],
  [{ one: PURE, "default.one": PURE }, "record"],
  [{ act: PURE }, "ambient"],
  [{ run: PURE, inner: PURE, "Box.get": PURE }, "src/own.ts"],
  // There is nothing to compare with.
  [{ act: PURE, gone: PURE }, "untyped"],
  [{ act: PURE }, "not-imported"],
  // Not every library has all of these.
  [{ act: PURE, gone: PURE }, "sha*"],
  [{ gone: { ...PURE, optional: true } }],
])("accepts %j", async (functions, key) => expect(await mistakeIn(functions, key)).toBe(undefined), 60_000);

test.each<[Record<string, WrittenEffects>, message: string, key?: string]>([
  [{ gone: PURE }, "The entry for `gone` in `effects` of the config does not fit the types of `shapes`: does not exist"],
  [{ "dates.gone": PURE }, "`dates.gone` in"],
  [{ "Box.gone": PURE }, "does not exist"],
  [{ "Gone.get": PURE }, "does not exist"],
  [{ size: PURE }, "it is not a function"],
  [{ dates: PURE }, "it is not a function"],
  [{ act: now({ 0: { runs: "now" } }) }, "`params.0` is not a function, and has none inside"],
  [{ run: now({ 1: { runs: "now" } }) }, "`params.1` does not exist, since the function has no parameter at that position"],
  [{ run: now({ 0: { runs: "now", params: { 0: PURE } } }) }, "`params.0.params.0` does not exist, since the callback has no parameter at that position"],
  [{ open: now({ 0: { runs: "now", params: { 0: PURE } } }) }, "`params.0.params.0` is not a function"],
  [{ open: now({ 0: { runs: "now", params: { 1: PURE } } }) }, "`params.0.params.1` is not a function"],
  [{ open: now({ 0: { runs: "now", params: { 0: { inside: { close: PURE } } } } }) }, "`params.0.params.0.inside.close` does not exist"],
  [{ open: now({ 0: { runs: "now", params: { 0: { inside: { name: PURE } } } } }) }, "`params.0.params.0.inside.name` is not a function"],
  [{ open: now({ 0: { runs: "now", params: { 0: { inside: { release: now({ 0: { runs: "now" } }) } } } } }) }, "`params.0.params.0.inside.release.params.0` does not exist"],
  [{ load: now({ 0: { runs: "now", params: { 0: PURE } } }) }, "`params.0` is not a function"],
  [{ load: now({ 0: { runs: "later", inside: { finished: { runs: "later" } } } }) }, "`params.0.inside.finished` does not exist"],
  [{ load: now({ 0: { runs: "later", inside: { retries: { runs: "later" } } } }) }, "`params.0.inside.retries` is not a function, and has none inside"],
  [{ load: { ...PURE, returns: { inside: { start: PURE } } } }, "`returns.inside.start` does not exist"],
  [{ load: { ...PURE, returns: PURE } }, "`returns` is not a function"],
  [{ run: now({ 0: { runs: "now", returns: { runs: "now" } } }) }, "`params.0.returns` is not a function"],
  [{ produce: { ...PURE, returns: { ...PURE, returns: { ...PURE, returns: PURE } } } }, "`returns.returns.returns` is not a function"],
  [{ act: { effects: [mutates(param(1))] } }, "has no parameter at position 1"],
  [{ act: { effects: ["log", escapes(param(1))] } }, "has no parameter at position 1"],
  [{ act: { ...PURE, returns: { param: 2 } } }, "`returns.param` is about a parameter that does not exist"],
  [{ Dispatch: now({ 1: { runs: "later" } }) }, "`params.1` does not exist"],
  [{ two: PURE }, "does not exist", "whole"],
  [{ "Item.gone": PURE }, "does not exist", "whole"],
  [{ gone: PURE }, "does not exist", "ambient"],
  [{ gone: PURE }, "src/own.ts", "src/own.ts"],
  [{ run: now({ 1: { runs: "now" } }) }, "`params.1` does not exist", "src/own.ts"],
])("rejects %j", async (functions, message, key) => expect(await mistakeIn(functions, key)).toContain(message), 60_000);

test("what was made is not compared, but what a person changed in it is", async () => {
  const made = { package: "shapes", version: "1.0.0", checker: "0.0.0", format: 13, productionOnly: true, platform: ["browser"], dependencies: {}, files: {} } as const;
  expect(await mistakeIn({ hidden: { effects: [] } }, "shapes", made)).toBe(undefined);
  expect(await mistakeIn({ hidden: { effects: [], reviewed: "*" } }, "shapes", made)).toContain("does not exist");
}, 60_000);

test("facts about a promise only fit a promise", async () => {
  expect(await mistakeIn({ act: { ...PURE, returns: { promise: { effects: [] } } } })).toContain("is about a promise, but the function does not return one");
  expect(await mistakeIn({ act: now({ 0: { promise: { effects: [] } } }) })).toContain("is about a promise, but the parameter does not take one");
  expect(await mistakeIn({ load: { ...PURE, returns: { promise: { effects: ["network"] } } } } as never)).toContain("For a promise, that is");
});
