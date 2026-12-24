/** Tries to get impure code past what effect files say. */
import { beforeAll, expect, test } from "vitest";
import { createRepo, library } from "./repo.js";

const repo = createRepo({
  "package.json": { name: "app", private: true, workspaces: ["app"] },
  "app/package.json": { name: "app", dependencies: { tools: "1.0.0", old: "1.0.0" } },
  "app/tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, esModuleInterop: true, types: [] }, include: ["src"] },
  "app/src/all.ts": `import * as tools from "tools"; import old from "old"; export { tools, old };`,
  ...library("tools", "1.0.0", {
    "index.js": `
      export const add = (a, b) => a + b;
      export const run = (f) => f();
      export const runInside = (o) => o.run();
      export const runAll = (...fs) => { for (const f of fs) f(); };
      export const pipe = (a, f) => f(a);
      export const keep = (f) => () => f();
      export const keepInside = (o) => () => o.run();
      export const hold = (f) => ({ f });
      export const set = (item) => { item.name = "b"; return item; };
      export const same = (item) => item;
      export const make = () => ({ name: "a" });
      export const math = { add, roll: () => Math.random() };
      export class Box { constructor(f) { this.n = 1; } get() { return 1; } log() { console.log(1); } static make() { return new Box(); } static roll() { return Math.random(); } }
      export class Runner { constructor(f) { f(); } }
      export const tag = (texts, f) => f();
    `,
    "index.d.ts": `
      type Run = () => unknown; type Item = { name: string };
      export declare const add: (a: number, b: number) => number;
      export declare const run: (f: Run) => unknown;
      export declare const runInside: (o: { run: Run }) => unknown;
      export declare const runAll: (...fs: Run[]) => void;
      export declare const pipe: <A, B>(a: A, f: (a: A) => B) => B;
      export declare const keep: (f: Run) => Run;
      export declare const keepInside: (o: { run: Run }) => Run;
      export declare const hold: <F>(f: F) => { f: F };
      export declare const set: (item: Item) => Item;
      export declare const same: <T>(item: T) => T;
      export declare const make: () => Item;
      export declare const math: { add: typeof add; roll: () => number };
      export declare class Box { constructor(); get(): number; log(): void; static make(): Box; static roll(): number; }
      export declare class Runner { constructor(f: Run); }
      export declare const tag: (texts: TemplateStringsArray, f: Run) => unknown;
    `,
  }),
  "node_modules/old/package.json": { name: "old", version: "1.0.0", main: "index.js", types: "index.d.ts" },
  "node_modules/old/index.js": `const one = () => 1; module.exports = { one, roll: () => Math.random() };`,
  "node_modules/old/index.d.ts": `declare const old: { one: () => number; roll: () => number }; export = old;`,
});

beforeAll(() => {
  repo.generate("tools", "old");
}, 60_000);

const setup = `import * as tools from "tools"; import { add, run, runInside, runAll, pipe, keep, keepInside, hold, set, same, make, math, Box, Runner, tag } from "tools"; import old, { one as oldOne } from "old";
const log = () => { console.log(1); }; const one = () => 1; const outside = globalThis as unknown as { name: string }; export { tools, add, run, runInside, runAll, pipe, keep, keepInside, hold, set, same, make, math, Box, Runner, tag, old, oldOne, log, one, outside };
`;
const lint = async (code: string): Promise<string[]> => {
  repo.write({ "app/src/main.ts": setup + code });
  return (await repo.lint("src/main.ts", {}, "app")).filter((problem) => !problem.startsWith("2:"));
};

test.each([
  `add(1, 2);`,
  `tools.add(1, 2); math.add(1, 2);`,
  `run(one); runInside({ run: one }); runAll(one, one);`,
  `pipe(1, (n) => n + 1);`,
  `keep(one)(); keep(log); hold(log);`,
  `const item = { name: "a" }; set(item);`,
  `set(make());`,
  `new Box().get(); Box.make();`,
  `new Runner(one);`,
  `old.one(); oldOne();`,
])("accepts %s", async (code) => {
  expect(await lint(code)).toEqual([]);
}, 60_000);

test.each([
  `run(log);`,
  `tools.run(log);`,
  `const go = run; go(log);`,
  `const { run: go } = tools; go(log);`,
  `run.call(null, log);`,
  `run.apply(null, [log]);`,
  `run.bind(null, log)();`,
  `(0, run)(log);`,
  `[log].forEach(run);`,
  `run(...([log] as [typeof log]));`,
  `runInside({ run: log });`,
  `const o = { run: one }; o.run = log as any; runInside(o);`,
  `runInside({ get run() { console.log(1); return one; } });`,
  `runAll(one, one, log);`,
  `runAll(...[one, log]);`,
  `pipe(log, (f) => f());`,
  `pipe(1, () => log());`,
  `keep(log)();`,
  `const kept = keep(log); kept();`,
  `run(keep(log));`,
  `keepInside({ run: log })();`,
  `hold(log).f();`,
  `same(log)();`,
  `set(outside);`,
  `set(same(outside));`,
  `same(outside).name = "b";`,
  `math.roll();`,
  `math["roll"]();`,
  `new Box().log();`,
  `Box.roll();`,
  `Box.make().log();`,
  `class Loud extends Box { override get() { console.log(1); return 1; } } const box: Box = new Loud(); box.get();`,
  `new Runner(log);`,
  `class Loud extends Runner { constructor() { super(log); } } new Loud();`,
  "tag`${log}`;",
  `old.roll();`,
  `old["roll"]();`,
  `(math as any).add = log; math.add(1, 2);`,
  `const other = (math as { other?: () => void }).other; other?.();`,
])("reports %s", async (code) => {
  expect(await lint(code)).not.toEqual([]);
}, 60_000);
