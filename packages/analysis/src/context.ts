/** Finds things in a TypeScript program, and in the JavaScript of the packages it uses. */
import { dirname } from "node:path";
import { isAction, type Effect } from "@pure-program/core";
import ts from "typescript";
import { checkerOf } from "./checker.js";
import { createEffectFiles, entryIn, type EffectFiles, type Written } from "./effect-files.js";
import type { FunctionEffects, ImportEffects } from "./effects.js";
import { createLibrarySources, installedAt, type LibrarySources } from "./library-source.js";
import { targetOf } from "./resolve.js";
import { symbolOf, unwrap } from "./syntax.js";
import { isImportListed, isListed, packageOf, placeOf, type FunctionList, type Settings } from "./trust.js";
import { isVueFile, readVueFile, resolveVueFile } from "./vue.js";

/** What is needed to find out which function is called. */
export interface Context {
  program: ts.Program;
  checker: ts.TypeChecker;
  settings: Settings;
  /** Whether the expression refers to one of these functions. */
  refersTo(expression: ts.Expression, functions: FunctionList): boolean;
  /** Looks for an imported value in the JavaScript of its package. */
  findInLibrary(expression: ts.Expression): { context: Context; symbol: ts.Symbol } | undefined;
  /** Finds the module that an import leads to, if that is code that can be followed. */
  findModule(specifier: ts.StringLiteral): ts.SourceFile | undefined;
  /**
   * What a person wrote in the settings about a function, or the constructor of a
   * class. It counts even if the code is there, unless the version is another one.
   */
  findWritten(expression: ts.Expression): FunctionEffects | undefined;
  /** The same by the name of the type of a function, for one that is not exported, such as `Dispatch` for the state setters of React. */
  findWrittenByType(expression: ts.Expression): FunctionEffects | undefined;
  /** The same for a function that is imported under this name. */
  findWrittenFor(specifier: string, name: string, fromFile: string): FunctionEffects | undefined;
  /** What the effect file of a package says about a function, or the constructor of a class. */
  findEffects(expression: ts.Expression): FunctionEffects | undefined;
  /** What a person wrote about importing something. */
  findWrittenImport(specifier: ts.StringLiteral, module?: ts.SourceFile): ImportEffects | undefined;
  /** What the effect file says about importing the package. */
  findImportEffects(specifier: ts.StringLiteral): readonly Effect[] | undefined;
  /** The names of the hidden functions with an effect, such as `toString`, that it leaves behind but does not run. */
  hiddenInImport(specifier: ts.StringLiteral): readonly string[];
  /** The same for the import that a value comes from. */
  hiddenIn(expression: ts.Expression): readonly string[];
  /** Why it is not known what an import, or a function of a package, does. It is text to go after "which". */
  problemOf(node: ts.Expression): string | undefined;
  /** The context for a file, which can be a file of a package. */
  contextOf(file: ts.SourceFile): Context;
}

export const createContext = (program: ts.Program, settings: Settings = { root: program.getCurrentDirectory() }): Context => {
  const checker = checkerOf(program);
  const { maxDependencyDepth = 0 } = settings;
  const target = targetOf(settings);
  const libraries = createLibrarySources(program, maxDependencyDepth, target);
  const effectFiles = createEffectFiles(program.getCompilerOptions(), settings.root, settings.effects ?? [], maxDependencyDepth > 0, target);
  const libraryContexts = new Map<ts.Program, Context>();
  const vueFiles = new Map<string, ts.SourceFile>();

  const libraryContext = (library: ts.Program): Context => {
    let context = libraryContexts.get(library);
    if (!context) {
      const checker = checkerOf(library);
      context = {
        program: library,
        checker,
        settings,
        refersTo: (expression, functions) => isSymbolListed(checker, expression, functions),
        // Its imports already lead to JavaScript.
        findInLibrary: () => undefined,
        findModule: (specifier) => {
          const fileName = libraries.resolveInLibrary(specifier.text, specifier.getSourceFile().fileName);
          return fileName === undefined ? undefined : library.getSourceFile(fileName);
        },
        ...lookUpEffects(library, libraries, effectFiles, settings),
        contextOf,
      };
      libraryContexts.set(library, context);
    }
    return context;
  };

  const contextOf = (file: ts.SourceFile): Context => {
    if (program.getSourceFile(file.fileName) === file) return main;
    for (const [library, context] of libraryContexts) {
      if (library.getSourceFile(file.fileName) === file) return context;
    }
    return main;
  };

  const main: Context = {
    program,
    checker,
    settings,
    refersTo: (expression, functions) => {
      if (Object.keys(functions).length === 0) return false;
      if (isSymbolListed(checker, expression, functions)) return true;
      // A package can pass on functions of another one, as `vue` does.
      const reference = libraries.referenceTo(unwrap(expression));
      return reference !== undefined && isImportListed(reference.specifier, reference.path, functions);
    },
    ...lookUpEffects(program, libraries, effectFiles, settings),
    findInLibrary: (expression) => {
      const reference = libraries.referenceTo(unwrap(expression));
      if (!reference || effectFiles.isUnusable(reference.specifier, reference.fromFile)) return undefined;
      const found = libraries.find(unwrap(expression));
      return found && { context: libraryContext(found.program), symbol: found.symbol };
    },
    findModule: (specifier) => {
      const fromFile = specifier.getSourceFile().fileName;
      if (isVueFile(specifier.text)) {
        const fileName = resolveVueFile(specifier.text, fromFile, program.getCompilerOptions());
        if (fileName === undefined) return undefined;
        const file = vueFiles.get(fileName) ?? readVueFile(fileName);
        vueFiles.set(fileName, file);
        return file;
      }
      const { resolvedModule } = ts.resolveModuleName(specifier.text, fromFile, program.getCompilerOptions(), ts.sys);
      const file = resolvedModule && program.getSourceFile(resolvedModule.resolvedFileName);
      if (file && !file.isDeclarationFile) return file;
      if (libraries.isLibrary(specifier.text, fromFile) && effectFiles.isUnusable(specifier.text, fromFile)) return undefined;
      const library = libraries.findModule(specifier.text, fromFile);
      if (!library) return undefined;
      libraryContext(library.program);
      return library.file;
    },
    contextOf,
  };
  return main;
};

/** Looks up what an import leads to in the effect files. That works in the same way for a file of the project and of a package. */
const lookUpEffects = (
  program: ts.Program,
  libraries: LibrarySources,
  effectFiles: EffectFiles,
  settings: Settings,
): Pick<Context, "findEffects" | "findWritten" | "findWrittenByType" | "findWrittenFor" | "findWrittenImport" | "findImportEffects" | "hiddenInImport" | "hiddenIn" | "problemOf"> => {
  const checker = checkerOf(program);

  const isFromLibrary = (specifier: ts.StringLiteral): boolean => {
    const fromFile = specifier.getSourceFile().fileName;
    // Part of a package can be imported with a path, from inside that package.
    return !/^[./]/.test(specifier.text) && libraries.isLibrary(specifier.text, fromFile);
  };

  /** For a method, the class or interface that its object has as its type, and where that is from. */
  const classOf = (expression: ts.Expression): { symbol: ts.Symbol; packageName: string } | undefined => {
    if (!ts.isPropertyAccessExpression(expression)) return undefined;
    const { symbol } = checker.getTypeAtLocation(expression.expression);
    const [declaration] = symbol?.declarations ?? [];
    if (!symbol || !declaration || !(ts.isClassLike(declaration) || ts.isInterfaceDeclaration(declaration))) return undefined;
    const { fileName } = declaration.getSourceFile();
    const packageName = declaration.getSourceFile().isDeclarationFile ? packageOf(fileName) : undefined;
    return packageName === undefined || program.isSourceFileDefaultLibrary(declaration.getSourceFile()) ? undefined : { symbol, packageName };
  };

  /** A class can have another name in its file than the one that it is exported with. */
  const methodOf = (expression: ts.PropertyAccessExpression): FunctionEffects | undefined => {
    const found = classOf(expression);
    if (!found) return undefined;
    const fromFile = expression.getSourceFile().fileName;
    for (const { specifier, library } of effectFiles.entryPointsOf(found.packageName, fromFile)) {
      const exported = exportsOf(specifier, fromFile).find((symbol) => withoutAlias(symbol) === found.symbol);
      const entry = exported && entryIn(library, [exported.name, expression.name.text]);
      if (entry) return entry;
    }
    return undefined;
  };

  const modules = new Map<string, ts.Symbol | undefined>();
  const moduleOf = (specifier: string, fromFile: string): ts.Symbol | undefined => {
    const key = `${dirname(fromFile)}\n${specifier}`;
    if (!modules.has(key)) {
      const { resolvedModule } = ts.resolveModuleName(specifier, fromFile, program.getCompilerOptions(), ts.sys);
      const file = resolvedModule && program.getSourceFile(resolvedModule.resolvedFileName);
      modules.set(key, file && checker.getSymbolAtLocation(file));
    }
    return modules.get(key);
  };
  const exportsOf = (specifier: string, fromFile: string): ts.Symbol[] => {
    const module = moduleOf(specifier, fromFile);
    return module ? checker.getExportsOfModule(module) : [];
  };
  const withoutAlias = (symbol: ts.Symbol): ts.Symbol => (symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol);

  const written = new Map<ts.Expression, Written<FunctionEffects> | undefined>();
  const writtenFor = (expression: ts.Expression): Written<FunctionEffects> | undefined => {
    if (!settings.effects?.length) return undefined;
    const node = unwrap(expression);
    if (!ts.isIdentifier(node) && !ts.isPropertyAccessExpression(node)) return undefined;
    if (!written.has(node)) written.set(node, findWritten(node));
    return written.get(node);
  };

  const findWritten = (node: ts.Identifier | ts.PropertyAccessExpression): Written<FunctionEffects> | undefined => {
    const fromFile = node.getSourceFile().fileName;
    const reference = libraries.referenceTo(node, checker);
    if (reference) {
      const { specifier, path } = reference;
      const name = path.join(".") || "default";
      // `import x from "x"` gives everything that a CommonJS module exports.
      const isWhole = path[0] === "default" && path.length > 1 && moduleOf(specifier, reference.fromFile)?.exports?.has(ts.InternalSymbolName.ExportEquals);
      const found = effectFiles.writtenFor(reference, [name, ...(isWhole ? [path.slice(1).join(".")] : [])]);
      if (found) return found;
    }

    const symbol = symbolOf(checker, node);
    const place = symbol && placeOf(checker, symbol);
    if (!place) return undefined;
    // An import path has functions of its own, but a method goes by the name of its class.
    const [name = ""] = place.names;
    if (reference && !name.includes(".")) return undefined;
    // `set` alone could be a method of any class.
    const names = name.includes(".") ? [name, ...suffixesOf(name)] : place.names;
    return effectFiles.writtenAt(place, names, fromFile, (specifier) => exportsOf(specifier, fromFile).some((exported) => withoutAlias(exported).name === name.split(".")[0]));
  };

  return {
    findWritten: (expression) => writtenFor(expression)?.entry,
    findWrittenByType: (expression) => {
      const { aliasSymbol } = checker.getTypeAtLocation(expression);
      const place = aliasSymbol && placeOf(checker, aliasSymbol);
      if (!place) return undefined;
      const { fileName } = expression.getSourceFile();
      // `React.Dispatch` can be listed as `Dispatch`.
      const names = new Set(place.names.flatMap((name) => [name, name.split(".").at(-1)!]));
      return effectFiles.writtenAt(place, [...names], fileName, (specifier) => exportsOf(specifier, fileName).some((exported) => withoutAlias(exported) === aliasSymbol))?.entry;
    },
    findWrittenFor: (specifier, name, fromFile) => effectFiles.writtenFor({ specifier, fromFile, path: [name] }, [name])?.entry,
    findWrittenImport: (specifier, module) => effectFiles.writtenForImport(specifier.text, specifier.getSourceFile().fileName, module?.fileName)?.entry,
    findEffects: (expression) => {
      const node = unwrap(expression);
      const reference = libraries.referenceTo(node, checker);
      const entry = reference && effectFiles.find(reference);
      return entry ?? (ts.isPropertyAccessExpression(node) ? methodOf(node) : undefined);
    },
    findImportEffects: (specifier) => (isFromLibrary(specifier) ? effectFiles.findImport(specifier.text, specifier.getSourceFile().fileName) : undefined),
    hiddenInImport: (specifier) => (isFromLibrary(specifier) ? effectFiles.hiddenIn(specifier.text, specifier.getSourceFile().fileName) : []),
    hiddenIn: (expression) => {
      const reference = libraries.referenceTo(unwrap(expression), checker);
      return reference ? effectFiles.hiddenIn(reference.specifier, reference.fromFile) : [];
    },
    problemOf: (node) => {
      const { fileName } = node.getSourceFile();
      const own = ts.isStringLiteral(node) ? effectFiles.writtenForImport(node.text, fileName) : writtenFor(node);
      if (own) return problemIn(own);
      if (ts.isStringLiteral(node)) return isFromLibrary(node) ? effectFiles.problemOf(node.text, fileName) : undefined;
      const expression = unwrap(node);
      const reference = libraries.referenceTo(expression, checker);
      if (reference) return effectFiles.problemOf(reference.specifier, reference.fromFile, reference.path);
      const found = classOf(expression);
      if (!found || !ts.isPropertyAccessExpression(expression) || installedAt(found.symbol.declarations![0]!.getSourceFile().fileName) === undefined) return undefined;
      return effectFiles.problemOf(found.packageName, fileName, [found.symbol.name, expression.name.text]);
    },
  };
};

/** What is wrong with an entry of a person, in words that go after "which". */
const problemIn = ({ entry: { effects }, installed }: Written<FunctionEffects | ImportEffects>): string | undefined => {
  if (installed !== undefined) return `was reviewed for another version than ${installed}: check its entry in \`effects\` of the config`;
  if (effects.some((effect) => effect !== "unknown" && isAction(effect))) return "has side effects, according to `effects` in the config";
  return effects.includes("unknown") ? "is marked as unknown in `effects` of the config" : undefined;
};

/** `Color.hex` for `chroma.Color.hex`, but not `hex`, which could be anything. */
const suffixesOf = (name: string): string[] => {
  const parts = name.split(".");
  return parts.slice(2).map((_, index) => parts.slice(index + 1).join("."));
};

const isSymbolListed = (checker: ts.TypeChecker, expression: ts.Expression, functions: FunctionList): boolean => {
  const node = unwrap(expression);
  if (!ts.isIdentifier(node) && !ts.isPropertyAccessExpression(node)) return false;
  const symbol = symbolOf(checker, node);
  return symbol !== undefined && isListed(checker, symbol, functions);
};
