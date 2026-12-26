/** What counts when a library is imported, in JavaScript as libraries write it, and attempts to get an effect through. */
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { isAction, type EntryPoint, type MadeEffects } from "@pure-program/analysis";
import { describeFiles as describeAll } from "@pure-program/checker";
import { afterAll, describe, expect, test } from "vitest";
import { createRepo, library } from "./repo.js";

const root = realpathSync.native(mkdtempSync(join(tmpdir(), "pure-program-imports-")));
afterAll(() => rmSync(root, { recursive: true }));

let count = 0;
const describeFiles = (files: Record<string, string>): EntryPoint => {
  const folder = join(root, "node_modules", `library${count++}`);
  const isCommonJs = /\b(exports|require)\b/.test(files["index.js"]!);
  const all = { "package.json": JSON.stringify({ name: "library", version: "1.0.0", type: isCommonJs ? "commonjs" : "module" }), ...files };
  for (const [path, content] of Object.entries(all)) {
    mkdirSync(dirname(join(folder, path)), { recursive: true });
    writeFileSync(join(folder, path), content);
  }
  return describeAll([join(folder, "index.js").replaceAll("\\", "/")])[0]! as Pick<MadeEffects, "functions" | "import">;
};
const importOf = (code: string): EntryPoint["import"] => describeFiles({ "index.js": code }).import;
/** Whether the import passes. An error that it can throw does not matter. */
const isPure = (code: string): boolean => importOf(code).effects.every((effect) => !isAction(effect));

const EFFECT = "globalThis.count = 1";

describe("a class of the library has a prototype of its own", () => {
  test.each([
    `function Box() {} Box.prototype.open = function () { return 1; };`,
    `var Box = (function () { function Box() {} Box.prototype.open = function () {}; return Box; })(); Box.prototype.close = function () {};`,
    `var Box = function () { function M() {} var m = M.prototype; return m.open = function () {}, M; }(), P = Box.prototype; var make = function () { return new Box(); }; make.prototype = P; ["a"].forEach(function (name) { P[name] = function () { return 1; }; });`,
    `function extend(Child, Parent) { Child.prototype = Object.create(Parent.prototype); } function A() {} function B() {} extend(B, A); B.prototype.x = 1;`,
    `function create(build) { var base = function (self) { self.stack = 1; }; var made = build(base); made.prototype = Object.create(Error.prototype); made.prototype.constructor = made; return made; } export var Oops = create(function (base) { return function Oops() { base(this); this.name = "Oops"; }; });`,
  ])("pure: %s", (code) => expect(isPure(code)).toBe(true));

  test.each([
    `function Box() {} Box.prototype = Array.prototype; Box.prototype.open = function () {};`,
    `function extend(Child, Parent) { Child.prototype = Parent; } function Box() {} extend(Box, Array.prototype); Box.prototype.open = function () {};`,
    `function Box() {} Object.assign(Box, { prototype: Array.prototype }); Box.prototype.open = function () {};`,
    `function Box() {} Object.setPrototypeOf(Box.prototype, null); Reflect.set(Box, "prototype", Array.prototype); Box.prototype.open = 1;`,
    `function set(f, name, value) { f[name] = value; } function Box() {} set(Box, "prototype", Array.prototype); Box.prototype.open = function () {};`,
    `var Box = (function () { function M() {} M.prototype = Array.prototype; return M; })(), P = Box.prototype; var make = function () {}; make.prototype = P; P.open = 1;`,
    `var Box = (function () { return Array; })(); Box.prototype.open = function () {};`,
    `function create(build) { var made = build(); made.prototype.open = 1; return made; } export var A = create(function () { return Array; });`,
    `function create(build) { var made = build(); made.prototype.open = 1; return made; } var G = function () {}; G.prototype = Array.prototype; export var A = create(function () { return G; });`,
    `function create(build) { var made = build(); made.prototype.open = 1; return made; } export var A = create(function () { return () => 1; }), B = create(function () { return function () {}; }), C = create(Object);`,
    `function create(build) { var set = function (self) { self.x = 1; }; return build(set); } export var A = create(function (set) { set(Math); return function () {}; });`,
    `function create(build) { var set = function (self) { self.x = 1; }; return build(set); } export var A = create(function (set) { [Math].forEach(set); return function () {}; });`,
  ])("not pure: %s", (code) => expect(isPure(code)).toBe(false));
});

describe("a function that replaces itself", () => {
  const helper = (first: string): string =>
    `var __extends = (function () { var extend = function (d, b) { extend = ${first} || ({ __proto__: [] } instanceof Array && function (d, b) { d.__proto__ = b; }) || function (d, b) { for (var p in b) d[p] = b[p]; }; return extend(d, b); }; return function (d, b) { extend(d, b); function __() { this.constructor = d; } d.prototype = (__.prototype = b.prototype, new __()); }; })();`;

  test.each([
    `${helper("Object.setPrototypeOf")} var A = (function () { function A() {} return A; }()); var B = (function (_super) { __extends(B, _super); function B() { return _super !== null && _super.apply(this, arguments) || this; } return B; }(A)); export { B };`,
    `var assign = function () { assign = Object.assign || function (t) { return t; }; return assign.apply(this, arguments); }; export var x = assign({}, { a: 1 });`,
  ])("pure: %s", (code) => expect(isPure(code)).toBe(true));

  test.each([
    `var assign = function (t) { assign = Object.assign || function (t) { return t; }; return assign(t); }; assign(Math, { a: 1 });`,
    `var run = function (f) { run = function (f) { ${EFFECT}; }; return run(f); }; run();`,
    `var run = function (f) { run = f; return run(f); }; run(function () { ${EFFECT}; });`,
    `var run = function (f) { run = function () { f(); }; return run(f); }; run(function () { ${EFFECT}; });`,
    `var run = function () { run = Object.missing || function () { ${EFFECT}; }; return run(); }; run();`,
    `var Object = {}; var run = function () { run = Object.assign || function () { ${EFFECT}; }; return run(); }; run();`,
    `var run = function () { run = Math.max; return run(); }; run = function () { ${EFFECT}; }; run();`,
  ])("not pure: %s", (code) => expect(isPure(code)).toBe(false));
});

describe("functions that JavaScript calls by itself", () => {
  test.each([
    `export class Box { toString() { return Math.random() + ""; } } export const box = new Box();`,
    `export const box = { toString() { ${EFFECT}; return ""; }, valueOf() { ${EFFECT}; }, toJSON() { ${EFFECT}; } };`,
    `export const box = { get size() { ${EFFECT}; return 1; }, set size(value) { ${EFFECT}; } };`,
    `function Box() {} Object.defineProperty(Box.prototype, "size", { get: function () { ${EFFECT}; }, enumerable: true }); export { Box };`,
    `function Box() {} ["next"].forEach(function (name) { Box.prototype[name] = function () { ${EFFECT}; }; }); export { Box };`,
    `export const box = { [Symbol.iterator]() { ${EFFECT}; } }; for (const item of [1, 2]) box.count = item;`,
    `export const box = { toString() { ${EFFECT}; } }; export const same = box === null || box == undefined;`,
  ])("nothing calls them on import: %s", (code) => {
    const { effects, hidden } = importOf(code);
    expect({ isPure: !effects.some(isAction), isKept: (hidden ?? []).length > 0 }).toEqual({ isPure: true, isKept: true });
  });

  const text = `toString() { ${EFFECT}; return ""; }`;
  const getter = `get size() { ${EFFECT}; return 1; }`;
  const method = `{ ${text} }`;
  test.each([
    `const box = { ${text} }; export const name = "" + box;`,
    `const box = { ${text} }; export const name = \`\${box}\`;`,
    `const box = { ${text} }; export const name = String(box);`,
    `const box = { ${text} }; export const name = null + box;`,
    `const box = { ${text} }; export const is = undefined < box;`,
    `const box = { ${text} }; export const name = [box].join();`,
    `const box = { ${text} }; export const name = [[box]] + "";`,
    `const box = { ${text} }; export const name = ["a", box].map(String);`,
    `const box = { ${text} }; export const map = {}; map[box] = 1;`,
    `const box = { ${text} }; export const map = { [box]: 1 };`,
    `const box = { ${text} }; export const is = box in {};`,
    `const box = { ${text} }; export const is = box == "a";`,
    `const box = { valueOf() { ${EFFECT}; return 1; } }; export const is = box < 1;`,
    `const box = { valueOf() { ${EFFECT}; return 1; } }; export const number = +box;`,
    `let box = { valueOf() { ${EFFECT}; return 1; } }; box++;`,
    `let box = { valueOf() { ${EFFECT}; return 1; } }; export let sum = 1; sum += box;`,
    `const box = { ${text} }; const show = (x) => "" + x; export const name = show(box);`,
    `const box = { ${text} }; const show = (x) => { return { get name() { return "" + x; } }; }; export const name = show(box).name;`,
    `const box = { ${text} }; export const name = JSON.stringify({ [String(box)]: 1 });`,
    `const box = { toJSON() { ${EFFECT}; } }; export const name = JSON.stringify([box]);`,
    `const box = { ${getter} }; export const size = box.size;`,
    `const box = { ${getter} }; export const { size } = box;`,
    `const box = { ${getter} }; export const { ...copy } = box;`,
    `const box = { ${getter} }; export const copy = { ...box };`,
    `const box = { ${getter} }; export const copy = Object.assign({}, box);`,
    `const box = { ${getter} }; export const values = Object.values(box);`,
    `const box = { ${getter} }; const key = ["si", "ze"].join(""); export const size = box[key];`,
    `const box = { ${getter} }; const read = (o, key) => o[key]; export const size = read(box, "size");`,
    `const box = { ${getter} }; const read = ({ size }) => size; export const size = read(box);`,
    `const box = { ${getter} }; export let size; ({ size } = box);`,
    `const box = { get value() { ${EFFECT}; } }; Object.defineProperty({}, "a", box);`,
    `const box = { get get() { ${EFFECT}; } }; Object.defineProperty({}, "a", box);`,
    `const box = { set size(value) { ${EFFECT}; } }; box.size = 1;`,
    `const box = { set size(value) { ${EFFECT}; } }; const key = ["si", "ze"].join(""); box[key] = 1;`,
    `const box = { set size(value) { ${EFFECT}; } }; Object.assign(box, { size: 1 });`,
    `const box = { set size(value) { ${EFFECT}; } }; [box.size] = [1];`,
    `const box = { set size(value) { ${EFFECT}; } }; for (box.size of [1]);`,
    `const box = {}; Object.defineProperty(box, "size", { get() { ${EFFECT}; } }); export const size = box.size;`,
    `const box = {}; Object.defineProperties(box, { size: { get() { ${EFFECT}; } } }); export const size = box.size;`,
    `const box = Object.create(null, { size: { get() { ${EFFECT}; } } }); export const size = box.size;`,
    `const box = {}; const names = ["toString"]; box[names[0]] = function () { ${EFFECT}; return ""; }; export const name = "" + box;`,
    `const box = {}; for (const name of ["is", "toString"]) box[name] = function () { ${EFFECT}; return ""; }; export const name = "" + box;`,
    `const box = {}; for (const part of ["to"]) box[\`\${part}String\`] = function () { ${EFFECT}; return ""; }; export const name = "" + box;`,
    `const box = {}; for (const part of ["alue"]) box[\`v\${part}Of\`] = function () { ${EFFECT}; return ""; }; export const name = "" + box;`,
    `const box = { [Symbol.iterator]() { ${EFFECT}; return [][Symbol.iterator](); } }; export const list = [...box];`,
    `const box = { [Symbol.iterator]() { ${EFFECT}; return [][Symbol.iterator](); } }; export const list = new Set(box);`,
    `const box = { [Symbol.iterator]() { ${EFFECT}; return [][Symbol.iterator](); } }; export const [first] = box;`,
    `const box = { [Symbol.iterator]() { ${EFFECT}; return [][Symbol.iterator](); } }; const copy = (x) => Array.from(x); export const list = copy(box);`,
    `const steps = { next() { return { get done() { ${EFFECT}; return true; } }; } }; const box = { [Symbol.iterator]: () => steps }; export const list = [...box];`,
    `const box = { [Symbol.toPrimitive]() { ${EFFECT}; return 1; } }; export const sum = box * 2;`,
    `const box = { [Symbol.toStringTag]: "a", get [Symbol.toStringTag]() { ${EFFECT}; return "a"; } }; export const name = Object.prototype.toString.call(box);`,
    `class Kind { static [Symbol.hasInstance]() { ${EFFECT}; return true; } } export const is = {} instanceof Kind;`,
    `const box = { then(resolve) { ${EFFECT}; resolve(); } }; await box;`,
    `const box = { then(resolve) { ${EFFECT}; resolve(); } }; const wait = async () => box; wait();`,
    `const box = { then(resolve) { ${EFFECT}; resolve(); } }; Promise.resolve(box);`,
    `const box = { then(resolve) { ${EFFECT}; resolve(); } }; Promise.resolve(1).then(() => box);`,
    `const box = new Proxy({}, { get() { ${EFFECT}; return 1; } }); export { box };`,
    `const box = { get size() { return "" + other; } }, other = ${method}; export const size = box.size;`,
    `const outer = { ${`toString() { const inner = { ${text} }; return "" + inner; }`} }; export const name = "" + outer;`,
  ])("something calls them on import: %s", (code) => expect(isPure(code)).toBe(false));

  test("a library that leaves them behind says so, also through another module", () => {
    const files = {
      "index.js": `import { box } from "./box.js"; export const show = (value) => "" + value; export const get = () => box; export const run = (f) => f(box); export const add = (a) => 1; export { box };`,
      "box.js": `export const box = { ${text} };`,
    };
    const { import: imported, functions } = describeFiles(files);
    expect(imported).toEqual({ effects: [], hidden: ["toString"] });
    expect(functions["show"]!.effects).toContain("unknown");
    expect(functions["get"]!.effects).toContain("unknown");
    expect(functions["run"]!.effects).toContain("unknown");
    expect(functions["add"]!.effects).toEqual([]);
  });

  test("one that runs on import gives the reason", () => {
    expect(importOf(`const box = { toString() { console.log(1); return ""; } };\nexport const name = "" + box;`).reasons).toEqual([{ effect: "log", text: "calls `console.log`", file: expect.stringMatching(/^library\d+\/index\.js$/), line: 1 }]);
  });

  test("code that uses such an object is reported", async () => {
    const { generate, lint, write } = createRepo({
      "package.json": { name: "app", dependencies: { box: "1.0.0" } },
      ...library("box", "1.0.0", {
        "index.js": `export const box = { ${getter} }; export const nested = { box }; export const add = (a) => 1;`,
        "index.d.ts": `export declare const box: { readonly size: number }; export declare const nested: { box: { readonly size: number } }; export declare const add: (a: number) => number;`,
      }),
    });
    generate("box");
    write({ "src/fine.ts": `import { add, type box as shape } from "box";\nexport type Box = typeof shape;\nexport const sum = add(1);` });
    expect((await lint("src/fine.ts")).join()).toBe("");
    write({ "src/main.ts": `import * as all from "box";\nimport { box, nested } from "box";\nexport const a = box.size;\nexport const b = \`\${box}\`;\nexport const c = nested.box.size;\nexport const d = [box];\nexport const { size } = box;\nexport const e = all.box.size;\nexport const f = all;` });
    const found = await lint("src/main.ts");
    expect(found.map((problem) => problem.split(":")[0])).toEqual(["3", "4", "5", "6", "7", "8", "9"]);
    expect(found[0]).toContain("`get size`");
  });
});

test("in JavaScript too, `new Date` only reads the clock without arguments", () => {
  expect([`export const day = new Date("2026-12-24");`, `export const day = new Date;`, `export const day = Date("2026-12-24");`].map(isPure)).toEqual([true, false, false]);
});

test("names that are put together can only be some of these", () => {
  const code = (name: string): string => `const box = {}; for (const part of ["is", "equals"]) box[${name}] = function () { ${EFFECT}; return ""; }; export const name = "" + [1] + box.size;`;
  expect(["part", "`${part}At`", "`get${part}`"].map((name) => importOf(code(name)))).toEqual([1, 2, 3].map(() => ({ effects: [] })));
});

describe("arguments", () => {
  test.each([
    `var run = function (body) { return function () { return body.apply(this, arguments); }; }; run(function (f) { f(); })(function () { ${EFFECT}; });`,
    `function call() { arguments[0](); } call(function () { ${EFFECT}; });`,
    `function call() { var list = Array.from(arguments); list[0](); } call(function () { ${EFFECT}; });`,
    `function call() { return inner.apply(null, arguments); } function inner(f) { return f(); } call(() => { ${EFFECT}; });`,
  ])("not pure: %s", (code) => expect(isPure(code)).toBe(false));
});

describe("objects and exports that a module fills itself", () => {
  test.each([
    `const colors = { red: [255, 0, 0], blue: [0, 0, 255] }; for (const key in colors) Object.freeze(colors[key]); export default Object.freeze(colors);`,
    `exports.Dates = exports.Dates || (exports.Dates = {}); exports.Dates.add = function () {};`,
    `var Shape; (function (Shape) { Shape.area = 1; })(Shape || (exports.Shape = Shape = {}));`,
  ])("pure: %s", (code) => expect(isPure(code)).toBe(true));

  test.each([
    `const all = { math: Math }; for (const key in all) Object.freeze(all[key]);`,
    `const all = {}; for (const key in all) all[key].x = 1; all.math = Math;`,
    `const all = { a: {} }; let key = "a"; for (key in all); key = "__proto__"; all[key].x = 1;`,
    `exports.Dates = Math; exports.Dates.add = function () {};`,
    `module.exports = Math; module.exports.add = 1;`,
    `exports = Math; exports.add = 1;`,
    `const fill = (o) => { o.math.x = 1; }; fill({ math: Math });`,
    `const fill = (o) => { o.math = Math; }; const all = { math: {} }; fill(all); all.math.x = 1;`,
  ])("not pure: %s", (code) => expect(isPure(code)).toBe(false));
});

describe("what is kept, and run later", () => {
  test.each([
    `const debounce = (f) => () => f(); export const g = debounce(() => { ${EFFECT}; });`,
    `const getGlobal = Function("return this"); export { getGlobal };`,
  ])("pure: %s", (code) => expect(isPure(code)).toBe(true));

  test.each([
    `const debounce = (f) => () => f(); debounce(() => { ${EFFECT}; })();`,
    `const debounce = (f) => () => f(); [debounce(() => { ${EFFECT}; })].forEach((g) => g());`,
    `const debounce = (f) => { const g = () => f(); g(); return g; }; export const g = debounce(() => { ${EFFECT}; });`,
    `Function("${EFFECT}")();`,
    `const root = Function("return this")(); root.count = 1;`,
    `(function (root) { root.count = 1; })(this || globalThis);`,
  ])("not pure: %s", (code) => expect(isPure(code)).toBe(false));
});

describe("functions that call the next one twice, with other arguments each time", () => {
  /** The number of values to work out doubles with each function. */
  const nested = (count: number): string => {
    const parameters = (index: number): string[] => Array.from({ length: index }, (_, position) => `p${position}`);
    const call = (index: number, last: string): string => `f${index + 1}(${[...parameters(index), last].join(", ")})`;
    const functions = Array.from({ length: count }, (_, index) =>
      `function f${index}(${parameters(index).join(", ")}) { return globalThis.flag ? ${call(index, "one")} : ${call(index, "two")}; }`,
    );
    const last = `function f${count}(${parameters(count).join(", ")}) { return p0; }`;
    return [`const one = () => 1, two = () => 2;`, ...functions, last, `export const result = f0()();`].join("\n");
  };

  test("a few are followed", () => expect(isPure(nested(8))).toBe(true));

  // Without a limit, this needs more than 2 GB and passes, and each further function doubles that.
  test("too many are unknown, before memory runs out", () => expect(importOf(nested(16)).effects).toEqual(["unknown"]));
});

describe("the reasons for the effects of an import", () => {
  const reasonsFor = (files: Record<string, string>): string[] =>
    (describeFiles(files).import.reasons ?? []).map(({ effect, text, file, line }) => `${typeof effect === "string" ? effect : effect.target.kind}: ${text} (${file.replace(/^library\d+/, "library")}:${line})`);

  test.each<[string, string[]]>([
    [`const own = window.fetch;\nwindow.fetch = (...args) => own(...args);`, ["global: assigns to `window.fetch` (library/index.js:2)"]],
    [`const start = () => { setInterval(() => {}, 1); };\nstart();`, ["timer: calls `setInterval` (library/index.js:1)"]],
    [`Array.prototype.last = 1;\nconsole.log(1);\nconsole.log(2);`, ["log: calls `console.log` (library/index.js:2)", "global: assigns to `Array.prototype.last` (library/index.js:1)"]],
    [`export const a = window.missing();`, ["unknown: uses a function that cannot be traced: `window.missing` (library/index.js:1)"]],
    // An import may read what can change, and throw.
    [`export const a = window.innerWidth; if (!a) throw new Error();`, []],
    [`export const a = 1;`, []],
  ])("%s", (code, reasons) => expect(reasonsFor({ "index.js": code })).toEqual(reasons));

  test("one for a long list of changes", () => {
    const changes = Array.from({ length: 20 }, (_, index) => `window.value${index} = 1;`).join("\n");
    expect(describeFiles({ "index.js": changes }).import).toEqual({
      effects: [{ kind: "mutates", target: { kind: "global", name: "**" } }],
      reasons: [{ effect: { kind: "mutates", target: { kind: "global", name: "**" } }, text: expect.stringMatching(/^assigns to `window\.value\d+`$/), file: expect.any(String), line: expect.any(Number) }],
    });
  });

  test("another module of the library", () => {
    const files = { "index.js": `import { patch } from "./patch.js"; patch();`, "patch.js": `export const patch = () => {\n  window.fetch = 1;\n};` };
    expect(reasonsFor(files)).toEqual(["global: assigns to `window.fetch` (library/patch.js:2)"]);
  });

  test("characters that a terminal acts on are left out", () => {
    expect(reasonsFor({ "index.js": 'window["\u001b[31m"] = 1;' })).toEqual([expect.not.stringContaining("\u001b")]);
  });

  test("errors say what the import does and where, in the command and in ESLint", async () => {
    const { generate, lint } = createRepo({
      "src/direct.ts": `import { a } from "patched"; export { a };`,
      "src/main.ts": `import { b } from "outer"; export { b };`,
      "src/again.ts": `import { b } from "./main"; export { b };`,
      "package.json": { name: "app", dependencies: { patched: "1.0.0", outer: "1.0.0" } },
      ...library("patched", "1.0.0", { "index.js": `export const a = 1;\nwindow.fetch = 1;`, "index.d.ts": `export declare const a: number;` }),
      ...library("outer", "1.0.0", { "index.js": `import "patched"; export const b = 1;`, "index.d.ts": `export declare const b: number;` }, { dependencies: { patched: "1.0.0" } }),
    });
    generate("patched", "outer");
    const reason = "which assigns to `window.fetch` (patched/index.js:2).";
    expect(await lint("src/direct.ts")).toEqual([`1: imports \`patched\`, ${reason}`]);
    expect(await lint("src/main.ts")).toEqual([`1: imports \`outer\`, ${reason}`]);
    expect(await lint("src/again.ts")).toEqual([`1: imports \`./main\`, which imports \`outer\`, ${reason}`]);
  });
});
