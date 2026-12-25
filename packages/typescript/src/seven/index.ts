/** TypeScript 7 in the shape of version 6, as far as the analysis uses it. */
import type ts from "typescript";
import * as ast from "typescript7/ast";
import * as api from "typescript7/sync";
import { createCompilerHost, createProgram } from "./program.js";
import { createModuleResolutionCache, getModeForUsageLocation, resolveModuleName, toOptions } from "./resolution.js";
import { session } from "./session.js";
import * as syntax from "./syntax.js";
import { findConfigFile, getDefaultLibFilePath, system } from "./system.js";

const { indexOf: _, ...helpers } = syntax;

const parseConfigFileTextToJson = (fileName: string, text: string): { config?: unknown; error?: unknown } => {
  try {
    // Most have no comments.
    return { config: JSON.parse(text) };
  } catch {
    return session().parseConfigFileTextToJson(fileName, text);
  }
};

const typescript = {
  versionMajorMinor: "7.1",
  ...api,
  ...ast,
  ...helpers,
  SyntaxKind: { ...ast.SyntaxKind, EndOfFileToken: ast.SyntaxKind.EndOfFile },
  Extension: { Ts: ".ts", Tsx: ".tsx", Dts: ".d.ts", Js: ".js", Jsx: ".jsx", Json: ".json", Mjs: ".mjs", Mts: ".mts", Dmts: ".d.mts", Cjs: ".cjs", Cts: ".cts", Dcts: ".d.cts" },
  isParameter: ast.isParameterDeclaration,
  isMethodSignature: ast.isMethodSignatureDeclaration,
  isGetAccessor: ast.isGetAccessorDeclaration,
  isSetAccessor: ast.isSetAccessorDeclaration,
  factory: ast.factory,
  sys: system,
  createProgram,
  createCompilerHost,
  createModuleResolutionCache,
  resolveModuleName,
  getModeForUsageLocation,
  findConfigFile,
  parseConfigFileTextToJson,
  readConfigFile: (fileName: string, readFile: (name: string) => string | undefined) => {
    const text = readFile(fileName);
    return text === undefined ? { error: { messageText: `Cannot read file '${fileName}'.` } } : parseConfigFileTextToJson(fileName, text);
  },
  parseJsonConfigFileContent: (config: unknown, _host: unknown, folder: string) => session().parseJsonConfigFileContent(config, { configDirectory: system.resolvePath(folder) }),
  transpileModule: (text: string, { compilerOptions, fileName }: ts.TranspileOptions) => session().transpileModule(text, { compilerOptions: toOptions(compilerOptions ?? {}), fileName }),
  flattenDiagnosticMessageText: (message: string) => message,
  getDefaultLibFilePath,
};

/** What is missing shows as an error in the tests, which run with both versions. */
export const seven = typescript as unknown as typeof ts;
