/** What `pure-program strip` writes is checked as any other file. */
import { existsSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { createRepo } from "./repo.js";

const rules = { "pure-program/require-pure": "error" } as const;

test("the rules check what the facts say, on the same lines", async () => {
  const repo = createRepo({
    "src/total.pts": `
      export const add = (a: number, b: number) ⊨ { effects: [] } => a + b;
      export const roll = (sides: number)
        ⊨ { effects: [] }
        => Math.random() * sides;
      export function computed<T>(getter: () ⊨ { effects: [] } => T) { return getter; }
      computed(() => add(1, 2));
      computed(() => roll(6));
    `,
    "src/main.ts": `import { computed } from "./total";
      computed(() => 1);
      computed(() => Math.random());`,
  });
  expect(repo.run(["strip", "src"])).toEqual({ code: 0, output: "Wrote src/total.ts" });
  expect(repo.run(["strip"])).toEqual({ code: 0, output: "Every file is up to date." });
  const problems = await repo.lint("src/total.ts", {}, ".", rules);
  expect(problems).toHaveLength(2);
  expect(problems[0]).toMatch(/^3: .*Math\.random/);
  expect(problems[1]).toMatch(/^8: .*Math\.random/);
  const others = await repo.lint("src/main.ts", {}, ".", rules);
  expect(others).toHaveLength(1);
  expect(others[0]).toMatch(/^3: .*Math\.random/);
}, 60_000);

test("a list allows what is in it, and nothing else", async () => {
  const repo = createRepo({
    "src/lists.pts": `
      export const roll = (sides: number) ⊨ { effects: ["random"] } => Math.random() * sides;
      export const late = () ⊨ { effects: ["random"] } => Date.now();
      export const parse = (text: string) ⊨ { effects: ["throws"] } => { if (!text) throw new Error("empty"); return text; };
      export const add = (list: number[], item: number) ⊨ { effects: [mutates(param(0))] } => { list.push(item); };
      export const wrong = (list: number[], other: number[]) ⊨ { effects: [mutates(param(0))] } => { other.push(1); };
      export class Box { n = 0; set(n: number) ⊨ { effects: [mutates(thisObject)] } { this.n = n; } }
      export function run<T>(callback: () ⊨ { effects: ["random"] } => T) { return callback(); }
      run(() => Math.random());
      run(() => Date.now());
      export const far = (a: number[]) ⊨ { effects: [mutates(param(3))] } => a.length;
      export const typo = () ⊨ { effects: ["randon"] } => 1;
      /** Has a text of its own. */
      export function told() ⊨ { effects: ["random"] } { return Date.now(); }
    `,
  });
  expect(repo.run(["strip"])).toEqual({ code: 0, output: "Wrote src/lists.ts" });
  const problems = await repo.lint("src/lists.ts", {}, ".", rules);
  expect(problems.map((problem) => Number(/^\d+/.exec(problem)![0]))).toEqual([3, 6, 10, 11, 12, 14]);
}, 60_000);

test("it does not write over a file of a person, and writes nothing if there is a mistake", () => {
  const repo = createRepo({ "src/a.pts": "export const a = 1;", "src/b.pts": "export const b = 1;", "src/b.ts": "// Mine", "src/box.d.pts": "", "node_modules/x/x.pts": "wrong wrong" });
  expect(repo.run(["strip"])).toMatchObject({ code: 1, output: expect.stringContaining("src/b.ts was not made by this command") });
  expect(existsSync(join(repo.root, "src/a.ts"))).toBe(false);
  expect(repo.run(["strip", "src/a.pts"])).toEqual({ code: 0, output: "Wrote src/a.ts" });
  expect(repo.run(["strip", "src/box.d.pts"])).toMatchObject({ code: 1, output: expect.stringContaining("is not a .pts file") });
  expect(repo.run(["strip", "other"])).toMatchObject({ code: 1, output: "Error: other does not exist" });
  expect(repo.read("src/b.ts")).toBe("// Mine");
});

test("it names a file of which the source is gone", () => {
  const repo = createRepo({ "src/a.ts": "export const a = 1;\n// Made by `pure-program strip` from a.pts\n" });
  expect(repo.run(["strip", "src"]).output).toContain("src/a.ts was made from a .pts file that is gone");
  expect(existsSync(join(repo.root, "src/a.ts"))).toBe(true);
});
