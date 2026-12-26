/** `util.inherits`, in the code of a project. In the code of packages, that is tested in `packages/checker`. */
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import parser from "@typescript-eslint/parser";
import { Linter } from "eslint";
import ts from "typescript";
import { expect, test } from "vitest";
import { node } from "@pure-program/presets";
import plugin from "../src/index.js";

const directory = dirname(fileURLToPath(import.meta.url));
const file = join(directory, "node-classes.ts");
const options: ts.CompilerOptions = {
  module: ts.ModuleKind.ESNext,
  moduleResolution: ts.ModuleResolutionKind.Bundler,
  target: ts.ScriptTarget.ES2023,
  lib: ["lib.es2023.d.ts"],
  types: ["node"],
  skipLibCheck: true,
  noEmit: true,
};
const host = ts.createCompilerHost(options, true);
const { getSourceFile, fileExists } = host;

const messagesFor = (body: string): string[] => {
  const code = `import { inherits } from "node:util"; import { EventEmitter } from "node:events"; ${body} export {};`;
  host.fileExists = (name) => name === file || fileExists.call(host, name);
  host.getSourceFile = (name, ...rest) => (name === file ? ts.createSourceFile(name, code, ts.ScriptTarget.ES2023, true) : getSourceFile.call(host, name, ...rest));
  const config = {
    files: ["**/*.ts"],
    languageOptions: { parser, parserOptions: { programs: [ts.createProgram([file], options, host)] } },
    plugins: { "pure-program": plugin },
    rules: { "pure-program/pure-modules": "error" },
    settings: { "pure-program": { effects: { platform: node } } },
  } as unknown as Linter.Config;
  return new Linter({ cwd: directory }).verify(code, [config], file).map(({ message }) => message);
};

test.each([
  "function C() {} inherits(C, EventEmitter);",
  "function C() {} inherits(C, EventEmitter); C.prototype.go = () => 1;",
  "class P { get size() { return 1; } } class C {} inherits(C, P);",
])("does nothing: %s", (body) => expect(messagesFor(body)).toEqual([]));

test.each([
  "function C() {} C.prototype = Array.prototype; inherits(C, EventEmitter);",
  "inherits(Array, EventEmitter);",
  "const f = (C: any) => inherits(C, EventEmitter); f(Object.create(Array));",
  "class P { get size() { console.log(1); return 1; } } class C {} inherits(C, P); (new C() as P).size;",
  "class P { set size(value: number) { console.log(value); } } class C {} inherits(C, P); (C.prototype as P).size = 1;",
])("has an effect: %s", (body) => {
  const messages = messagesFor(body);
  expect(messages).not.toEqual([]);
  expect(messages.every((message) => /^(?:Importing this file also |.* runs as soon as th(?:is|e) file is imported, and it )/s.test(message))).toBe(true);
});
