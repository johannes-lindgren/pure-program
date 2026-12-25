/**
 * Stands in for ESLint, so that the same tests run with the checker of
 * `pure-program check` and TypeScript 7. See `vitest.ts`. It only has what the tests use.
 */
import { join, resolve } from "node:path";
import { readFileSync } from "node:fs";
import { openProject } from "@pure-program/typescript/seven";
import { readSettings } from "@pure-program/analysis";
import { checkFile, createPurity, createSelector, ERROR_NAMES, RULE_NAMES } from "@pure-program/checker";
import { runChecker } from "@pure-program/checker/native";
import type ts from "typescript";

interface Config {
  languageOptions?: { parserOptions?: { project?: string; tsconfigRootDir?: string; programs?: ts.Program[] } };
  rules: Record<string, string | [string, ...unknown[]]>;
  settings?: Record<string, unknown>;
}

const NAMED = /\[id\.name=(?:'(\w+)'|\/((?:\\.|[^/])+)\/)\]/;
const WRAPPERS = /callee\.name=\/\^\(\?:([\w|]+)\)\$\//;

/** What a selector of ESLint is for the checker, which goes by name instead. */
const optionsFor = (code: string, { selector, ...others }: { selector: string }): object => {
  if (selector === ":function" || selector.includes("MethodDefinition")) return others;
  if (/^(?:VariableDeclarator > :function$|ExportNamedDeclaration )/.test(selector)) {
    const names = [...code.matchAll(/export const (\w+) = (?:async )?\(/g)].map(([, name]) => name);
    return { ...others, functions: new RegExp(`^(?:${names.join("|")})$`) };
  }
  const [, name, pattern] = NAMED.exec(selector) ?? [];
  if (name === undefined && pattern === undefined) return { ...others, functions: selector };
  const wrappers = WRAPPERS.exec(selector)?.[1]?.split("|");
  return { ...others, functions: name === undefined ? new RegExp(pattern!) : new RegExp(`^${name}$`), ...(wrappers && { wrappers }) };
};

/** It stays open until the next one is, so that TypeScript does not read all files again. */
let last: { close(): void } | undefined;

export const check = (code: string, fileName: string, config: Config, cwd: string): { message: string; ruleId: string; line: number }[] => {
  const { project = "./tsconfig.json", tsconfigRootDir = cwd, programs } = config.languageOptions?.parserOptions ?? {};
  const named = Object.entries(config.rules).map(([key, value]) => {
    const name = key.slice(key.lastIndexOf("/") + 1);
    const options = Array.isArray(value) ? (value.slice(1) as { selector: string }[]).map((each) => optionsFor(code, each)) : [];
    return [name, name === "allowed-effects" ? options : true];
  });
  const off = Object.fromEntries([...RULE_NAMES].map((name) => [name, false]));
  const chosen = [{ rules: { ...off, ...Object.fromEntries(named) } }];
  if (process.env["CHECKER"] === "rust") {
    const input = { folder: cwd, config: { settings: readSettings(config.settings ?? {}, cwd), check: chosen, folder: cwd }, texts: { [fileName]: code }, files: [fileName] };
    const result = runChecker([resolve(tsconfigRootDir, project), "--json"], input, "pipe");
    if (result.code === 2) throw new Error(result.output);
    const problems = JSON.parse(result.output) as { message: string; rule: string; line: number }[];
    return problems.map(({ message, rule, line }) => ({ message: message.replace(/ So does code at \d+ other places?\.$/, ""), ruleId: rule, line }));
  }
  const opened = programs ? undefined : openProject(resolve(tsconfigRootDir, project), { [fileName]: code });
  last?.close();
  last = opened;
  const program = opened?.program ?? programs![0]!;
  const settings = readSettings(config.settings ?? {}, cwd);
  const purity = createPurity(program, settings, cwd);
  const rules = createSelector(chosen, cwd, purity)(fileName);
  const file = program.getSourceFile(fileName);
  if (!file) throw new Error(`${fileName} is not in the project`);
  const seen = new Set<string>();
  // As with ESLint, a library without effects is one problem in a file.
  const isFirst = ({ library }: { library?: string }): boolean => library === undefined || (!seen.has(library) && !!seen.add(library));
  return checkFile(program, file, purity, rules, ERROR_NAMES).filter(isFirst).map(({ message, rule, start }) => ({ message, ruleId: rule, line: code.slice(0, start).split("\n").length }));
};

const only = (config: Config | Config[]): Config => (Array.isArray(config) ? Object.assign({}, ...config) as Config : config);

export class Linter {
  constructor(private readonly options: { cwd: string }) {}
  verify(code: string, config: Config | Config[], fileName: string): { message: string; ruleId: string; line: number }[] {
    return check(code, resolve(this.options.cwd, fileName), only(config), this.options.cwd);
  }
}

export class ESLint {
  constructor(private readonly options: { cwd: string; overrideConfig: Config }) {}
  async lintFiles(name: string): Promise<{ messages: { message: string }[] }[]> {
    const { cwd, overrideConfig } = this.options;
    const fileName = join(cwd, name);
    return [{ messages: check(readFileSync(fileName, "utf8"), fileName, only(overrideConfig), cwd) }];
  }
}
