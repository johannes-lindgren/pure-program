/** Which arguments `pure-program generate` finds that a function keeps, and what the linter then does with that. */
import { isAboutArgument, type LibraryEffects } from "@pure-program/analysis";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import { createRepo, library } from "./repo.js";
import { escapes, mutates, param, thisObject } from "../src/index.js";

/** Name, code, type, and the list of effects. */
const functions: [name: string, code: string, type: string, effects: unknown[]][] = [
  // Kept outside.
  ["remember", "(item) => { cache.set(1, item); }", "(item: object) => void", [escapes(param(0))]],
  ["assign", "(item) => { last = item; }", "(item: object) => void", [escapes(param(0))]],
  ["second", "(a, b) => { all.push({ b }); return a; }", "(a: object, b: object) => object", [escapes(param(1))]],
  ["both", "(a, b) => { all.push(a); last = { b }; }", "(a: object, b: object) => void", [escapes(param(0)), escapes(param(1))]],
  ["part", "(item) => { all.push(item.tags); }", "(item: { tags: string[] }) => void", [escapes(param(0))]],
  ["closure", "(item) => { all.push(() => item); }", "(item: object) => void", [escapes(param(0))]],
  ["through", "(item) => remember(item)", "(item: object) => void", [escapes(param(0))]],
  ["loop", "(items) => { for (const item of items) all.push(item); }", "(items: object[]) => void", [escapes(param(0))]],
  // Kept in another argument.
  ["add", "/** @type {(list: object[], item: object) => void} */ (list, item) => { list.push(item); }", "(list: object[], item: object) => void", [mutates(param(0)), escapes(param(1))]],
  ["set", "(target, item) => { target.item = item; }", "(target: { item: object }, item: object) => void", [mutates(param(0)), escapes(param(1))]],
  ["swap", "(a, b) => { a.other = b; b.other = a; }", "(a: { other: object }, b: { other: object }) => void", [mutates(param(0)), mutates(param(1)), escapes(param(0)), escapes(param(1))]],
  ["addTo", "(list, item) => { add(list, item); }", "(list: object[], item: object) => void", [mutates(param(0)), escapes(param(1))]],
  // Not kept.
  ["copy", "(item) => ({ ...item })", "(item: object) => object", []],
  ["same", "(item) => item", "(item: object) => object", []],
  ["wrap", "(item) => () => item", "(item: object) => () => object", []],
  ["own", "(item) => { const list = []; list.push(item); return list; }", "(item: object) => object[]", []],
  ["count", "(item) => { total += item.price; }", "(item: { price: number }) => void", []],
  ["name", "(item) => { all.push(String(item.name)); }", "(item: { name: string }) => void", []],
  // Only what it returns keeps it, when that is called.
  ["later", "(item) => () => { last = item; }", "(item: object) => () => void", []],
];

const repo = createRepo({
  "package.json": { name: "app", dependencies: { box: "1.0.0", keeper: "1.0.0" } },
  "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, types: [] }, include: ["src"] },
  "src/main.ts": "",
  ...library("keeper", "1.0.0", {
    "index.js": `const cache = new Map(); const all = []; let last; let total = 0; export const read = () => [cache, all, last, total];
      ${functions.map(([name, code]) => `export const ${name} = ${code};`).join("\n")}`,
    "index.d.ts": `export declare const read: () => unknown;
      ${functions.map(([name, , type]) => `export declare const ${name}: ${type};`).join("\n")}`,
  }),
  ...library("box", "1.0.0", { "index.js": `export class Box { constructor() { this.item = {}; } put(item) { this.item = item; } show() { return this.item; } join(target) { target.box = this; } }`, "index.d.ts": `export declare class Box { constructor(); put(item: object): void; show(): object; join(target: { box: object }): void }` }),
});

describe("generate", () => {
  repo.generate("keeper", "box");
  const { keeper, box } = repo.json("effects/index.json") as Record<"keeper" | "box", LibraryEffects>;
  const placesOf = (name: string, library = keeper): unknown[] => library.functions![name]!.effects!.filter(isAboutArgument);

  test.each(functions)("%s: %s", (name, _, __, effects) => {
    expect(placesOf(name)).toEqual(effects);
  });

  test("methods, and a constructor, which only makes a new object", () => {
    expect(placesOf("Box", box)).toEqual([]);
    expect(placesOf("Box.put", box)).toEqual([mutates(thisObject), escapes(param(0))]);
    expect(placesOf("Box.show", box)).toEqual([]);
    expect(placesOf("Box.join", box)).toEqual([mutates(param(0)), escapes(thisObject)]);
  });
});

test("keeping something in an own object is pure, and outside it is not", async () => {
  repo.write({
    "src/main.ts": `import { Box } from "box"; import { add, addTo, copy, remember, set } from "keeper";
const list: object[] = []; const item = { item: {} };
add(list, item); addTo(list, item); set(item, {}); new Box().put(list); copy(item);
remember(item);
add([], globalThis);
add((globalThis as unknown as { list: object[] }).list, item);`,
  });
  expect((await repo.lint("src/main.ts")).map((problem) => problem[0])).toEqual(["4", "6"]);
}, 60_000);

test("keeping something is an effect, also if the config gives it no name", async () => {
  repo.write({ "src/main.ts": `import { remember } from "keeper";\nremember({});` });
  const lint = (effects: unknown[]) => repo.lint("src/main.ts", { effects: { packages: { keeper: { import: { effects: [] }, functions: { remember: { effects } } } } } });
  expect(await lint([])).toEqual([]);
  expect(await lint([escapes(param(0))])).toEqual([expect.stringContaining("`remember`")]);
}, 60_000);

test("a change after something was kept is reported, whatever name the config gives to that", async () => {
  const lint = (code: string, effects: unknown[] = ["cache", escapes(param(0))]) => {
    repo.write({ "src/main.ts": `import { remember } from "keeper";\nexport const f = () => { ${code} };` });
    const rules = { "pure-program/allowed-effects": ["error", { selector: ":function", allow: ["cache"] }] } as never;
    return repo.lint("src/main.ts", { effects: { packages: { keeper: { import: { effects: [] }, functions: { remember: { effects } } } } } }, ".", rules);
  };
  expect(await lint(`const item = { n: 1 }; item.n = 2; remember(item);`)).toEqual([]);
  expect(await lint(`const item = { n: 1 }; remember(item); item.n = 2;`)).toEqual([expect.stringContaining("assigns to `item.n`")]);
  expect(await lint(`const item = { n: 1 }; remember({ item }); item.n = 2;`)).toEqual([expect.stringContaining("assigns to `item.n`")]);
  // The config says that it does not keep it.
  expect(await lint(`const item = { n: 1 }; remember(item); item.n = 2;`, ["cache"])).toEqual([]);
}, 60_000);
