/** Finds what the parameters of functions are called in the types of a library, so that a `.d.pts` file is easier to read. */
import { resolve } from "node:path";
import ts from "@pure-program/typescript";
import { ownFilesOf } from "./program-files.js";
import type { Names } from "./dpts.js";
import { createFinder, parameterTypes, partsOf, signaturesOf } from "./shape.js";
import { packageOf } from "./trust.js";

/** Import paths are looked up from the first folder that has them. Without types, there are no names. */
export const createNames = (paths: readonly string[], folders: readonly string[]): ((path: string, name: string) => Names | undefined) => {
  const options: ts.CompilerOptions = { target: ts.ScriptTarget.ESNext, module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler, jsx: ts.JsxEmit.Preserve, strict: true, noEmit: true, types: [] };
  const typesOf = (path: string): string | undefined => {
    for (const folder of folders) {
      // This can be a file of the project.
      if (/\.[cm]?tsx?$/.test(path) && ts.sys.fileExists(resolve(folder, path))) return resolve(folder, path);
      const found = ts.resolveModuleName(path, resolve(folder, "index.ts"), options, ts.sys).resolvedModule?.resolvedFileName;
      if (found !== undefined && /\.[cm]?tsx?$/.test(found)) return found;
    }
    return undefined;
  };
  const files = new Map(paths.flatMap((path) => (path === "globals" || path.includes("*") ? [] : [[path, typesOf(path)] as const])));
  const program = ts.createProgram([...files.values()].filter((name) => name !== undefined), options);
  const checker = program.getTypeChecker();

  const finders = new Map(
    [...files].map(([path, fileName]) => {
      const file = fileName === undefined ? undefined : program.getSourceFile(fileName);
      const packageName = file && packageOf(file.fileName);
      const all = (): ts.SourceFile[] => (packageName === undefined ? [] : ownFilesOf(program, (name) => packageOf(name) === packageName).filter(({ isDeclarationFile }) => isDeclarationFile));
      return [path, file && createFinder(checker, checker.getSymbolAtLocation(file), all)];
    }),
  );
  return (path, name) => {
    const types = finders.get(path)?.(name.split("."));
    return types && namesIn(checker, types);
  };
};

const namesIn = (checker: ts.TypeChecker, types: readonly ts.Type[]): Names => {
  const parts = types.flatMap((type) => partsOf(checker, type));
  const signatures = parts.flatMap((type) => signaturesOf(checker, type));
  // Of several overloads, the longest one says most.
  const [longest] = signatures.map((signature) => signature.getParameters().map(({ name }) => name)).sort((a, b) => b.length - a.length);
  const inTypes = (types: readonly ts.Type[] | undefined): Names | undefined => (types && types.length > 0 ? namesIn(checker, types) : undefined);
  return {
    parameters: longest ?? [],
    parameter: (index) => inTypes(parameterTypes(checker, signatures, index)),
    returned: () => inTypes(signatures.map((signature) => signature.getReturnType()).flatMap((type) => [type, checker.getAwaitedType(type) ?? type])),
    inside: (name) => inTypes(parts.flatMap((type) => checker.getPropertyOfType(type, name) ?? []).map((property) => checker.getTypeOfSymbol(property))),
  };
};
