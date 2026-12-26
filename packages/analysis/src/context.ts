/** Finds things in a TypeScript program, and in the JavaScript of the packages it uses. */
import { dirname } from "node:path";
import { isAction, type Effect } from "@pure-program/core";
import ts from "@pure-program/typescript";
import { originOf } from "./builtins.js";
import { checkerOf } from "./checker.js";
import { createEffectFiles, entryIn, type EffectFiles, type Problem, type Written } from "./effect-files.js";
import { createDescriber } from "./describe-function.js";
import { complete, effectsOfEntry, type FunctionEffects, type ImportEffects, type WrittenEffects } from "./effects.js";
import { createLibrarySources, installedAt, type LibrarySources } from "./library-source.js";
import { resolveImport, targetOf } from "./resolve.js";
import { valueInCode } from "./callees.js";
import { bodyOf, symbolOf, unwrap } from "./syntax.js";
import { GLOBALS, isImportListed, isListed, packageOf, placeOf, settingsFor, type FunctionList, type ProjectSettings, type Settings } from "./trust.js";
import { isVueFile, readVueFile, resolveVueFile } from "./vue.js";

/** What is needed to find out which function is called. */
export interface Context {
  program: ts.Program;
  checker: ts.TypeChecker;
  settings: ProjectSettings;
  /** Whether the expression refers to one of these functions. */
  refersTo(expression: ts.Expression, functions: FunctionList): boolean;
  /** Looks for an imported value in the JavaScript of its package. */
  findInLibrary(expression: ts.Expression): { context: Context; symbol: ts.Symbol } | undefined;
  /** Finds the module that an import leads to, if that is code that can be followed. */
  findModule(specifier: ts.StringLiteral): ts.SourceFile | undefined;
  /**
   * What a person wrote in the settings about a function, or the constructor of a
   * class. It counts even if the code is there, unless the version is another one.
   * What it leaves out is filled in, or unknown.
   */
  findWritten(expression: ts.Expression): FunctionEffects | undefined;
  /** The same by the name of the type of a function, for one that is not exported, such as `Dispatch` for the state setters of React. */
  findWrittenByType(expression: ts.Expression): FunctionEffects | undefined;
  /** The same for a function that is imported under this name. */
  findWrittenFor(specifier: string, name: string, fromFile: string): FunctionEffects | undefined;
  /** What the function does that JSX stands for, according to the settings. Undefined if nothing says that. */
  findJsx(node: ts.Node): FunctionEffects | undefined;
  /** What the effect file of a package says about a function, or the constructor of a class. */
  findEffects(expression: ts.Expression): FunctionEffects | undefined;
  /** What a person wrote about importing something. */
  findWrittenImport(specifier: ts.StringLiteral, module?: ts.SourceFile): ImportEffects | undefined;
  /** What the effect file says about importing the package. */
  findImportEffects(specifier: ts.StringLiteral): readonly Effect[] | undefined;
  /** The names of the hidden functions with an effect, such as `toString`, that the import that a value comes from leaves behind but does not run. */
  hiddenIn(expression: ts.Expression): readonly string[];
  /** Why an import has the effect, or why it is not known what an import, or a function of a package, does. It is text to go after "which". */
  problemOf(node: ts.Expression, effect?: Effect): Problem | undefined;
  /** The context for a file, which can be a file of a package. */
  contextOf(file: ts.SourceFile): Context;
}

export const createContext = (program: ts.Program, all: Settings = { root: program.getCurrentDirectory() }): Context => {
  const settings = settingsFor(all, program.getCompilerOptions()["configFilePath"] as string | undefined);
  const checker = checkerOf(program);
  const target = targetOf(settings);
  const libraries = createLibrarySources(program, target);
  const effectFiles = createEffectFiles(program.getCompilerOptions(), settings.root, settings.effects ?? [], target);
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
        ...lookUpEffects(library, libraries, effectFiles, settings, () => context!),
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
    ...lookUpEffects(program, libraries, effectFiles, settings, () => main),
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
        const script = program.getSourceFile(`${fileName}.ts`) ?? program.getSourceFile(`${fileName}.tsx`);
        if (script) return script;
        const file = vueFiles.get(fileName) ?? readVueFile(fileName);
        vueFiles.set(fileName, file);
        return file;
      }
      const resolvedModule = resolveImport(specifier.text, fromFile, program);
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

/** Compilers call this function of the module for JSX, and `jsxs` or `jsxDEV`, which do the same. */
const JSX = "jsx";

/** Looks up what an import leads to in the effect files. That works in the same way for a file of the project and of a package. */
const lookUpEffects = (
  program: ts.Program,
  libraries: LibrarySources,
  effectFiles: EffectFiles,
  settings: ProjectSettings,
  contextOfProgram: () => Context,
): Pick<Context, "findEffects" | "findJsx" | "findWritten" | "findWrittenByType" | "findWrittenFor" | "findWrittenImport" | "findImportEffects" | "hiddenIn" | "problemOf"> => {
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
      const resolvedModule = resolveImport(specifier, fromFile, program);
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

  const findEffects = (expression: ts.Expression): FunctionEffects | undefined => {
    const node = unwrap(expression);
    const reference = libraries.referenceTo(node, checker);
    const entry = reference && effectFiles.find(reference);
    return entry ?? (ts.isPropertyAccessExpression(node) ? methodOf(node) : undefined);
  };

  let describer: ReturnType<typeof createDescriber> | undefined;
  /** What was found for a function that a person wrote about: in an effect file, or in its code. */
  const madeFor = (node: ts.Identifier | ts.PropertyAccessExpression): FunctionEffects | undefined => {
    const made = findEffects(node);
    if (made) return made;
    const context = contextOfProgram();
    if (context.hiddenIn(node).length > 0) return undefined;
    const { targets, captured } = valueInCode(context, node);
    if (captured.length > 0 || !targets.every((target) => target.kind === "function" && bodyOf(target.declaration))) return undefined;
    describer ??= createDescriber(context);
    return describer.describeValue(targets);
  };

  /** Fills in what an entry leaves out. */
  const completeWith = ([first, ...others]: readonly Written<WrittenEffects>[], findMade: () => FunctionEffects | undefined, specifier?: string): Written<FunctionEffects> | undefined => {
    if (!first) return undefined;
    const made = findMade();
    const other = others.filter(({ installed }) => installed === undefined).reduceRight<FunctionEffects | undefined>((made, { entry }) => complete(entry, made).entry, made);
    const { entry, missing } = complete(first.entry, other);
    return { ...first, entry, ...(missing.length > 0 && { missing, toGenerate: made ? undefined : specifier }) };
  };

  const hasGlobals = settings.effects?.some((layer) => Object.hasOwn(layer, GLOBALS)) ?? false;
  const written = new Map<ts.Expression, Written<FunctionEffects> | undefined>();
  const writtenFor = (expression: ts.Expression): Written<FunctionEffects> | undefined => {
    if (!settings.effects?.length) return undefined;
    const node = unwrap(expression);
    if (!ts.isIdentifier(node) && !ts.isPropertyAccessExpression(node)) return undefined;
    if (!written.has(node)) {
      const { all, specifier } = findWritten(node);
      // Its own code can call it. Nothing is known about it then.
      written.set(node, completeWith(all, () => undefined));
      written.set(node, completeWith(all, () => madeFor(node), specifier));
    }
    return written.get(node);
  };

  const findWritten = (node: ts.Identifier | ts.PropertyAccessExpression): { all: readonly Written<WrittenEffects>[]; specifier?: string } => {
    const fromFile = node.getSourceFile().fileName;
    const reference = libraries.referenceTo(node, checker);
    if (reference) {
      const { specifier, path } = reference;
      const name = path.join(".") || "default";
      // `import x from "x"` gives everything that a CommonJS module exports.
      const isWhole = path[0] === "default" && path.length > 1 && moduleOf(specifier, reference.fromFile)?.exports?.has(ts.InternalSymbolName.ExportEquals);
      const found = effectFiles.writtenFor(reference, [name, ...(isWhole ? [path.slice(1).join(".")] : [])]);
      if (found.length > 0) return { all: found, specifier };
    }

    if (hasGlobals && !reference) {
      const name = globalNameIn(checker, node)?.join(".");
      const found = name ? effectFiles.writtenAt({ fileName: GLOBALS }, [name], fromFile, () => false) : [];
      if (found.length > 0) return { all: found };
    }

    const symbol = symbolOf(checker, node);
    const place = symbol && placeOf(checker, symbol);
    if (!place) return { all: [] };
    // An import path has functions of its own, but a method goes by the name of its class.
    const [name = ""] = place.names;
    if (reference && !name.includes(".")) return { all: [] };
    // `set` alone could be a method of any class.
    const names = name.includes(".") ? [name, ...suffixesOf(name)] : place.names;
    if (hasGlobals && !reference && name.includes(".") && symbol.declarations?.every(({ parent }) => isType(parent) && isGlobalDeclaration(parent))) {
      const found = effectFiles.writtenAt({ fileName: GLOBALS }, [name], fromFile, () => false);
      if (found.length > 0) return { all: found };
    }
    const all = effectFiles.writtenAt(place, names, fromFile, (specifier) => exportsOf(specifier, fromFile).some((exported) => withoutAlias(exported).name === name.split(".")[0]));
    return { all, ...(place.packageName !== undefined && { specifier: place.packageName }) };
  };

  const findWrittenFor: Context["findWrittenFor"] = (specifier, name, fromFile) => {
    const reference = { specifier, fromFile, path: [name] };
    return completeWith(effectFiles.writtenFor(reference, [name]), () => effectFiles.find(reference))?.entry;
  };
  /** By folder, since each can have another version of a package. */
  const jsxIn = new Map<string, FunctionEffects | undefined>();

  return {
    findWritten: (expression) => writtenFor(expression)?.entry,
    findWrittenByType: (expression) => {
      const { aliasSymbol } = checker.getTypeAtLocation(expression);
      const place = aliasSymbol && placeOf(checker, aliasSymbol);
      if (!place) return undefined;
      const { fileName } = expression.getSourceFile();
      // `React.Dispatch` can be listed as `Dispatch`.
      const names = new Set(place.names.flatMap((name) => [name, name.split(".").at(-1)!]));
      return completeWith(effectFiles.writtenAt(place, [...names], fileName, (specifier) => exportsOf(specifier, fileName).some((exported) => withoutAlias(exported) === aliasSymbol)), () => undefined)?.entry;
    },
    findWrittenFor,
    findJsx: (node) => {
      const { jsx } = settings;
      const { fileName } = node.getSourceFile();
      if (jsx === undefined) return undefined;
      const folder = dirname(fileName);
      if (!jsxIn.has(folder)) jsxIn.set(folder, findWrittenFor(jsx, JSX, fileName) ?? effectFiles.find({ specifier: jsx, fromFile: fileName, path: [JSX] }));
      return jsxIn.get(folder);
    },
    findWrittenImport: (specifier, module) => effectFiles.writtenForImport(specifier.text, specifier.getSourceFile().fileName, module?.fileName)?.entry,
    findEffects,
    findImportEffects: (specifier) => (isFromLibrary(specifier) ? effectFiles.findImport(specifier.text, specifier.getSourceFile().fileName) : undefined),
    hiddenIn: (expression) => {
      const reference = libraries.referenceTo(unwrap(expression), checker);
      return reference ? effectFiles.hiddenIn(reference.specifier, reference.fromFile) : [];
    },
    problemOf: (node, effect) => {
      const { fileName } = node.getSourceFile();
      const own = ts.isStringLiteral(node) ? effectFiles.writtenForImport(node.text, fileName) : writtenFor(node);
      if (own) {
        const text = problemIn(own);
        return text === undefined ? undefined : { text };
      }
      if (ts.isStringLiteral(node)) return isFromLibrary(node) ? effectFiles.problemOf(node.text, fileName, { effect }) : undefined;
      const expression = unwrap(node);
      const reference = libraries.referenceTo(expression, checker);
      if (reference) return effectFiles.problemOf(reference.specifier, reference.fromFile, { path: reference.path });
      const found = classOf(expression);
      const [declaration] = found?.symbol.declarations ?? [];
      if (!found || !declaration || !ts.isPropertyAccessExpression(expression) || installedAt(declaration.getSourceFile().fileName) === undefined) return undefined;
      // No package has the functions of a platform, only types for them.
      if (originOf(program, declaration)) return undefined;
      return effectFiles.problemOf(found.packageName, fileName, { path: [found.symbol.name, expression.name.text] });
    },
  };
};

/** What is wrong with an entry of a person, in words that go after "which". */
const problemIn = ({ entry, installed, missing = [], toGenerate }: Written<FunctionEffects | ImportEffects>): string | undefined => {
  const effects = effectsOfEntry(entry);
  if (installed !== undefined) return `was reviewed for another version than ${installed}: check its entry in \`effects\` of the config`;
  if (missing.length > 0) return `has an entry in \`effects\` of the config that does not say ${missing.map((field) => `\`${field}\``).join(", ")}: add that${toGenerate === undefined ? "" : `, or run \`pure-program generate ${toGenerate}\``}`;
  if (effects.some((effect) => effect !== "unknown" && isAction(effect))) return "has side effects, according to `effects` in the config";
  return effects.includes("unknown") ? "is marked as unknown in `effects` of the config" : undefined;
};

/** `["analytics", "track"]` for `analytics.track` and `window.analytics.track`, if that is declared as a global variable. */
const globalNameIn = (checker: ts.TypeChecker, node: ts.Expression): readonly string[] | undefined => {
  if (ts.isPropertyAccessExpression(node)) {
    const object = globalNameIn(checker, unwrap(node.expression));
    return object && [...object, node.name.text];
  }
  if (!ts.isIdentifier(node)) return undefined;
  const symbol = symbolOf(checker, node);
  if (!symbol || !(symbol.declarations ?? []).every(isGlobalDeclaration)) return undefined;
  // No declaration has `globalThis`.
  return /^(?:globalThis|self|window)$/.test(node.text) ? [] : symbol.declarations ? [node.text] : undefined;
};

/** Whether it only says that a global variable exists, as in `declare const analytics: Analytics`. */
const isGlobalDeclaration = (declaration: ts.Declaration): boolean => {
  const file = declaration.getSourceFile();
  const isInGlobal = ts.findAncestor(declaration, (node) => ts.isModuleDeclaration(node) && ts.isIdentifier(node.name) && node.name.text === "global") !== undefined;
  if (isInGlobal) return true;
  const isDeclared = file.isDeclarationFile || (ts.getCombinedModifierFlags(declaration) & ts.ModifierFlags.Ambient) !== 0;
  const isInside = ts.findAncestor(declaration, (node) => (ts.isModuleDeclaration(node) && ts.isStringLiteral(node.name)) || (node !== declaration && ts.isFunctionLike(node))) !== undefined;
  return isDeclared && !isInside && !ts.isExternalModule(file);
};

const isType = (node: ts.Node): node is ts.ClassLikeDeclaration | ts.InterfaceDeclaration => ts.isClassLike(node) || ts.isInterfaceDeclaration(node);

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
