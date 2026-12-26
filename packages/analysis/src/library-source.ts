import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname } from "node:path";
import ts from "@pure-program/typescript";
import { checkerOf } from "./checker.js";
import { ENVIRONMENT_FOLDER, type EnvironmentNames } from "./environments.js";
import { conditionsOf, DEFAULT_TARGET, isEmptyModule, resolveImport, resolveScript, type Target } from "./resolve.js";

/** What an expression refers to in a package: `["sortBy"]`, or `["default", "sortBy"]`. */
export interface Reference {
  specifier: string;
  fromFile: string;
  path: string[];
}

export interface LibrarySources {
  /** The value in the package's JavaScript that an imported name refers to. */
  find(expression: ts.Expression): { program: ts.Program; symbol: ts.Symbol } | undefined;
  /** Finds out which import an expression comes from. It can be in a file of the project or of a package. */
  referenceTo(expression: ts.Expression, checker?: ts.TypeChecker): Reference | undefined;
  /** The JavaScript that runs when a file of the project imports a package. */
  findModule(specifier: string, fromFile: string): { program: ts.Program; file: ts.SourceFile } | undefined;
  /** The file that an import in a package leads to. */
  resolveInLibrary(specifier: string, fromFile: string): string | undefined;
  /** Whether an import leads to a package. */
  isLibrary(specifier: string, fromFile: string): boolean;
}

/** How to find the JavaScript of a package. Some have other files for production than for development. */
export const libraryOptions = (target: Target = DEFAULT_TARGET, { lib, target: language }: ts.CompilerOptions = {}): ts.CompilerOptions => {
  const options: ts.CompilerOptions & { noDtsResolution: boolean } = {
    allowJs: true,
    customConditions: conditionsOf(target),
    // TypeScript counts files here, not packages.
    maxNodeModuleJsDepth: 1_000,
    module: ts.ModuleKind.ESNext,
    moduleResolution: ts.ModuleResolutionKind.Bundler,
    noEmit: true,
    types: [],
    ...(lib && { lib }),
    ...(language !== undefined && { target: language }),
    // Not a public option. Without it, imports lead to declarations again.
    noDtsResolution: true,
  };
  return options;
};

/** Where a package is installed. Undefined for code that is not from npm. */
export const installedAt = (fileName: string): string | undefined => /^.*\/node_modules\/(?:@[^/]+\/)?[^/]+/s.exec(fileName)?.[0];

/** Finds the JavaScript that an import leads to, and the package that it is in. */
export const findLibrary = (specifier: string, fromFile: string, options: ts.CompilerOptions): ts.ResolvedModuleFull | undefined =>
  resolveScript(specifier, fromFile, options);

/**
 * The name and version of the package that an import leads to. TypeScript looks in
 * the nearest `package.json`, but a folder inside a package can have one without a
 * version, as `fp-ts/function` does.
 */
export const packageIdOf = ({ resolvedFileName, packageId }: ts.ResolvedModuleFull): { name?: string; version?: string } => {
  const folder = installedAt(resolvedFileName.replaceAll("\\", "/"));
  if (folder === undefined) return packageId ?? {};
  const { config = {} } = ts.readConfigFile(`${folder}/package.json`, ts.sys.readFile) as { config?: { name?: string; version?: string } };
  return config;
};

/** A module that is left out for browsers is an empty object. */
const emptyFile = (name: string): ts.SourceFile => ts.createSourceFile(name, "module.exports = {};", ts.ScriptTarget.ESNext, true);

/** What some browsers have, but TypeScript does not know. */
const MORE_OF_BROWSER = `
interface NavigatorUABrandVersion { readonly brand: string; readonly version: string }
interface NavigatorUAData { readonly brands: readonly NavigatorUABrandVersion[]; readonly mobile: boolean; readonly platform: string }
interface Navigator { readonly userAgentData?: NavigatorUAData }
`;

/** The types of what Node.js and Cloudflare Workers have, for code that comes without types. */
const readTypes = createRequire(import.meta.url);
const typesOf = (fileName: string, environment: EnvironmentNames): Map<string, ts.SourceFile> =>
  new Map(
    environment
      .filter((name) => name !== "browser")
      .map((name) => {
        const own = `${fileName}${ENVIRONMENT_FOLDER}${name}.d.ts`;
        return [own, ts.createSourceFile(own, readFileSync(readTypes.resolve(`@pure-program/builtins/${name}.d.ts`), "utf8"), ts.ScriptTarget.ESNext, true)];
      }),
  );

type GetSourceFile = (name: string, read: () => ts.SourceFile | undefined) => ts.SourceFile | undefined;

/** Reads the JavaScript of a package of the repository, starting with this file, and what that exports. The packages from npm that it uses are left out. */
const loadLinked = (fileName: string, options: ts.CompilerOptions, environment: EnvironmentNames, getSourceFile: GetSourceFile): { program: ts.Program; module: ts.Symbol | undefined } => {
  const host = ts.createCompilerHost(options);
  const readFile = host.getSourceFile.bind(host);
  // TypeScript gives access to a CommonJS module only through an import.
  const entryName = `${fileName}.entry.js`;
  const entry = ts.createSourceFile(entryName, `import * as module from ${JSON.stringify(fileName)};\n`, ts.ScriptTarget.ESNext, true);
  const browserName = `${fileName}.browser.d.ts`;
  const browser = ts.createSourceFile(browserName, MORE_OF_BROWSER, ts.ScriptTarget.ESNext, true);
  const types = typesOf(fileName, environment);
  host.getSourceFile = (name, ...rest) => types.get(name) ?? (name === entryName ? entry : name === browserName ? browser : isEmptyModule(name) ? emptyFile(name) : getSourceFile(name, () => readFile(name, ...rest)));
  host.resolveModuleNameLiterals = (literals, fromFile, _, options, file) =>
    literals.map((literal) => {
      const resolvedModule = resolveScript(literal.text, fromFile, options, host, ts.getModeForUsageLocation(file, literal, options));
      return { resolvedModule: resolvedModule && installedAt(resolvedModule.resolvedFileName) === undefined ? resolvedModule : undefined };
    });
  const program = ts.createProgram([entryName, browserName, ...types.keys()], options, host);
  const [statement] = entry.statements;
  return { program, module: statement && ts.isImportDeclaration(statement) ? program.getTypeChecker().getSymbolAtLocation(statement.moduleSpecifier) : undefined };
};

/**
 * Finds the JavaScript behind type declarations.
 *
 * TypeScript only reads the declarations of a package. So for each package of the
 * repository that is asked about, this creates a second program, that reads the
 * JavaScript. What packages from npm do is in effect files.
 */
export const createLibrarySources = (main: ts.Program, target = DEFAULT_TARGET): LibrarySources => {
  const mainChecker = checkerOf(main);
  const libraries = new Map<string, { program: ts.Program; module: ts.Symbol } | undefined>();
  const files = new Map<string, ts.SourceFile | undefined>();
  const options = libraryOptions(target, main.getCompilerOptions());

  // This saves reading the standard library again.
  const getSourceFile: GetSourceFile = (name, read) => {
    if (!files.has(name)) files.set(name, main.getSourceFile(name) ?? read());
    return files.get(name);
  };

  const load = (fileName: string): { program: ts.Program; module: ts.Symbol } | undefined => {
    if (!libraries.has(fileName)) {
      const { program, module } = installedAt(fileName) === undefined ? loadLinked(fileName, options, target.environment, getSourceFile) : {};
      libraries.set(fileName, program && module && { program, module });
    }
    return libraries.get(fileName);
  };

  const fileOf = cachedByFolder((specifier, fromFile) => findLibrary(specifier, fromFile, options)?.resolvedFileName);
  const isLibrary = cachedByFolder((specifier, fromFile) => resolveImport(specifier, fromFile, main)?.isExternalLibraryImport === true);
  // Several settings are looked up for the same expression.
  const references = new WeakMap<ts.Expression, { found: Reference | undefined }>();
  const referenceTo = (expression: ts.Expression, checker = mainChecker): Reference | undefined => {
    let reference = references.get(expression);
    if (!reference) {
      reference = { found: findReference(checker, isLibrary, expression) };
      references.set(expression, reference);
    }
    return reference.found;
  };

  return {
    referenceTo,
    findModule: (specifier, fromFile) => {
      const fileName = fileOf(specifier, fromFile);
      const program = fileName !== undefined && /\.[cm]?js$/.test(fileName) ? load(fileName)?.program : undefined;
      const file = program?.getSourceFile(fileName!);
      return program && file && { program, file };
    },
    resolveInLibrary: fileOf,
    isLibrary,
    find: (expression) => {
      const reference = referenceTo(expression);
      if (!reference) return undefined;
      const fileName = fileOf(reference.specifier, reference.fromFile);
      if (fileName === undefined || !/\.[cm]?js$/.test(fileName)) return undefined;
      const library = load(fileName);
      if (!library) return undefined;
      const symbol = memberAt(library.program.getTypeChecker(), library.module, reference.path);
      return symbol && { program: library.program, symbol };
    },
  };
};

/** Looking for a module reads from the disk. An import means the same in all files of a folder. */
const cachedByFolder = <T>(resolve: (specifier: string, fromFile: string) => T) => {
  const known = new Map<string, T>();
  return (specifier: string, fromFile: string): T => {
    const key = `${dirname(fromFile)}\n${specifier}`;
    if (!known.has(key)) known.set(key, resolve(specifier, fromFile));
    return known.get(key)!;
  };
};

const findReference = (
  checker: ts.TypeChecker,
  isLibrary: (specifier: string, fromFile: string) => boolean,
  expression: ts.Expression,
): Reference | undefined => {
  if (ts.isPropertyAccessExpression(expression)) {
    const object = findReference(checker, isLibrary, expression.expression);
    return object && { ...object, path: [...object.path, expression.name.text] };
  }
  if (!ts.isIdentifier(expression)) return undefined;

  let symbol = ts.isShorthandPropertyAssignment(expression.parent)
    ? checker.getShorthandAssignmentValueSymbol(expression.parent)
    : checker.getSymbolAtLocation(expression);
  // The name can pass through other files of the project: `export { x } from "library"`.
  // In JavaScript, it can lead back to itself: `module.exports = f; module.exports.default = f`.
  const seen = new Set<ts.Symbol>();
  while (symbol && symbol.flags & ts.SymbolFlags.Alias && !seen.has(symbol)) {
    seen.add(symbol);
    const [declaration] = symbol.declarations ?? [];
    const imported = declaration && importedBy(declaration);
    if (imported) {
      const fromFile = declaration.getSourceFile().fileName;
      if (isLibrary(imported.specifier, fromFile)) return { ...imported, fromFile };
    }
    symbol = checker.getImmediateAliasedSymbol(symbol);
  }
  return undefined;
};

const importedBy = (declaration: ts.Node): Omit<Reference, "fromFile"> | undefined => {
  const statement = ts.findAncestor(
    declaration,
    (node) => ts.isImportDeclaration(node) || ts.isExportDeclaration(node) || ts.isImportEqualsDeclaration(node),
  );
  if (!statement) return undefined;
  const specifier = ts.isImportEqualsDeclaration(statement)
    ? ts.isExternalModuleReference(statement.moduleReference) && statement.moduleReference.expression
    : statement.moduleSpecifier;
  if (!specifier || !ts.isStringLiteral(specifier)) return undefined;

  if (ts.isImportClause(declaration)) return { specifier: specifier.text, path: ["default"] };
  if (ts.isImportSpecifier(declaration) || ts.isExportSpecifier(declaration)) {
    return { specifier: specifier.text, path: [(declaration.propertyName ?? declaration.name).text] };
  }
  // `import * as x` and `import x = require()`.
  return { specifier: specifier.text, path: [] };
};

const memberAt = (checker: ts.TypeChecker, module: ts.Symbol, path: readonly string[]): ts.Symbol | undefined => {
  const [first, ...rest] = path;
  if (first === undefined) return module;
  const exported =
    checker.getExportsOfModule(module).find(({ name }) => name === first) ??
    // For CommonJS, the default import is what `module.exports` is set to.
    (first === "default" ? module.exports?.get(ts.InternalSymbolName.ExportEquals) : undefined);

  return rest.reduce<ts.Symbol | undefined>((symbol, name) => {
    const target = symbol && withoutAlias(checker, symbol);
    return target && checker.getTypeOfSymbol(target).getProperty(name);
  }, exported && withoutAlias(checker, exported));
};

const withoutAlias = (checker: ts.TypeChecker, symbol: ts.Symbol): ts.Symbol =>
  symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol;
