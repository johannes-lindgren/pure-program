import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll } from "vitest";
import { runChecker, type Rules } from "../src/index.js";

export interface Problem {
  rule: string;
  message: string;
  start: number;
  end: number;
}

const folder = realpathSync(mkdtempSync(join(tmpdir(), "checker-")));
afterAll(() => rmSync(folder, { recursive: true }));
writeFileSync(
  join(folder, "tsconfig.json"),
  JSON.stringify({ compilerOptions: { strict: true, target: "ES2023", module: "ESNext", moduleResolution: "Bundler", jsx: "preserve", lib: ["ES2023"], types: [] }, include: ["*"] }),
);
writeFileSync(join(folder, "main.ts"), "");
writeFileSync(join(folder, "view.tsx"), "");

const OFF: Rules = { "allowed-effects": false, "require-pure": false, correctness: false };

/** What the checker finds in some code, with only these rules. */
export const problemsIn = (code: string, rules: Rules, name = "main.ts"): Problem[] => {
  const file = join(folder, name);
  const config = { settings: {}, check: [{ rules: { ...OFF, ...rules } }], folder };
  const { code: exit, output } = runChecker(["--json"], { folder, config, texts: { [file]: code }, files: [file] }, "pipe");
  if (exit === 2) throw new Error(output);
  return JSON.parse(output) as Problem[];
};

/** The code that one error of the rule `correctness` is about, in the order of the file. */
export const placesIn = (error: string, code: string, name?: string): string[] =>
  problemsIn(code, { correctness: true }, name)
    .filter(({ rule }) => rule === error)
    .map(({ start, end }) => code.slice(start, end));
