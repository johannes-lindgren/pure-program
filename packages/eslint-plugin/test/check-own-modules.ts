import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import parser from "@typescript-eslint/parser";
import { Linter } from "eslint";
import ts from "typescript";
import { afterAll, describe, expect, test } from "vitest";
import { browser } from "@pure-program/presets";
import plugin from "../src/index.js";
import { impure, pure, type OwnModule } from "./own-modules.js";

const directory = realpathSync.native(mkdtempSync(join(tmpdir(), "own-modules-")));
afterAll(() => rmSync(directory, { recursive: true }));

const options: ts.CompilerOptions = {
  module: ts.ModuleKind.ESNext,
  moduleResolution: ts.ModuleResolutionKind.Bundler,
  target: ts.ScriptTarget.ES2023,
  lib: ["lib.es2023.d.ts", "lib.dom.d.ts"],
  strict: true,
  allowJs: true,
  types: [],
  noEmit: true,
};

/** Reading the types of JavaScript takes most of the time, so all programs share them. */
const standardFiles = new Map<string, ts.SourceFile | undefined>();
const host = ts.createCompilerHost(options, true);
const read = host.getSourceFile.bind(host);
host.getSourceFile = (name, ...rest) => {
  if (!/\/lib\.[\w.]+\.d\.ts$/.test(name)) return read(name, ...rest);
  if (!standardFiles.has(name)) standardFiles.set(name, read(name, ...rest));
  return standardFiles.get(name);
};

let count = 0;

/** The Rust version reads the files itself. */
const isChecker = process.env["CHECKER"] !== undefined;
const compilerOptions = { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023", "DOM"], strict: true, allowJs: true, types: [], noEmit: true };

const messagesFor = (module: OwnModule): string[] => {
  const files = typeof module === "string" ? { "main.ts": module } : module;
  const root = join(directory, String(count++));
  for (const [path, text] of Object.entries({ ...files, ...(isChecker && { "tsconfig.json": JSON.stringify({ compilerOptions, files: ["main.ts"] }) }) })) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  const main = join(root, "main.ts");
  const config = {
    files: ["**/*.ts"],
    languageOptions: { parser, parserOptions: isChecker ? { project: "./tsconfig.json", tsconfigRootDir: root } : { programs: [ts.createProgram([main], options, host)] } },
    plugins: { "pure-program": plugin },
    rules: { "pure-program/pure-modules": "error" },
    settings: { "pure-program": { effects: { platform: browser } } },
  } as unknown as Linter.Config;
  return new Linter({ cwd: directory }).verify(files["main.ts"]!, [config], main).map(({ message }) => message);
};

/** These run for more than a minute, and Vitest only runs files at the same time. So each file takes a part, from 0. */
export const testPart = (part: number, count: number): void => {
  const partOf = (modules: Record<string, OwnModule>) => Object.entries(modules).filter((_, index) => index % count === part);

  describe("a module of your own that does nothing on import", () => {
    test.each(partOf(pure))("%s", (_, module) => {
      expect(messagesFor(module)).toEqual([]);
    });
  });

  describe("a module of your own that has an effect on import", () => {
    test.each(partOf(impure))("%s", (_, module) => {
      const messages = messagesFor(module);
      expect(messages).not.toEqual([]);
      // Not an error of the parser.
      expect(messages.every((message) => /^(?:Importing this file also |.* runs as soon as th(?:is|e) file is imported, and it )/s.test(message))).toBe(true);
    });
  });
};
