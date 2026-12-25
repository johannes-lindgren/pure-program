import { mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { readSettings } from "@pure-program/analysis";
import { openProject, type OpenProject } from "@pure-program/typescript/seven";
import { afterAll } from "vitest";
import { checkFile, createPurity, createSelector, ERROR_NAMES, RULE_NAMES, type Problem, type Rules } from "../src/index.js";

const folder = realpathSync(mkdtempSync(join(tmpdir(), "checker-")));
afterAll(() => rmSync(folder, { recursive: true }));
writeFileSync(
  join(folder, "tsconfig.json"),
  JSON.stringify({ compilerOptions: { strict: true, target: "ES2023", module: "ESNext", moduleResolution: "Bundler", jsx: "preserve", lib: ["ES2023"], types: [] }, include: ["*"] }),
);
writeFileSync(join(folder, "main.ts"), "");
writeFileSync(join(folder, "view.tsx"), "");

let last: OpenProject | undefined;

/** What the checker finds in some code, with only these rules. */
export const problemsIn = (code: string, rules: Rules, name = "main.ts"): Problem[] => {
  const fileName = join(folder, name);
  const project = openProject(join(folder, "tsconfig.json"), { [fileName]: code });
  last?.close();
  last = project;
  const purity = createPurity(project.program, readSettings({}, folder), folder);
  const off = Object.fromEntries([...RULE_NAMES].map((rule) => [rule, false]));
  const rulesFor = createSelector([{ rules: { ...off, ...rules } }], folder, purity);
  return checkFile(project.program, project.program.getSourceFile(fileName)!, purity, rulesFor(fileName), ERROR_NAMES);
};

/** The code that one error of the rule `correctness` is about, in the order of the file. */
export const placesIn = (error: string, code: string, name?: string): string[] =>
  problemsIn(code, { correctness: true }, name)
    .filter(({ rule }) => rule === error)
    .map(({ start, end }) => code.slice(start, end));
