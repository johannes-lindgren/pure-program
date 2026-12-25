import { dirname } from "node:path";
import ts from "@pure-program/typescript";
import { codeFilesOf } from "./program-files.js";
import { checkerOf } from "./checker.js";
import { conditionsOf, DEFAULT_TARGET, isEmptyModule, resolveImport, resolveScript, type Target } from "./resolve.js";
import { withoutDeadCode } from "./production.js";
import { ownFilesOf } from "./program-files.js";
import { addTo } from "./syntax.js";

/** A program that reads the JavaScript of a package instead of its declarations. */
interface Library {
  program: ts.Program;
  /** What each of the files in it exports. */
  modules: readonly (ts.Symbol | undefined)[];
  /**
   * The other packages that it uses, with their versions. A package is given by
   * the import that leads to it. For one that is used by another one, that is
   * `"other > package"`.
   */
  dependencies: ReadonlyMap<string, string>;
  /** The files that it read, with their full paths, by the same imports. `"."` stands for the package itself. */
  files: ReadonlyMap<string, readonly string[]>;
}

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

interface LoadOptions {
  options: ts.CompilerOptions;
  /** Among other things, this says whether to leave out what only runs in development. */
  target: Target;
  /** How many packages an import may lead through, starting with that of the files. */
  maxDepth: number;
  /** Files that were read already. Programs can share them. */
  getSourceFile(name: string, read: () => ts.SourceFile | undefined): ts.SourceFile | undefined;
}

/** A module that is left out for browsers is an empty object. */
const emptyFile = (name: string): ts.SourceFile => ts.createSourceFile(name, "module.exports = {};", ts.ScriptTarget.ESNext, true);

/**
 * For TypeScript, a file without any import or export shares its variables with
 * all other files, and `const navigator = { ... }` in there would be the one of
 * the browser. But in a package, every file is a module of its own.
 */
const asModule = (file: ts.SourceFile): ts.SourceFile =>
  ts.isExternalModule(file) ? file : ts.createSourceFile(file.fileName, `${file.text}\nexport {};`, { languageVersion: file.languageVersion, impliedNodeFormat: file.impliedNodeFormat }, true);

const knowsModules = Number.parseInt(ts.versionMajorMinor) >= 7;

const isScript = (file: ts.SourceFile): boolean =>
  !file.isDeclarationFile && installedAt(file.fileName) !== undefined && !file.fileName.endsWith(".json") && !ts.isExternalModule(file) && (file as { commonJsModuleIndicator?: unknown }).commonJsModuleIndicator === undefined;

/** What some browsers have, but TypeScript does not know. */
const MORE_OF_BROWSER = `
interface NavigatorUABrandVersion { readonly brand: string; readonly version: string }
interface NavigatorUAData { readonly brands: readonly NavigatorUABrandVersion[]; readonly mobile: boolean; readonly platform: string }
interface Navigator { readonly userAgentData?: NavigatorUAData }
`;

/** The files of a program by the package that they are in, without the types of JavaScript itself. */
const filesIn = (program: ts.Program, own: readonly string[], pathTo: (folder: string | undefined) => readonly string[]): Map<string, string[]> => {
  const standard = dirname(ts.getDefaultLibFilePath({})).replaceAll("\\", "/");
  const found = new Map<string, string[]>();
  for (const { fileName } of ownFilesOf(program)) {
    if (own.includes(fileName) || isEmptyModule(fileName) || (fileName.endsWith(".d.ts") && dirname(fileName) === standard)) continue;
    addTo(found, pathTo(installedAt(fileName)).join(" > ") || ".", fileName);
  }
  return found;
};

/** Reads the JavaScript of a package, starting with these files. */
export const loadLibrary = (fileNames: readonly string[], { options, target, maxDepth, getSourceFile }: LoadOptions, code = ""): Library => {
  const host = ts.createCompilerHost(options);
  const readOriginal = host.getSourceFile.bind(host);
  const readFile = (...args: Parameters<typeof readOriginal>): ts.SourceFile | undefined => {
    const file = readOriginal(...args);
    if (!file || installedAt(file.fileName) === undefined || !/\.[cm]?js$/.test(file.fileName)) return file;
    const live = withoutDeadCode(file, args[1], target.productionOnly);
    return /\b(require|module|exports)\b/.test(file.text) ? live : asModule(live);
  };
  const [first = ""] = fileNames;
  // TypeScript gives access to a CommonJS module only through an import.
  const entryName = `${first}.entry.js`;
  const imports = fileNames.map((name, index) => `import * as module${index} from ${JSON.stringify(name)};\n`);
  const entry = ts.createSourceFile(entryName, imports.join("") + code, ts.ScriptTarget.ESNext, true);
  const browserName = `${first}.browser.d.ts`;
  const browser = ts.createSourceFile(browserName, MORE_OF_BROWSER, ts.ScriptTarget.ESNext, true);
  host.getSourceFile = (name, ...rest) => (name === entryName ? entry : name === browserName ? browser : isEmptyModule(name) ? emptyFile(name) : getSourceFile(name, () => readFile(name, ...rest)));

  const start = installedAt(first);
  const packages = new Map([[start, { depth: start === undefined ? 0 : 1, path: [] as string[] }]]);
  const dependencies = new Map<string, string>();
  host.resolveModuleNameLiterals = (literals, fromFile, _, options, file) =>
    literals.map((literal) => {
      const mode = ts.getModeForUsageLocation(file, literal, options);
      const resolvedModule = resolveScript(literal.text, fromFile, options, host, mode);
      const found = { resolvedModule };
      const from = packages.get(installedAt(fromFile));
      if (!resolvedModule || !from) return found;
      const to = installedAt(resolvedModule.resolvedFileName);
      if (to === undefined || to === installedAt(fromFile)) return found;
      const depth = from.depth + 1;
      if (depth > maxDepth) return { resolvedModule: undefined };
      if (!packages.has(to)) {
        const path = [...from.path, literal.text];
        packages.set(to, { depth, path });
        dependencies.set(path.join(" > "), packageIdOf(resolvedModule).version ?? "");
      }
      return found;
    });

  // Version 7 knows which files are CommonJS modules as soon as it has read them.
  if (knowsModules) {
    const readKnown = host.getSourceFile;
    const modules = new Map<string, ts.SourceFile>();
    host.getSourceFile = (name, ...rest) => {
      const file = readKnown(name, ...rest);
      if (!file || !isScript(file)) return file;
      if (!modules.has(name)) modules.set(name, asModule(file));
      return modules.get(name);
    };
  }
  let program = ts.createProgram([entryName, browserName], options, host);
  // Version 6 knows it after this.
  program.getTypeChecker();
  const scripts = new Map(codeFilesOf(program).filter(isScript).map((file) => [file.fileName, asModule(file)]));
  if (scripts.size > 0) {
    const readKnown = host.getSourceFile;
    host.getSourceFile = (name, ...rest) => {
      const file = readKnown(name, ...rest);
      return (file && scripts.get(file.fileName)) ?? file;
    };
    program = ts.createProgram([entryName, browserName], options, host);
  }
  const checker = program.getTypeChecker();
  const modules = entry.statements.slice(0, fileNames.length).map((statement) => (ts.isImportDeclaration(statement) ? checker.getSymbolAtLocation(statement.moduleSpecifier) : undefined));
  return { program, modules, dependencies, files: filesIn(program, [entryName, browserName], (folder) => packages.get(folder)?.path ?? []) };
};

/**
 * Finds the JavaScript behind type declarations.
 *
 * TypeScript only reads the declarations of a package. So for each package that
 * is asked about, this creates a second program, that reads the JavaScript.
 */
export const createLibrarySources = (main: ts.Program, maxDepth: number, target = DEFAULT_TARGET): LibrarySources => {
  const mainChecker = checkerOf(main);
  const libraries = new Map<string, { program: ts.Program; module: ts.Symbol } | undefined>();
  const files = new Map<string, ts.SourceFile | undefined>();
  const options = libraryOptions(target, main.getCompilerOptions());

  // This saves reading the standard library again.
  const getSourceFile: LoadOptions["getSourceFile"] = (name, read) => {
    if (!files.has(name)) files.set(name, main.getSourceFile(name) ?? read());
    return files.get(name);
  };

  const load = (fileName: string): { program: ts.Program; module: ts.Symbol } | undefined => {
    if (!libraries.has(fileName)) {
      const isAllowed = installedAt(fileName) === undefined || maxDepth > 0;
      const { program, modules } = isAllowed ? loadLibrary([fileName], { options, target, maxDepth, getSourceFile }) : {};
      const [module] = modules ?? [];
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
