/** The rules about correctness. What each of them finds is tested in `crates/correctness`. */
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { ESLint } from "eslint";
import { afterAll, describe, expect, test, vi } from "vitest";
import plugin from "../src/index.js";

const folders: string[] = [];
afterAll(() => {
  for (const folder of folders) rmSync(folder, { recursive: true });
});

const compilerOptions = {
  module: "ESNext",
  moduleResolution: "Bundler",
  target: "ES2023",
  lib: ["ES2023"],
  types: [],
  strict: true,
  noUncheckedIndexedAccess: true,
  exactOptionalPropertyTypes: true,
  noImplicitReturns: true,
  noImplicitOverride: true,
  noFallthroughCasesInSwitch: true,
  allowUnreachableCode: false,
  allowUnusedLabels: false,
};

const { resolve } = createRequire(import.meta.url);
const url = (path: string): string => JSON.stringify(pathToFileURL(path).href);
const config = `
import plugin from ${url(join(import.meta.dirname, "../dist/index.js"))};
import * as parser from ${url(resolve("@typescript-eslint/parser"))};
export default [{ files: ["**/*.ts"], languageOptions: { parser }, plugins: { "pure-program": plugin }, ...plugin.configs.correctness }];
`;

const createApp = (files: Record<string, string>) => {
  const root = realpathSync.native(mkdtempSync(join(tmpdir(), "correctness-")));
  folders.push(root);
  const write = (path: string, text: string): void => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  };
  const all = { "eslint.config.mjs": config, "tsconfig.json": JSON.stringify({ compilerOptions, include: ["src"] }), ...files };
  for (const [path, text] of Object.entries(all)) write(path, text);

  const said = (results: ESLint.LintResult[]): string[] =>
    results.flatMap(({ filePath, messages }) => messages.map(({ ruleId, line, column }) => `${filePath.slice(root.length + 1).replaceAll("\\", "/")}:${line}:${column} ${ruleId}`));
  return {
    write,
    lint: async (options: ESLint.Options = {}): Promise<string[]> => said(await new ESLint({ cwd: root, ...options }).lintFiles(".")),
    lintText: async (path: string, text: string): Promise<string[]> => said(await new ESLint({ cwd: root }).lintText(text, { filePath: join(root, path) })),
  };
};

const later = `export const later = async (): Promise<void> => {};\n`;
const floating = `import { later } from "./later.js";\nlater();\n`;

// The checker of the command has these errors itself.
describe.runIf(process.env["CHECKER"] === undefined)("correctness", () => {
  test("has a rule for each error, and turns all of them on", () => {
    const source = readFileSync(join(import.meta.dirname, "../../../crates/correctness/src/lib.rs"), "utf8");
    const [, list = ""] = /NAMES: &\[&str\] = &\[([^\]]*)\]/.exec(source) ?? [];
    const names = [...list.matchAll(/"([\w-]+)"/g)].map(([, name]) => name);
    expect(names.length).toBeGreaterThan(30);
    const { rules: _, ...others } = plugin;
    const expected = [...names, "typescript-options"].map((name) => `pure-program/${name}`);
    for (const { rules } of Object.values(others.configs)) expect(Object.keys(rules)).toEqual(expect.arrayContaining(expected));
    expect(Object.keys(plugin.rules)).toEqual(expect.arrayContaining([...names, "typescript-options"]));
  });

  test.each([1, 2])("checks all files, with %i threads", async (threads) => {
    const app = createApp({
      "src/later.ts": later,
      "src/a.ts": floating,
      "src/b.ts": `\uFEFF\r\nexport const b = (value: any) => value!;\n`,
      "src/c.ts": `// eslint-disable-next-line pure-program/no-any\nexport type C = any;\n`,
    });
    expect((await app.lint({ concurrency: threads })).sort()).toEqual([
      "src/a.ts:2:1 pure-program/no-floating-promises",
      "src/b.ts:2:26 pure-program/no-any",
      "src/b.ts:2:34 pure-program/no-non-null",
    ]);
    // The threads leave nothing behind.
    const left = (): string[] => readdirSync(tmpdir()).filter((name) => name.startsWith("pure-program-") && name.endsWith(`-${process.pid}`));
    await vi.waitFor(() => expect(left()).toEqual([]));
  });

  test("turns off one error", async () => {
    const app = createApp({ "src/a.ts": `export const a = (value: any) => value!;\n` });
    const found = await app.lint({ overrideConfig: { rules: { "pure-program/no-any": "off" } } });
    expect(found).toEqual(["src/a.ts:1:34 pure-program/no-non-null"]);
  });

  test("sees what is not saved, and what changed in other files", async () => {
    const app = createApp({ "src/later.ts": later, "src/a.ts": floating, "src/b.ts": "export const b = 1;\n" });
    const problem = ["src/a.ts:2:1 pure-program/no-floating-promises"];
    expect(await app.lint()).toEqual(problem);
    expect(await app.lintText("src/a.ts", `\n${floating}`)).toEqual(["src/a.ts:3:1 pure-program/no-floating-promises"]);
    expect(await app.lintText("src/a.ts", floating.replace("later();", "await later();"))).toEqual([]);
    app.write("src/later.ts", `export const later = (): void => {};\n`);
    expect(await app.lint()).toEqual([]);
    app.write("src/later.ts", later);
    expect(await app.lint()).toEqual(problem);
  });

  test("tells what is wrong with the project", async () => {
    const { strict: _, noImplicitReturns: __, ...others } = compilerOptions;
    const app = createApp({
      "tsconfig.json": JSON.stringify({ compilerOptions: others, include: ["src"] }),
      "src/a.ts": "export const a = 1;\n",
      "src/types.d.ts": "declare const types: any;\n",
      "src/b.ts": "export const b = 1;\n",
      "tool.ts": "export const tool = 1;\n",
    });
    expect(await app.lint()).toEqual(["src/a.ts:1:1 pure-program/typescript-options", "src/b.ts:1:1 pure-program/typescript-options", "tool.ts:1:1 pure-program/await-thenable"]);
  });
});
