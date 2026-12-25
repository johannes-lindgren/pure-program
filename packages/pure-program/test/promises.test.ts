/** Whether `pure-program generate` tells a function that throws from one that returns a promise that is rejected. */
import { loadConfig, type LibraryEffects } from "@pure-program/analysis";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import { createRepo, library } from "./repo.js";

const REJECTS = { promise: { effects: ["throws"] } };
const NEVER = { promise: { effects: [] } };

/** Name, code, the effects, and what is said about what it returns. */
const functions: [name: string, code: string, effects: unknown[], returns: unknown][] = [
  ["fine", "async () => 1", [], undefined],
  ["rejects", "async () => { throw 1; }", [], REJECTS],
  ["passes", "() => rejects()", [], REJECTS],
  ["throws", "() => { if (flag.on) throw 1; return fine(); }", ["throws"], NEVER],
  ["both", "() => { if (flag.on) throw 1; return rejects(); }", ["throws"], undefined],
  ["caught", "() => rejects().catch(() => 1)", [], undefined],
  ["loses", "() => { rejects(); return fine(); }", ["throws", "unknown"], undefined],
  ["waits", "async (p) => await p", [], REJECTS],
];

const repo = createRepo({
  "package.json": { name: "app", dependencies: { later: "1.0.0" } },
  "tsconfig.json": { compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", strict: true, types: [] }, include: ["src"] },
  "src/main.ts": "",
  ...library("later", "1.0.0", {
    "index.js": `const flag = Object.freeze({ on: Date.length === 3 }); ${functions.map(([name, code]) => `export const ${name} = /** @type {(p: Promise<number>) => Promise<number>} */ (${code});`).join("\n")}`,
    "index.d.ts": functions.map(([name]) => `export declare const ${name}: (p?: Promise<number>) => Promise<number>;`).join("\n"),
  }),
});

describe("generate", () => {
  repo.generate("later");
  const { later } = loadConfig(join(repo.root, "effects/index.ts")).value as Record<"later", LibraryEffects>;
  test.each(functions)("%s: %s", (name, _, effects, returns) => {
    const entry = later.functions![name]!;
    expect(entry.effects).toEqual(effects);
    expect(typeof entry.returns === "object" ? entry.returns.promise && { promise: entry.returns.promise } : undefined).toEqual(returns);
  });

  test("the linter reads the same", async () => {
    const isPure = async (code: string): Promise<boolean> => {
      repo.write({ "src/main.ts": `import * as later from "later"; const need = (/** @pure */ f: () => unknown) => 1; need(${code});` });
      return (await repo.lint("src/main.ts", { effects: { later } }, ".", { "pure-program/require-pure": "error" })).length === 0;
    };
    const tried = (name: string): string => `() => { try { return later.${name}(); } catch { return 1; } }`;
    const caught = (name: string): string => `() => later.${name}().catch(() => 1)`;
    const found: Record<string, boolean[]> = {};
    for (const name of ["fine", "rejects", "throws", "both"]) found[name] = [await isPure(tried(name)), await isPure(caught(name))];
    expect(found).toEqual({ fine: [true, true], rejects: [false, true], throws: [true, false], both: [false, false] });
  });
});
