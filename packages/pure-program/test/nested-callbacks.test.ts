/** What `generate` writes about functions that a library passes to callbacks, and what lint makes of that. */
import { expect, test } from "vitest";
import { createRepo, library } from "./repo.js";

const code = `
  let isLocked = false;
  const setLocked = (value) => { isLocked = value; };
  export const withLoud = (work) => work(() => console.log("released"));
  export const withQuiet = (work) => work((n) => n + 1, 2);
  export const withLock = (work) => { setLocked(true); return work(() => setLocked(false)); };
  export const through = (work) => withLoud(work);
  export const deep = (first) => first((third) => third(() => Math.random()));
  export const each = (list, use) => { for (const item of list) use(item); };
  export const both = (other, work) => work(() => other());
  export const some = (isLoud, work) => work(isLoud ? () => console.log(1) : () => {});
  export const spread = (work, ...all) => work(...all);
  export const applied = (work, ...all) => work.apply(null, all);
  export const mixed = (work, ...all) => work(...all, () => console.log(1));
  export const same = (value) => value;
  export const keep = (work) => () => work(() => console.log(1));
  export const repeat = (work) => work(repeat, () => again(work));
  const again = (work) => work(() => again(work));
  export const steps = (all) => all.first(() => console.log(1));
`;
const types = `
  type Run = () => void;
  export declare const withLoud: (work: (release: Run) => void) => void;
  export declare const withQuiet: (work: (add: (n: number) => number, by: number) => void) => void;
  export declare const withLock: (work: (release: Run) => void) => void;
  export declare const through: (work: (release: Run) => void) => void;
  export declare const deep: (first: (second: (third: (fourth: Run) => void) => void) => void) => void;
  export declare const each: <T>(list: T[], use: (item: T) => void) => void;
  export declare const both: (other: Run, work: (call: Run) => void) => void;
  export declare const some: (isLoud: boolean, work: (call: Run) => void) => void;
  export declare const spread: <T extends unknown[]>(work: (...all: T) => void, ...all: T) => void;
  export declare const applied: <T extends unknown[]>(work: (...all: T) => void, ...all: T) => void;
  export declare const mixed: (work: (one: Run, two: Run) => void, one: Run) => void;
  export declare const same: <T>(value: T) => T;
  export declare const keep: (work: (release: Run) => void) => Run;
  export declare const repeat: (work: (self: (work: unknown) => void, next: Run) => void) => void;
  export declare const steps: (all: { first: (release: Run) => void }) => void;
`;

const lines = [
  `withQuiet((add) => { add(1); });`,
  `each([1, 2], (n) => n + 1);`,
  `each([() => {}], (f) => f());`,
  `both(() => {}, (call) => call());`,
  `spread((f) => f(), () => {});`,
  `applied((f) => f(), () => {});`,
  `same(() => {})();`,
  // From here on, all of them do something.
  `withLoud((release) => release());`,
  `withLock((release) => release());`,
  `through((release) => release());`,
  `deep((second) => second((fourth) => fourth()));`,
  `each([log], (f) => f());`,
  `both(log, (call) => call());`,
  `some(false, (call) => call());`,
  `spread((f) => f(), log);`,
  `applied((f) => f(), log);`,
  `mixed((one, two) => two(), () => {});`,
  `same(log)();`,
  `keep((release) => release())();`,
  `repeat((_, next) => next());`,
  `steps({ first: (release) => release() });`,
  `withQuiet(() => log());`,
];

test("describes what a library passes to a callback", async () => {
  const names = "withLoud, withQuiet, withLock, through, deep, each, both, some, spread, applied, mixed, same, keep, repeat, steps";
  const repo = createRepo({
    "package.json": { name: "repo", private: true, dependencies: { nested: "1.0.0" } },
    "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, types: [] }, include: ["src"] },
    "src/main.ts": `import { ${names} } from "nested"; const log = () => console.log(1);\n${lines.join("\n")}\n`,
    ...library("nested", "1.0.0", { "index.js": code, "index.d.ts": types }),
  });
  repo.generate("--all");
  const written = repo.read(repo.effectFile("nested"));
  const entryOf = (name: string): string => new RegExp(`^ *"${name}": (.*?),?$`, "m").exec(written)![1]!.replaceAll(/"(\w+)":/g, "$1:");
  expect(["withLoud", "withQuiet", "withLock", "through", "deep", "each", "both", "some", "spread", "applied", "mixed", "same", "keep", "repeat", "steps"].map((name) => `${name}: ${entryOf(name)}`)).toMatchInlineSnapshot(`
    [
      "withLoud: { effects: ["log"], params: { 0: { runs: "now", params: { 0: { effects: ["log"], params: { "*": { runs: "later" } }, returns: "primitive" } } } } }",
      "withQuiet: { effects: [], params: { 0: { runs: "now", params: { 0: { effects: [], params: { "*": { runs: "later" } } } } } } }",
      "withLock: { effects: [{ kind: "mutates", target: { kind: "variable", name: "isLocked", file: "nested/index.js" } }], params: { 0: { runs: "now", params: { 0: { effects: [{ kind: "mutates", target: { kind: "variable", name: "isLocked", file: "nested/index.js" } }], params: { "*": { runs: "later" } }, returns: "primitive" } } } } }",
      "through: { effects: ["log"], params: { 0: { runs: "now", params: { 0: { effects: ["log"], params: { "*": { runs: "later" } }, returns: "primitive" } } } } }",
      "deep: { effects: ["random"], params: { 0: { runs: "now", params: { 0: { effects: ["random"], params: { 0: { runs: "now", params: { 0: { effects: ["random"], params: { "*": { runs: "later" } }, returns: "primitive" } } } } } } } } }",
      "each: { effects: [], params: { 1: { runs: "now" }, "*": { runs: "later" } }, passesOnInside: [0], returns: "primitive" }",
      "both: { effects: [], params: { 0: { runs: "now" }, 1: { runs: "now", params: { 0: { effects: [], params: { "*": { runs: "later" } }, keeps: [0] } } } } }",
      "some: { effects: ["log"], params: { 1: { runs: "now", params: { 0: { effects: ["log"], params: { "*": { runs: "later" } }, returns: "primitive" } } }, "*": { runs: "later" } } }",
      "spread: { effects: [], params: { 0: { runs: "now" }, "*": { runs: "later" } }, passesOn: [1], passesOnInside: [1], rest: 1 }",
      "applied: { effects: [], params: { 0: { runs: "now", inside: { "*": { runs: "now" } } }, "*": { runs: "later" } }, passesOn: [1], passesOnInside: [1], rest: 1 }",
      "mixed: { effects: ["log"], params: { 0: { runs: "now", params: { "*": { effects: ["unknown"] } } }, "*": { runs: "later" } }, passesOn: [1], passesOnInside: [1], rest: 1 }",
      "same: { effects: [], params: { "*": { runs: "later" } }, returns: { param: 0 } }",
      "keep: { effects: [], params: { "*": { runs: "later" } }, returns: { effects: ["log"], params: { "*": { runs: "later" } }, new: true, keeps: [0] } }",
      "repeat: { effects: [], params: { 0: { runs: "now", params: { 0: { effects: ["unknown"], keeps: [0] }, 1: { effects: ["unknown"], keeps: [0] }, "*": { effects: ["unknown"] } } } } }",
      "steps: { effects: ["log"], params: { 0: { runs: "later", inside: { "*": { runs: "now" } } } } }",
    ]
  `);

  const problems = await repo.lint("src/main.ts");
  expect(problems.map((problem) => Number(problem.split(":")[0]) - 2)).toEqual([...lines.keys()].filter((line) => line >= 7));
}, 60_000);
