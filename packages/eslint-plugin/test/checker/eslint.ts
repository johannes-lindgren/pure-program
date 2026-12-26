/**
 * Stands in for ESLint, so that the same tests run with the checker of
 * `pure-program check` and TypeScript 7. See `vitest.ts`. It only has what the tests use.
 */
import { join, resolve } from "node:path";
import { readFileSync } from "node:fs";
import { readSettings } from "@pure-program/analysis";
import { runChecker, TYPESCRIPT_OPTIONS } from "@pure-program/checker";

interface Config {
  languageOptions?: { parserOptions?: { project?: string; tsconfigRootDir?: string } };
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

/** The rules that ESLint does not run in these tests. */
const OFF = { "allowed-effects": false, "require-pure": false, "forbidden-effects": false, correctness: false };

export const check = (code: string, fileName: string, config: Config, cwd: string): { message: string; ruleId: string; line: number }[] => {
  const { project = "./tsconfig.json", tsconfigRootDir = cwd } = config.languageOptions?.parserOptions ?? {};
  const named = Object.entries(config.rules).map(([key, value]) => {
    const name = key.slice(key.lastIndexOf("/") + 1);
    if (name === "pure-modules") return [name, (Array.isArray(value) && value[1]) || true];
    const options = Array.isArray(value) ? (value.slice(1) as { selector: string }[]).map((each) => optionsFor(code, each)) : [];
    return [name, name === "allowed-effects" ? options : true];
  });
  const chosen = [{ rules: { ...OFF, ...Object.fromEntries(named) } }];
  const input = { folder: cwd, config: { settings: readSettings(config.settings ?? {}, cwd), check: chosen, folder: cwd }, texts: { [fileName]: code }, files: [fileName], isForLinter: true };
  const result = runChecker([resolve(tsconfigRootDir, project)], input, "pipe");
  if (result.code === 2) throw new Error(result.output);
  const { problems } = JSON.parse(result.output) as { problems: { message: string; rule: string; line: number }[] };
  // ESLint leaves out the drive of Windows.
  return problems.filter(({ rule }) => rule !== TYPESCRIPT_OPTIONS).map(({ message, rule, line }) => ({ message: message.replace(/ So does code at \d+ other places?\.$/, "").replace(/\([A-Z]:\//g, "("), ruleId: rule, line }));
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
