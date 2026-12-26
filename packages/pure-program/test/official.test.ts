/** `--tsc`, which asks the official TypeScript in the place of tsrs. */
import { expect, test } from "vitest";
import { createRepo, library, type Files, withoutRoot } from "./repo.js";

const isChecker = process.env["CHECKER"] !== undefined;
const { check } = isChecker ? await import("../src/check.js") : { check: undefined };

const run = (root: string, ...args: string[]): { code: number; lines: string[] } => {
  const lines: string[] = [];
  const code = check!(args, root, (text) => lines.push(...text.split("\n")));
  return { code, lines: lines.map((line) => withoutRoot(line, root).replace(/ \([\d.]+ s\)$/, "")) };
};

const files: Files = {
  "src/clock.ts": `export const now = () => Date.now();\n`,
  "src/main.ts": `import { now } from "./clock.js";\nexport const later: string = 1;\n/** @pure */\nexport const f = () => now();\nexport const a = JSON.parse("") as string;\n`,
};

test.runIf(isChecker)("finds the same as with tsrs", () => {
  const { root } = createRepo(files);
  const { code, lines } = run(root, "--tsc");
  expect(lines).toHaveLength(5);
  expect({ code, lines }).toEqual(run(root));
}, 60_000);

test.runIf(isChecker)("generates the same as with tsrs", () => {
  const code = `import { round } from "rounding"; export const add = (a, b) => round(a + b), roll = () => Math.random(), each = (list, f) => list.forEach(f); export class Box { constructor() { this.n = 0; } log() { console.log(this.n); } }`;
  const repo = createRepo({
    "package.json": { name: "app" },
    ...library("math", "1.0.0", { "index.js": code }),
    ...library("rounding", "1.0.0", { "index.js": "export const round = (n) => Math.round(n);" }),
  });
  const effectsWith = (...args: string[]): unknown => {
    const out = `effects-${args.length}`;
    expect(repo.run(["generate", "math", "--out", out, ...args])).toMatchObject({ code: 0 });
    return repo.json(`${out}/index.json`).math;
  };
  const effects = effectsWith();
  expect(effects).toMatchObject({ functions: { roll: { effects: ["random"] } } });
  expect(effectsWith("--tsc")).toEqual(effects);
}, 60_000);
