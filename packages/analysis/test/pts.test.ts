/** A `.pts` file is TypeScript with facts. Without those, it is the same code, and each fact is a tag. */
import { describe, expect, test } from "vitest";
import { stripPts } from "../src/index.js";

const strip = (text: string): string => stripPts(text, "src/file.pts").replace(/\n\/\/ Made by `pure-program strip` from file\.pts\n$/, "");

test.each([
  // Where the facts can be.
  [`function f(a) ⊨ { effects: [] } { return a; }`, `/** @pure */ function f(a) { return a; }`],
  [`export default async function (a) ⊨ { effects: [] }: Promise<void> {}`, `/** @pure */ export default async function (a): Promise<void> {}`],
  [`const f = (a: number) ⊨ { effects: [] } => a;`, `const f = /** @pure */ (a: number) => a;`],
  [`const f = async <T,>(a: T) ⊨ { effects: [] }: Promise<T> => a;`, `const f = /** @pure */ async <T,>(a: T): Promise<T> => a;`],
  [`const f = (a) ⊨ { effects: [] } => (b) ⊨ { effects: ["log"] } => b;`, `const f = /** @pure */ (a) => /** @effects log */ (b) => b;`],
  [`const f = function (a) ⊨ { effects: [] } {};`, `const f = /** @pure */ function (a) {};`],
  [`class A { constructor() ⊨ { effects: [] } {} static f() ⊨ { effects: [] } {} get x() ⊨ { effects: [] } { return 1; } #y() ⊨ { effects: [] } {} }`, `class A { /** @pure */ constructor() {} /** @pure */ static f() {} /** @pure */ get x() { return 1; } /** @pure */ #y() {} }`],
  [`const o = { f() ⊨ { effects: [] } {}, g: () ⊨ { effects: [] } => 1 };`, `const o = { /** @pure */ f() {}, g: /** @pure */ () => 1 };`],
  // A function that is passed.
  [`const f = (g: () ⊨ { allow: [] } => void) => g();`, `const f = (/** @pure */ g: () => void) => g();`],
  [`function f(a: number, g?: ((x: (y) => void) ⊨ { allow: ["log", "dom"] } => void) | undefined) ⊨ { effects: ["log"] } {}`, `/** @effects log */ function f(a: number, /** @effects log, dom */ g?: ((x: (y) => void) => void) | undefined) {}`],
  [`class A { constructor(private g: () ⊨ { allow: [] } => void) {} }`, `class A { constructor(/** @pure */ private g: () => void) {} }`],
  // The facts.
  [`function f(a) ⊨ { effects: ["network", "react:hook", "throws", { mutates: 0 }, { escapes: "this" }] } {}`, `/** @effects network, react:hook, throws, mutates(0), escapes(this) */ function f(a) {}`],
  [`function f(a) ⊨ { /* why */ 'effects': ['log',], } {}`, `/** @effects log */ function f(a) {}`],
  [`function f(a)⊨{effects:[]}{}`, `/** @pure */ function f(a){}`],
  // Editors show the comment that is closest to the function.
  [`/** Adds. */\nfunction f() ⊨ { effects: [] } {}`, `/** @pure */ /** Adds. */\nfunction f() {}`],
  [`g(); /** Adds. */\nfunction f() ⊨ { effects: [] } {}`, `g(); /** Adds. */\n/** @pure */ function f() {}`],
  // Lines stay.
  [`function f(a)\n  ⊨ {\n    effects: [],\n  }\n{\n  return a;\n}`, `/** @pure */ function f(a)\n\n\n\n{\n  return a;\n}`],
  // Before "=>", there can be no new line.
  [`const f = (a)\n  ⊨ { effects: [] }\n  => a;`, `const f = /** @pure */ (a) =>\n\n a;`],
  [`const f = (a)\r\n  ⊨ { effects: [] }: number => a;`, `const f = /** @pure */ (a)\r\n: number => a;`],
  // No facts.
  [`const a = 1;\n`, `const a = 1;`],
  [`const a = ") ⊨ { effects: [] }", b = \`() ⊨ { \${f(")")} } () ⊨ { effects: [] }\`, c = /\\) ⊨ { effects: [] }/;`, `const a = ") ⊨ { effects: [] }", b = \`() ⊨ { \${f(")")} } () ⊨ { effects: [] }\`, c = /\\) ⊨ { effects: [] }/;`],
  [`// f() ⊨ { effects: [] }\n/* f() ⊨ {\n */ const a = 1; /** f() ⊨ {} */ function g() {}`, `// f() ⊨ { effects: [] }\n/* f() ⊨ {\n */ const a = 1; /** f() ⊨ {} */ function g() {}`],
  [`const a = \`\${((x) ⊨ { effects: [] } => x)(1)}\`;`, `const a = \`\${(/** @pure */ (x) => x)(1)}\`;`],
])("strips %s", (text, expected) => expect(strip(text)).toBe(expected));

test("says where it comes from, on a line of its own", () => expect(stripPts("const a = 1;", "/x/y.pts")).toBe("const a = 1;\n// Made by `pure-program strip` from y.pts\n"));

describe("reports", () => {
  test.each([
    // Facts that nothing would check.
    [`type F = () ⊨ { allow: [] } => void;`, "Only a function with code"],
    [`interface A { f() ⊨ { effects: [] }: void }`, "Only a function with code"],
    [`interface A { f(g: () ⊨ { allow: [] } => void): void }`, "Only a function with code"],
    [`declare function f() ⊨ { effects: [] }: void;`, "Only a function with code"],
    [`const f = (g: { h: () ⊨ { allow: [] } => void }) => 1;`, "Only a function with code"],
    [`const f = (g: (h: () ⊨ { allow: [] } => void) => void) => 1;`, "Only a function with code"],
    [`const f: () ⊨ { allow: [] } => void = g;`, "Only a function with code"],
    [`const f = (g: () => () ⊨ { allow: [] } => void) => 1;`, "Only a function with code"],
    [`const f = (g: (() ⊨ { allow: [] } => void) | (() ⊨ { allow: ["log"] } => void)) => 1;`, "about this parameter already"],
    [`function f() ⊨ {} {}`, `"effects" is missing`],
    [`function f() ⊨ { effects: "log" } {}`, "is not a list"],
    [`function f() ⊨ { effects: [], total: true } {}`, `"total" is not a kind of fact`],
    [`function f() ⊨ { effects: [], effects: ["log"] } {}`, "is there twice"],
    [`function f() ⊨ { allow: [] } {}`, `"allow" is for a function that is passed`],
    [`const f = (g: () ⊨ { effects: [] } => void) => 1;`, `is in "allow"`],
    [`const f = (g: () ⊨ { runs: "later", allow: [] } => void) => 1;`, `"runs" is found out`],
    // Nothing gets out of the comment.
    [`function f() ⊨ { effects: ["*/ alert(1) /*"] } {}`, "is not an effect"],
    [`function f() ⊨ { effects: ["a, b"] } {}`, "is not an effect"],
    [`function f() ⊨ { effects: [{ "*/": 0 }] } {}`, "is not an effect"],
    [`function f() ⊨ { effects: [{ mutates: "*/" }] } {}`, "is not an effect"],
    [`function f() ⊨ { effects: [{ mutates: 0, escapes: 0 }] } {}`, "is not an effect"],
    [`function f() ⊨ { effects: [{}] } {}`, "is not an effect"],
    [`function f() ⊨ { effects: [[]] } {}`, "is not an effect"],
    // At the wrong place, or with a mistake.
    [`function f(): void ⊨ { effects: [] } {}`, "⊨ comes right after"],
    [`const f = a ⊨ { effects: [] } => a;`, "⊨ comes right after"],
    [`function f() ⊨ { effects: [] } ⊨ { effects: ["log"] } {}`, "⊨ comes right after"],
    [`f() ⊨ { effects: [] };`, "⊨ comes right after"],
    [`if (a) ⊨ { effects: [] } {}`, "⊨ comes right after"],
    [`⊨`, "⊨ comes right after"],
    [`function f() ⊨ { effects: [} {}`, "file.pts:1:28: A value was expected"],
    [`function f() ⊨ {} {`, "expected"],
    [`function f() ⊧ { effects: [] } {}`, "only looks like ⊨"],
    [`const a = 1;\nconst b = ;`, "file.pts:2:11: "],
  ])("%s", (text, message) => expect(() => strip(text)).toThrow(message));
});
