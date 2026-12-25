/** Works out what goes into an effect file: what each function that a module exports does. */
import { createAnalyzer, type Effect } from "@pure-program/core";
import { dirname } from "node:path";
import ts from "@pure-program/typescript";
import { codeFilesOf } from "./program-files.js";
import { builtinOf, effectsIn } from "./builtins.js";
import type { Place } from "./catalog.js";
import { calleeOf, calls, changes, evaluate, functionsInside, isCallable, isFunctionType, isRewritten, keyOf, mayBeFunction, overridesOf, passesOn, resultKeyOf, type Target } from "./callees.js";
import { createContext, type Context } from "./context.js";
import { givenAt, insideAt, isAboutArgument, isFunctionValue, isInsideRunAt, isRunAt, parameterAt, toEntry, unite, type DeclaredEffect, type EntryPoint, type FunctionEffects, type FunctionValue, type ImportEffects, type ObjectEffects, type ParameterEffects, type Positions, type ValueEffects } from "./effects.js";
import { escapingFrom } from "./escapes.js";
import { libraryOptions, loadLibrary } from "./library-source.js";
import { isPrimitive, ownersOf } from "./ownership.js";
import { DEFAULT_TARGET } from "./resolve.js";
import { isAsync, argumentsOf, bodyOf, isIndirect, isStandardLibrary, isWithin, returnedBy, type Call, addTo } from "./syntax.js";
import { isGenerator, mayReturnPromise } from "./errors.js";
import { canThrow } from "./throws.js";
import { isOutOfTime, withTimeLimit } from "./time-limit.js";
import type { Settings } from "./trust.js";
import { createImports } from "./library-import.js";
import { isTriggered } from "./triggers.js";
import { createHost } from "./typescript-host.js";

export interface Described {
  /** One for each file that was asked for. */
  entryPoints: EntryPoint[];
  dependencies: Record<string, string>;
  /** The files that were read, with their full paths, by the import that leads to their package. */
  files: ReadonlyMap<string, readonly string[]>;
  /** Whether all functions were checked before the time limit. */
  isComplete: boolean;
}

interface Loaded {
  program: ts.Program;
  modules: readonly (ts.Symbol | undefined)[];
  dependencies?: ReadonlyMap<string, string>;
  files?: ReadonlyMap<string, readonly string[]>;
}

/** Reads the JavaScript of a package from npm, and of the packages that it uses. */
export const describeLibrary = (fileNames: readonly string[], timeLimit: number, target = DEFAULT_TARGET): Described => {
  const files = new Map<string, ts.SourceFile | undefined>();
  const getSourceFile = (name: string, read: () => ts.SourceFile | undefined): ts.SourceFile | undefined => {
    if (!files.has(name)) files.set(name, read());
    return files.get(name);
  };
  const options = libraryOptions(target, { target: ts.ScriptTarget.ESNext });
  // Trust from the settings does not go into the file. It is applied when linting, so that taking it away has an effect.
  return describeModules((code) => loadLibrary(fileNames, { options, target, maxDepth: Infinity, getSourceFile }, code), fileNames, { root: "" }, timeLimit);
};

const standardFiles = new Map<string, ts.SourceFile | undefined>();

/** Reads the types of JavaScript itself only once, for whoever asks about many imports. */
const readOnceIfStandard = (name: string, read: () => ts.SourceFile | undefined): ts.SourceFile | undefined => {
  if (!/\/lib\.[\w.]+\.d\.ts$/.test(name) || dirname(name) !== dirname(ts.getDefaultLibFilePath({}))) return read();
  if (!standardFiles.has(name)) standardFiles.set(name, read());
  return standardFiles.get(name);
};

/** Only what importing a file does, which takes far less time. */
export const describeImport = (fileName: string, timeLimit: number, target = DEFAULT_TARGET): ImportEffects => {
  const options = libraryOptions(target, { target: ts.ScriptTarget.ESNext });
  const { program } = loadLibrary([fileName], { options, target, maxDepth: Infinity, getSourceFile: readOnceIfStandard }, "");
  const file = program.getSourceFile(fileName);
  if (!file) return isUnknown;
  const context = createContext(program, { root: "", readsLibraries: true });
  try {
    return withTimeLimit(file, timeLimit, () => {
      const { effects, hidden } = createImports(context).describe(file);
      return isOutOfTime() ? isUnknown : toEntry<ImportEffects>({ effects, ...(hidden.length > 0 && { hidden }) });
    });
  } finally {
    release(program);
  }
};

/** TypeScript 7 is another process, which has to be told that a program is not needed any more. */
const release = (program: ts.Program): void => (program as { dispose?: () => void }).dispose?.();

/** Reads the source of a package in the repository. */
export const describeSource = (fileNames: readonly string[], projectFiles: readonly string[], options: ts.CompilerOptions, settings: Settings, timeLimit: number): Described => {
  const host = ts.createCompilerHost(options);
  const readFile = host.getSourceFile.bind(host);
  const files = new Map<string, ts.SourceFile | undefined>();
  const entryName = `${fileNames[0]}.entry.ts`;
  const load = (code: string): Loaded => {
    const imports = fileNames.map((name) => `import ${JSON.stringify(name)};\n`);
    const entry = ts.createSourceFile(entryName, imports.join("") + code, ts.ScriptTarget.ESNext, true);
    host.getSourceFile = (name, ...rest) => {
      if (name === entryName) return entry;
      if (!files.has(name)) files.set(name, readFile(name, ...rest));
      return files.get(name);
    };
    const program = ts.createProgram([...new Set([...projectFiles, ...fileNames, entryName])], options, host);
    const checker = program.getTypeChecker();
    const modules = fileNames.map((name) => {
      const file = program.getSourceFile(name);
      return file && checker.getSymbolAtLocation(file);
    });
    return { program, modules };
  };
  return describeModules(load, fileNames, settings, timeLimit);
};

/** Something that a module exports, and the code to call it. */
interface Exported {
  name: string;
  /** Position of the module. */
  module: number;
  code: string;
}

const describeModules = (load: (code: string) => Loaded, fileNames: readonly string[], settings: Settings, timeLimit: number): Described => {
  const first = load("");
  const imports: string[] = [];
  const exported: Exported[] = [];
  const checker = first.program.getTypeChecker();
  const isCommonJs = (module: ts.Symbol | undefined): boolean => module?.exports?.has(ts.InternalSymbolName.ExportEquals) === true;
  for (const [module, symbol] of first.modules.entries()) {
    if (!symbol) continue;
    for (const [index, member] of exportsOf(checker, symbol).entries()) {
      const variable = `value${module}_${index}`;
      imports.push(`import { ${member.name} as ${variable} } from ${JSON.stringify(fileNames[module])};`);
      for (const { name, code } of callsOf(first.program, member.symbol, member.name, variable)) {
        // For `module.exports = { add }`, `add` is an export.
        const own = isCommonJs(symbol) ? name.replace(/^default\./, "") : name;
        if (!exported.some((other) => other.module === module && other.name === own)) exported.push({ name: own, module, code });
      }
    }
  }
  // Calling each function in code of its own lets the analysis treat it as any other call.
  const code = `${imports.join("\n")}\n${exported.map(({ code }) => `(() => ${code});`).join("\n")}\n`;
  const { program, dependencies = new Map<string, string>(), files = new Map<string, string[]>() } = load(code);
  const context = createContext(program, { ...settings, readsLibraries: settings.root === "" });
  const entry = codeFilesOf(program).find(({ fileName }) => fileName === `${fileNames[0]}.entry.js` || fileName === `${fileNames[0]}.entry.ts`)!;
  const callsInEntry = entry.statements.filter(ts.isExpressionStatement).map(({ expression }) => (expression as ts.ParenthesizedExpression).expression as ts.ArrowFunction);

  const describeAll = (): Described => withTimeLimit(entry, timeLimit, () => {
    const describer = createDescriber(context, fileNames.flatMap((fileName) => program.getSourceFile(fileName) ?? []));
    const functions = fileNames.map(() => new Map<string, FunctionEffects>());
    for (const [index, { name, module }] of exported.entries()) {
      const found = functions[module]!;
      const add = (name: string, effects: FunctionEffects): void => {
        const known = found.get(name);
        // A class can have a static method with the same name.
        found.set(name, known ? merge([known, effects]) : effects);
      };
      const { body } = callsInEntry[index]!;
      add(name, describer.describeCall(callsInEntry[index]!, body as Call));
      if (ts.isNewExpression(body)) for (const [method, effects] of describer.describeMethods(body)) add(`${name}.${method}`, effects);
    }
    const entryPoints = fileNames.map((fileName, module): EntryPoint => {
      const file = program.getSourceFile(fileName);
      return {
        import: file ? toEntry(describer.describeImport(file)) : { effects: ["unknown"] },
        ...(isCommonJs(first.modules[module]) && { commonJs: true }),
        functions: Object.fromEntries([...functions[module]!].sort(([a], [b]) => (a < b ? -1 : 1)).map(([name, entry]) => [name, toEntry(entry)])),
      };
    });
    return { entryPoints, dependencies: Object.fromEntries([...dependencies].sort()), files, isComplete: !isOutOfTime() };
  });
  try {
    return describeAll();
  } finally {
    release(first.program);
    release(program);
  }
};

const isName = (name: string): boolean => /^[\p{ID_Start}$_][\p{ID_Continue}$]*$/u.test(name);

const exportsOf = (checker: ts.TypeChecker, module: ts.Symbol): { name: string; symbol: ts.Symbol }[] => {
  const found = checker.getExportsOfModule(module).map((symbol) => ({ name: symbol.name, symbol }));
  const whole = module.exports?.get(ts.InternalSymbolName.ExportEquals);
  const all = whole && !found.some(({ name }) => name === "default") ? [...found, { name: "default", symbol: whole }] : found;
  return all
    .filter(({ name }) => isName(name))
    .map(({ name, symbol }) => ({ name, symbol: symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol }))
    .filter(({ symbol }) => symbol.flags & ts.SymbolFlags.Value || symbol.name === ts.InternalSymbolName.ExportEquals);
};

/** How deep to look for functions in objects that are exported, as in `api.dates.add`. */
const MAX_DEPTH = 3;

/** The calls that show what a value and the functions in it do. */
const callsOf = (program: ts.Program, symbol: ts.Symbol, name: string, code: string, depth = 1): { name: string; code: string }[] => {
  const checker = program.getTypeChecker();
  const type = checker.getTypeOfSymbol(symbol);
  const isClass = type.getConstructSignatures().length > 0 && symbol.declarations?.some(ts.isClassLike) === true;
  // JavaScript does not always tell what is a function.
  const isFunction = isFunctionType(checker, type) || (type.flags & ts.TypeFlags.Any) !== 0;
  const own = isClass || type.getConstructSignatures().length > 0 && !isFunction ? [{ name, code: `new ${code}()` }] : isFunction ? [{ name, code: `${code}()` }] : [];
  if (depth >= MAX_DEPTH || type.flags & (ts.TypeFlags.Any | ts.TypeFlags.StringLike | ts.TypeFlags.NumberLike | ts.TypeFlags.BooleanLike)) return own;
  const parts = checker
    .getPropertiesOfType(type)
    .filter(({ name, declarations = [] }) => isName(name) && name !== "prototype" && declarations.length > 0 && !declarations.some((declaration) => isStandardLibrary(program, declaration)))
    .flatMap((property) => callsOf(program, property, `${name}.${property.name}`, `${code}.${property.name}`, depth + 1));
  // For a CommonJS module, these are exports of their own too.
  return [...own, ...parts];
};

const isUnknown = { effects: ["unknown"] } as const satisfies FunctionEffects;

export const createDescriber = (context: Context, files: readonly ts.SourceFile[]) => {
  const { host, idOf, reachedFrom } = createHost(context);
  const analyzer = createAnalyzer(host);
  const imports = createImports(context);
  /** What the entry points create on import can come from any of their functions. */
  const hidden = new Set(files.flatMap((file) => imports.describe(file).hidden));
  const known = new Map<ts.SignatureDeclaration, FunctionEffects>();
  const entries = new WeakMap<FunctionEffects, FunctionEffects>();
  /** What was found about what they pass to their parameters. */
  const given = new Map<ts.ParameterDeclaration, Positions<ValueEffects>>();
  /** The functions of which the result is being described now. */
  const active = new Set<ts.SignatureDeclaration>();
  const contextFor = (node: ts.Node): Context => context.contextOf(node.getSourceFile());

  const effectsOf = (unit: ts.SignatureDeclaration): readonly Effect[] => {
    const found = findEffects(unit);
    return isHiddenRunBy(unit) ? withUnknown(found) : found;
  };

  /** Whether it could run one of the hidden functions that the import left behind. */
  const isHiddenRunBy = (unit: ts.SignatureDeclaration): boolean => {
    if (hidden.size === 0) return false;
    const triggers = imports.triggersOf(unit);
    return [...hidden].some((name) => isTriggered(name, triggers));
  };

  const findEffects = (unit: ts.SignatureDeclaration): readonly Effect[] => {
    // The caller answers for what it passes: it may be changed or called, which is written down apart from this.
    const effects = new Set(analyzer.effectsOf(idOf(unit, { isCreated: true, isCalled: true, mayChange: true })));
    // An effect file cannot tell that a function is only known for texts and lists of those.
    const context = contextFor(unit);
    if (unit.parameters.some((parameter) => calls(context, unit, resultKeyOf(parameter)))) effects.add("unknown");
    if (effects.has("throws") && losesErrors(context, unit)) effects.add("unknown");
    return [...effects].sort();
  };

  /** Whether an error can come later than the call, and not through a promise that it returns. An effect file cannot tell that, and `try` around the call would seem to be enough. */
  const losesErrors = (context: Context, unit: ts.SignatureDeclaration): boolean =>
    isGenerator(unit) || analyzer.effectsOf(idOf(unit, { isCreated: true, isCalled: true, mayChange: true, isThrowCaught: true, isPromiseCaught: isAsync(unit) || mayReturnPromise(context.checker, unit) })).includes("throws");

  /**
   * Tells errors that are thrown right away apart from a promise that is rejected.
   * If both can happen, or none, `throws` in the list says so.
   */
  const withPromise = (unit: ts.SignatureDeclaration, entry: FunctionEffects): FunctionEffects => {
    const context = contextFor(unit);
    const { returns, ...others } = entry;
    const { promise: _, ...own }: ObjectEffects = typeof returns === "object" ? returns : returns === "new" ? { new: true } : {};
    const value = typeof returns !== "object" || returns.promise === undefined ? returns : Object.keys(own).length > 0 ? own : undefined;
    const plain: FunctionEffects = { ...others, ...(value !== undefined && { returns: value }) };
    if (!entry.effects.includes("throws") || entry.effects.includes("unknown") || isGenerator(unit) || !(isAsync(unit) || mayReturnPromise(context.checker, unit))) return plain;
    const can = (handled: { isThrowCaught?: boolean; isPromiseCaught?: boolean }): boolean => analyzer.effectsOf(idOf(unit, { isCreated: true, isCalled: true, mayChange: true, ...handled })).includes("throws");
    const [throws, rejects] = [can({ isPromiseCaught: true }), can({ isThrowCaught: true })];
    if (throws === rejects) return plain;
    return { ...plain, effects: throws ? entry.effects : entry.effects.filter((effect) => effect !== "throws"), returns: { ...own, promise: { effects: rejects ? ["throws"] : [] } } };
  };

  /** What a function does with its parameters. */
  const placesOf = (declaration: ts.SignatureDeclaration, names: readonly DeclaredEffect[]): FunctionEffects => {
    const context = contextFor(declaration);
    const at = (isMeant: (parameter: ts.ParameterDeclaration) => boolean): Place[] => declaration.parameters.flatMap((parameter, index) => (isMeant(parameter) ? [index] : []));
    const mutates: Place[] = [...at((parameter) => changes(context, declaration, parameter)), ...(changes(context, declaration, declaration) ? ["this" as const] : [])];
    const isInsideCalled = (parameter: ts.ParameterDeclaration): boolean => calls(context, declaration, keyOf(parameter, true));
    const called = at((parameter) => calls(context, declaration, keyOf(parameter, false)) || (parameter.dotDotDotToken !== undefined && isInsideCalled(parameter)));
    const calledInside = at(isInsideCalled);
    const isPassedOn = (parameter: ts.ParameterDeclaration, isInside: boolean): boolean => passesOn(context, declaration, parameter, isInside);
    const passedOn = at((parameter) => isPassedOn(parameter, false) || (parameter.dotDotDotToken !== undefined && isPassedOn(parameter, true)));
    const insidePassedOn = at((parameter) => isPassedOn(parameter, true));
    const rest = declaration.parameters.findIndex(({ dotDotDotToken }) => dotDotDotToken);
    return {
      effects: unite(names, mutates.map((place) => ({ mutates: place })), escapingFrom(context, declaration, reachedFrom(idOf(declaration, { isCreated: true, isCalled: true, mayChange: true })), names.filter((name) => typeof name === "string")).map((place) => ({ escapes: place }))),
      params: paramsOf(called, calledInside, declaration.parameters.length, (place) => givenBy(declaration, declaration.parameters[place]!, passedOn.length + insidePassedOn.length > 0)),
      ...(passedOn.length > 0 && { passesOn: passedOn }),
      ...(insidePassedOn.length > 0 && { passesOnInside: insidePassedOn }),
      ...(rest >= 0 && { rest }),
    };
  };

  const isPlain = (declaration: ts.SignatureDeclaration): boolean =>
    !ts.isConstructorDeclaration(declaration) &&
    !("asteriskToken" in declaration && declaration.asteriskToken) &&
    !(ts.getCombinedModifierFlags(declaration) & ts.ModifierFlags.Async);

  /** What a function passes to one of its parameters when it calls that. Only functions matter. */
  const givenBy = (declaration: ts.SignatureDeclaration, parameter: ts.ParameterDeclaration, isAnyPassedOn: boolean): Positions<ValueEffects> => {
    const known = given.get(parameter);
    if (known) return known;
    // A function can pass itself to its callback, or a function that gets the same callback.
    given.set(parameter, { "*": isUnknownValue });
    const found = findGivenBy(declaration, parameter, isAnyPassedOn);
    given.set(parameter, found);
    return found;
  };

  const findGivenBy = (declaration: ts.SignatureDeclaration, parameter: ts.ParameterDeclaration, isAnyPassedOn: boolean): Positions<ValueEffects> => {
    const context = contextFor(declaration);
    const { checker } = context;
    const isMeant = (expression: ts.Expression): boolean => mayBeFunction(checker, expression) && evaluate(context, expression).targets.some((target) => target.kind === "parameter" && target.declaration === parameter && !target.isInside);
    const found = new Map<string, ValueEffects[]>();
    const add = (place: string, ...values: ValueEffects[]): void => addTo(found, place, ...values);

    const visitCall = (call: Call): void => {
      const { targets } = calleeOf(context, call);
      const args = argumentsOf(call);
      if (targets.some((target) => target.kind === "parameter" && target.declaration === parameter && !target.isInside)) {
        // What comes from the caller is written down apart from this.
        const isFromCaller = (argument: ts.Expression): boolean => {
          const expression = ts.isSpreadElement(argument) ? argument.expression : argument;
          const inside = functionsInside(context, expression);
          return inside.length > 0 && inside.every(({ kind }) => kind === "parameter");
        };
        const spread = args.findIndex(ts.isSpreadElement);
        const isClear = isIndirect(call) ? args.slice(1).every(isFromCaller) : spread < 0 || args.slice(spread).every(isFromCaller);
        if (!isClear && isAnyPassedOn) add("*", isUnknownValue);
        if (isIndirect(call)) return;
        args.slice(0, spread < 0 ? undefined : spread).forEach((argument, index) => {
          if (!mayBeFunction(checker, argument)) return;
          const passed = evaluate(context, argument);
          const all = [...passed.targets, ...passed.captured];
          const isUnclear = all.some(({ kind }) => kind === "unresolved");
          if (isUnclear && !isCallable(checker, argument)) {
            if (isAnyPassedOn) add(`${index}`, isUnknownValue);
          } else if (all.some(({ kind }) => kind !== "parameter" && kind !== "data")) add(`${index}`, ...all.map((target) => resultFor(declaration, target) ?? isUnknownValue));
        });
        return;
      }
      args.forEach((argument, index) => {
        if (ts.isSpreadElement(argument) || !isMeant(argument)) return;
        for (const target of targets) {
          if (target.kind !== "function") continue;
          const next = bodyOf(target.declaration) && !target.isBound && !isIndirect(call) ? target.declaration.parameters[index] : undefined;
          const entry = effectsIn(target.declaration);
          const passed = next ? givenBy(target.declaration, next, isAnyPassedOn) : ((entry && parameterAt(entry, index)?.params) ?? {});
          // The places in it are those of the other function.
          for (const [place, value] of Object.entries(passed) as [string, ValueEffects][]) add(place, dependsOnCall(value) ? isUnknownValue : value);
        }
      });
    };
    const visit = (node: ts.Node): void => {
      if (ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node)) visitCall(node);
      ts.forEachChild(node, visit);
    };
    const body = bodyOf(declaration);
    if (body) visit(body);
    return Object.fromEntries([...found].sort(([a], [b]) => (a < b ? -1 : 1)).map(([place, values]) => [place, mergeValues([...values, ...(place === "*" ? [] : (found.get("*") ?? []))]) ?? isUnknownValue]));
  };

  const ownerOfResult = (declaration: ts.SignatureDeclaration): "new" | "primitive" | Place | undefined => {
    if (!isPlain(declaration)) return undefined;
    const context = contextFor(declaration);
    const objects = returnedBy(declaration).filter((value) => !isPrimitive(context.checker, value));
    if (objects.length === 0) return "primitive";
    const owners = objects.map((value) => ownersOf(context, declaration, value));
    if (owners.includes(undefined)) return undefined;
    const [first, ...others] = new Set(owners.flatMap((sources) => [...sources!]));
    if (!first) return "new";
    if (others.length > 0) return undefined;
    if (first === declaration) return "this";
    const index = declaration.parameters.indexOf(first as ts.ParameterDeclaration);
    return index >= 0 ? index : undefined;
  };

  const returnsOf = (declaration: ts.SignatureDeclaration, result = resultOf(declaration)): Pick<FunctionEffects, "returns"> => {
    const returns = valueFrom(ownerOfResult(declaration), result);
    return returns === undefined ? {} : { returns };
  };

  /** For a function that returns functions, what those do. Undefined if that is not known. */
  const resultOf = (declaration: ts.SignatureDeclaration): FunctionValue | undefined => {
    // A function can return itself, or another one that returns it.
    if (!isPlain(declaration) || active.has(declaration)) return undefined;
    active.add(declaration);
    try {
      return findResult(declaration);
    } finally {
      active.delete(declaration);
    }
  };

  const findResult = (declaration: ts.SignatureDeclaration): FunctionValue | undefined => {
    const context = contextFor(declaration);
    const values = returnedBy(declaration).map((expression) => evaluate(context, expression));
    const results: FunctionValue[] = [];
    for (const target of values.flatMap(({ targets, captured }) => [...targets, ...captured])) {
      const result = resultFor(declaration, target);
      if (!result) return undefined;
      results.push(result);
    }
    return results.length > 0 ? merge(results) : undefined;
  };

  const resultFor = (outer: ts.SignatureDeclaration, target: Target): FunctionValue | undefined => {
    if (target.kind === "pure" || target.kind === "data") return { effects: [] };
    if (target.kind === "parameter") {
      const index = outer.parameters.indexOf(target.declaration);
      return index >= 0 && !target.isElement && !target.isFromResult ? { effects: [], [target.isInside ? "keepsInside" : "keeps"]: [index] } : undefined;
    }
    if (target.kind !== "function" || target.isBound) return undefined;
    const { declaration } = target;
    if (!bodyOf(declaration)) return described(declaration);
    const isInside = isWithin(declaration, outer);
    // It could hold something else that was passed to the function around it.
    if (!isInside && ts.findAncestor(declaration.parent, ts.isFunctionLike) && !target.isCreated) return undefined;
    const keptAt = (isInsideKept: boolean): Place[] =>
      outer.parameters.flatMap((parameter, index) => {
        const key = keyOf(parameter, isInsideKept || parameter.dotDotDotToken !== undefined);
        const isKept = (inner: ts.SignatureDeclaration): boolean =>
          calls(contextFor(declaration), inner, key) || passesOn(contextFor(declaration), inner, parameter, isInsideKept || parameter.dotDotDotToken !== undefined);
        return isInside && functionsIn(declaration).some(isKept) ? [index] : [];
      });
    const [keeps, keepsInside] = [keptAt(false), keptAt(true)];
    const inner = resultOf(declaration);
    return {
      ...placesOf(declaration, analyzer.effectsOf(idOf(declaration, { isCreated: true, isCalled: true, mayChange: true }))),
      ...returnsOf(declaration, returnedBy(declaration).every((value) => ts.isFunctionLike(value)) ? inner : undefined),
      ...(keeps.length > 0 && { keeps }),
      ...(keepsInside.length > 0 && { keepsInside }),
    };
  };

  /** For a function without source, such as one of JavaScript itself. */
  const described = (declaration: ts.SignatureDeclaration): FunctionEffects => {
    const known = effectsIn(declaration);
    if (known) return known;
    const builtin = builtinOf(context, declaration);
    if (!builtin || builtin.implicit) return isUnknown;
    const { effects, mutates = [], stores = [], calls = [], later = [], rest, returns } = builtin;
    return {
      effects: unite(effects, canThrow(context, builtin) ? ["throws"] : [], mutates.map((place) => ({ mutates: place })), (mutates.length > 0 ? stores : []).map((place) => ({ escapes: place }))),
      params: paramsOf([...calls, ...later]),
      ...(rest !== undefined && { rest }),
      ...(returns !== undefined && returns !== "inside" && returns !== "callback" && { returns: valueFrom(returns)! }),
    };
  };

  const describeFunction = (declaration: ts.SignatureDeclaration): FunctionEffects => {
    let found = known.get(declaration);
    if (!found) {
      // Functions can return each other.
      known.set(declaration, isUnknown);
      found = bodyOf(declaration)
        ? withPromise(declaration, { ...placesOf(declaration, effectsOf(declaration)), ...returnsOf(declaration) })
        : described(declaration);
      known.set(declaration, found);
    }
    return found;
  };

  /** Someone who gets one of the objects that the import created could run the hidden functions in it. */
  const guarded = (entry: FunctionEffects): FunctionEffects => {
    const isShared = entry.returns !== "primitive" || isRunAt(entry, undefined) !== false || isInsideRunAt(entry, undefined) !== false || entry.passesOn || entry.passesOnInside;
    return hidden.size > 0 && isShared ? { ...entry, effects: withUnknown(entry.effects) } : entry;
  };

  /** An entry for a function that is called in this way, inside a function of its own. */
  const describeCall = (caller: ts.ArrowFunction, call: Call): FunctionEffects => {
    const effects = effectsOf(caller);
    if (ts.isNewExpression(call)) return describeConstructor(call, effects);
    const { targets, captured } = calleeOf(context, call);
    const parts = targets.map((target) => (target.kind === "function" && !target.isBound ? describeFunction(target.declaration) : isUnknown));
    const { returns, ...entry } = merge(parts);
    const places = entry.effects.filter(isAboutArgument);
    // The result can hold what this function was made with.
    const isKnown = captured.length === 0 || !isFunctionValue(returns);
    return withPromise(caller, { ...entry, effects: unite(parts.includes(isUnknown) ? withUnknown(effects) : effects, places), ...(returns !== undefined && { returns: isKnown ? returns : { ...(returns.param !== undefined && { param: returns.param }), ...(returns.new && { new: true }), effects: ["unknown"] } }) });
  };

  const describeConstructor = (call: ts.NewExpression, effects: readonly Effect[]): FunctionEffects => {
    const declaration = context.checker.getResolvedSignature(call)?.declaration;
    if (!declaration || !ts.isConstructorDeclaration(declaration)) return { effects };
    const isNew = bodyOf(declaration) !== undefined && returnedBy(declaration).every((value) => isPrimitive(contextFor(declaration).checker, value));
    return placesOf(declaration, isNew ? effects : withUnknown(effects));
  };

  /** What the methods of a class do, for each object that is an instance of it. */
  const describeMethods = (call: ts.NewExpression): [string, FunctionEffects][] =>
    context.checker.getPropertiesOfType(context.checker.getTypeAtLocation(call)).flatMap((property): [string, FunctionEffects][] => {
      const { name, declarations = [] } = property;
      if (!isName(name) || !declarations.some(ts.isMethodDeclaration) || declarations.some((declaration) => isStandardLibrary(context.program, declaration))) return [];
      const [method, ...others] = declarations.filter((declaration) => !ts.isMethodDeclaration(declaration) || bodyOf(declaration));
      // Something else can be assigned to it.
      if (!method || others.length > 0 || !ts.isMethodDeclaration(method) || isRewritten(contextFor(method), method.getSourceFile(), name)) return [[name, isUnknown]];
      return [[name, merge([method, ...overridesOf(contextFor(method), method)].map(describeFunction))]];
    });

  const describeImport = (file: ts.SourceFile): ImportEffects => {
    const { effects, hidden } = imports.describe(file);
    return { effects, ...(hidden.length > 0 && { hidden }) };
  };

  /** What a function does that a person wrote about. Undefined if its code cannot be read. */
  const describeValue = (targets: readonly Target[]): FunctionEffects | undefined => {
    const parts = targets.flatMap((target) => (target.kind === "function" && !target.isBound && !target.env && bodyOf(target.declaration) ? [describeFunction(target.declaration)] : []));
    const [first] = parts;
    if (!first || parts.length < targets.length) return undefined;
    const known = parts.length === 1 ? entries.get(first) : undefined;
    const entry = known ?? toEntry(merge(parts));
    // For the same function, it is the same object.
    if (parts.length === 1) entries.set(first, entry);
    return entry;
  };

  return { describeImport, describeValue, describeCall: (caller: ts.ArrowFunction, call: Call) => guarded(describeCall(caller, call)), describeMethods: (call: ts.NewExpression) => describeMethods(call).map(([name, entry]): [string, FunctionEffects] => [name, guarded(entry)]) };
};

const withUnknown = <E extends DeclaredEffect>(effects: readonly E[]): readonly (E | "unknown")[] => (effects.some((effect) => effect === "unknown") ? effects : [...effects, "unknown" as const]);

const functionsIn = (declaration: ts.SignatureDeclaration): ts.SignatureDeclaration[] => {
  const found: ts.SignatureDeclaration[] = [];
  const visit = (node: ts.Node): void => {
    if (ts.isFunctionLike(node) && bodyOf(node)) found.push(node);
    ts.forEachChild(node, visit);
  };
  visit(declaration);
  return found;
};

const LATER = { runs: "later" } as const;
const isUnknownValue: FunctionValue = { effects: ["unknown"] };

const dependsOnCall = (value: ValueEffects): boolean => typeof value === "object" && (value.param !== undefined || value.keeps !== undefined || value.keepsInside !== undefined);

/** What a function returns, from whose object that is and what calling it does. */
const valueFrom = (owner: "new" | "primitive" | Place | undefined, result?: FunctionValue): ValueEffects | undefined => {
  if (owner === "primitive" || owner === undefined) return owner ?? result;
  if (owner === "new") return result ? { new: true, ...result } : owner;
  const { effects = ["unknown"], keeps = [], ...others }: Partial<FunctionValue> = result ?? {};
  const isItself = effects.length === 0 && keeps.length === 1 && keeps[0] === owner && Object.keys(others).length === 0;
  return { param: owner, ...(!isItself && { ...result, effects }) };
};

/** For a function that calls what it gets at these places, and nothing else. `count` is the number of parameters. */
const paramsOf = (called: readonly Place[], calledInside: readonly Place[] = [], count = Infinity, givenAt?: (place: number) => Positions<ValueEffects>): Positions<ParameterEffects> => {
  const places = [...new Set([...called, ...calledInside])].filter((place) => place !== "this").sort((a, b) => a - b);
  const params = places.map((place): [number, ParameterEffects] => {
    const given = called.includes(place) ? (givenAt?.(place) ?? {}) : {};
    return [place, { runs: called.includes(place) ? "now" : "later", ...(Object.keys(given).length > 0 && { params: given }), ...(calledInside.includes(place) && { inside: INSIDE }) }];
  });
  return { ...Object.fromEntries(params), ...((places.length === 0 || places.length < count) && { "*": LATER }) };
};

const INSIDE = { "*": { runs: "now" } } as const;

const placesIn = (all: readonly (Positions<unknown> | undefined)[]): string[] => [...new Set(all.flatMap((positions = {}) => Object.keys(positions)))];

const mergeParams = (all: readonly FunctionEffects[]): Positions<ParameterEffects> => {
  const params = placesIn(all.map(({ params }) => params)).filter((key) => key !== "*").map(Number).map((place): [number, ParameterEffects] => {
    const found = all.map((entry) => parameterAt(entry, place));
    const isLater = found.every((parameter) => parameter?.runs === "later");
    // One that says nothing about what it passes can pass anything.
    const given = placesIn(found.map((parameter) => parameter?.params)).flatMap((key): [string, ValueEffects][] => {
      const values = found.map((parameter) => parameter && (key === "*" ? parameter.params?.["*"] : givenAt(parameter, Number(key))));
      return [[key, (values.every((value) => value !== undefined) ? mergeValues(values) : undefined) ?? isUnknownValue]];
    });
    const isInsideRun = found.some((parameter) => insideAt(parameter?.inside, undefined)?.runs === "now");
    return [place, { runs: isLater ? "later" : "now", ...(given.length > 0 && { params: Object.fromEntries(given) }), ...(isInsideRun && { inside: INSIDE }) }];
  });
  return { ...Object.fromEntries(params), ...(all.every(({ params = {} }) => "*" in params) && { "*": LATER }) };
};

/** A value that can be any of these. Undefined if that does not say anything. */
const mergeValues = (values: readonly ValueEffects[]): ValueEffects | undefined => {
  const [first, ...others] = values;
  if (first === undefined || others.every((value) => JSON.stringify(value) === JSON.stringify(first))) return first;
  // Whether the promise can be rejected is worked out for the caller as a whole, or else both can happen.
  const [plain, promises] = [values.map(withoutPromise), values.flatMap((value) => (typeof value === "object" && value.promise ? [value.promise] : []))];
  if (promises.length > 0) {
    const merged = plain.every((value) => value !== undefined) ? mergeValues(plain) : undefined;
    const effects = promises.length < values.length || promises.some(({ effects }) => effects.length > 0) ? (["throws"] as const) : [];
    return { ...(merged === "new" ? { new: true } : typeof merged === "object" ? merged : {}), promise: { effects } };
  }
  if (values.some((value) => typeof value !== "object")) return undefined;
  const functions = (values as readonly ObjectEffects[]).map((value): FunctionValue => ({ ...value, ...(value.effects ? { effects: value.effects } : value.param !== undefined ? { effects: [], keeps: [value.param] } : isUnknownValue) }));
  const { new: _, param: __, inside: ___, ...entry } = merge(functions);
  const isSame = functions.every(({ param }) => param === functions[0]!.param);
  return { ...(functions[0]!.param !== undefined && isSame && { param: functions[0]!.param }), ...(functions.every((value) => value.new) && { new: true }), ...entry };
};

const withoutPromise = (value: ValueEffects): ValueEffects | undefined => {
  if (typeof value !== "object" || !value.promise) return value;
  const { promise: _, ...others } = value;
  return Object.keys(others).length > 0 ? others : undefined;
};

/** What a function does that can be any of these. */
const merge = (all: readonly FunctionValue[]): FunctionValue => {
  const [first, ...others] = all;
  if (!first || others.length === 0) return first ?? isUnknownValue;
  const places = (key: "passesOn" | "passesOnInside" | "keeps" | "keepsInside") => {
    const found = [...new Set(all.flatMap((effects) => effects[key] ?? []))].sort();
    return found.length > 0 && { [key]: found };
  };
  const rests = new Set(all.flatMap(({ rest }) => rest ?? []));
  const values = all.map(({ returns }) => returns);
  const returns = values.every((value) => value !== undefined) ? mergeValues(values) : undefined;
  const [rest] = rests;
  return {
    effects: unite(...all.map(({ effects }) => effects), rests.size > 1 ? ["unknown"] : []),
    ...(all.every(({ params }) => params) && { params: mergeParams(all) }),
    ...places("passesOn"),
    ...places("passesOnInside"),
    ...(rest !== undefined && { rest }),
    ...(returns !== undefined && { returns }),
    ...places("keeps"),
    ...places("keepsInside"),
  };
};
