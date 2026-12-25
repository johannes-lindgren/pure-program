/** Finds the files that imports lead to. */
import { dirname } from "node:path";
import type ts from "typescript";
import * as ast from "typescript7/ast";
import { ModuleKind, type ModuleResolver } from "typescript7/sync";
import { sessionFor } from "./session.js";
import { system } from "./system.js";

/** What was found before. Files can come and go, so its owner decides how long that counts. */
interface Cache {
  resolver?: ModuleResolver;
  found: Map<string, { resolvedModule: ts.ResolvedModuleFull | undefined }>;
}

export const createModuleResolutionCache = (): Cache => ({ found: new Map() });

export const resolveModuleName = (
  specifier: string,
  fromFile: string,
  options: ts.CompilerOptions,
  host: ts.ModuleResolutionHost,
  cache: Cache = createModuleResolutionCache(),
  _redirect?: unknown,
  mode?: ts.ResolutionMode,
): { resolvedModule: ts.ResolvedModuleFull | undefined } => {
  const folder = dirname(system.resolvePath(fromFile));
  const key = `${folder}\n${specifier}\n${mode ?? ""}`;
  let result = cache.found.get(key);
  if (!result) {
    const api = sessionFor(host);
    cache.resolver ??= api.createModuleResolver(toOptions(options));
    const { resolvedModule } = cache.resolver.resolveModuleName(specifier, folder, mode as number | undefined);
    result = { resolvedModule: resolvedModule as unknown as ts.ResolvedModuleFull | undefined };
    cache.found.set(key, result);
  }
  return result;
};

/** `import` and `require` can lead to different files. */
export const getModeForUsageLocation = (_file: unknown, usage: ast.Node): ts.ResolutionMode => {
  const { parent } = usage;
  const isRequire = (ast.isCallExpression(parent) && parent.expression.kind !== ast.SyntaxKind.ImportKeyword) || ast.isExternalModuleReference(parent);
  return (isRequire ? ModuleKind.CommonJS : ModuleKind.ESNext) as number;
};

/** Leaves out what was put there by version 6 or by a config file, and is no option. */
export const toOptions = ({ configFilePath: _, configFile: __, ...options }: ts.CompilerOptions): Record<string, unknown> => options;
