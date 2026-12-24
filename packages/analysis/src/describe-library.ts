/** Works out what goes into an effect file: what each function that a module exports does. */
import { createAnalyzer, type Effect } from "@pure-program/core";
import { dirname } from "node:path";
import ts from "typescript";
import { builtinOf, effectsIn, type Place } from "./builtins.js";
import { calleeOf, calls, changes, evaluate, isFunctionType, isRewritten, keyOf, overridesOf, passesOn, resultKeyOf, type Target } from "./callees.js";
import { createContext, type Context } from "./context.js";
import { callbackAt, effectsOfEntry, isInsideRunAt, isRunAt, toEntry, type Callback, type Callbacks, type EntryPoint, type FunctionEffects, type ImportEffects, type ResultEffects } from "./effects.js";
import { libraryOptions, loadLibrary } from "./library-source.js";
import { isPrimitive, ownersOf } from "./ownership.js";
import { DEFAULT_TARGET } from "./resolve.js";
import { bodyOf, isStandardLibrary, isWithin, returnedBy, type Call } from "./syntax.js";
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
  /** Whether all functions were checked before the time limit. */
  isComplete: boolean;
}

interface Loaded {
  program: ts.Program;
  modules: readonly (ts.Symbol | undefined)[];
  dependencies?: ReadonlyMap<string, string>;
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
  const context = createContext(program, { root: "", maxDependencyDepth: Infinity });
  return withTimeLimit(file, timeLimit, () => {
    const { effects, hidden } = createImports(context).describe(file);
    return isOutOfTime() ? isUnknown : toEntry<ImportEffects>({ effects, ...(hidden.length > 0 && { hidden }) });
  });
};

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
  const { program, dependencies = new Map<string, string>() } = load(code);
  const context = createContext(program, { ...settings, maxDependencyDepth: settings.root === "" ? Infinity : (settings.maxDependencyDepth ?? 0) });
  const entry = program.getSourceFiles().find(({ fileName }) => fileName === `${fileNames[0]}.entry.js` || fileName === `${fileNames[0]}.entry.ts`)!;
  const callsInEntry = entry.statements.filter(ts.isExpressionStatement).map(({ expression }) => (expression as ts.ParenthesizedExpression).expression as ts.ArrowFunction);

  return withTimeLimit(entry, timeLimit, () => {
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
    return { entryPoints, dependencies: Object.fromEntries([...dependencies].sort()), isComplete: !isOutOfTime() };
  });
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

const isUnknown: FunctionEffects = { effects: ["unknown"] };

/** In here, throwing is among the effects, as it is for the core. */
const withThrows = <T extends FunctionEffects>({ throws, result, ...entry }: T): FunctionEffects => ({ ...entry, effects: effectsOfEntry({ effects: entry.effects, ...(throws && { throws }) }), ...(result && { result: withThrows(result) }) });

const createDescriber = (context: Context, files: readonly ts.SourceFile[]) => {
  const { host, idOf } = createHost(context);
  const analyzer = createAnalyzer(host);
  const imports = createImports(context);
  /** What the entry points create on import can come from any of their functions. */
  const hidden = new Set(files.flatMap((file) => imports.describe(file).hidden));
  const known = new Map<ts.SignatureDeclaration, FunctionEffects>();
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
    return [...effects].sort();
  };

  /** What a function does with its parameters. */
  const placesOf = (declaration: ts.SignatureDeclaration): Omit<FunctionEffects, "effects"> => {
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
      ...(mutates.length > 0 && { mutates }),
      callbacks: callbacksOf(called, calledInside, declaration.parameters.length),
      ...(passedOn.length > 0 && { passesOn: passedOn }),
      ...(insidePassedOn.length > 0 && { passesOnInside: insidePassedOn }),
      ...(rest >= 0 && { rest }),
    };
  };

  const isPlain = (declaration: ts.SignatureDeclaration): boolean =>
    !ts.isConstructorDeclaration(declaration) &&
    !("asteriskToken" in declaration && declaration.asteriskToken) &&
    !(ts.getCombinedModifierFlags(declaration) & ts.ModifierFlags.Async);

  const returnsOf = (declaration: ts.SignatureDeclaration): Pick<FunctionEffects, "returns"> => {
    if (!isPlain(declaration)) return {};
    const context = contextFor(declaration);
    const objects = returnedBy(declaration).filter((value) => !isPrimitive(context.checker, value));
    if (objects.length === 0) return { returns: "primitive" };
    const owners = objects.map((value) => ownersOf(context, declaration, value));
    if (owners.includes(undefined)) return {};
    const [first, ...others] = new Set(owners.flatMap((sources) => [...sources!]));
    if (!first) return { returns: "new" };
    if (others.length > 0) return {};
    if (first === declaration) return { returns: "this" };
    const index = declaration.parameters.indexOf(first as ts.ParameterDeclaration);
    return index >= 0 ? { returns: index } : {};
  };

  /** For a function that returns functions, what those do. Undefined if that is not known. */
  const resultOf = (declaration: ts.SignatureDeclaration): ResultEffects | undefined => {
    // A function can return itself, or another one that returns it.
    if (!isPlain(declaration) || active.has(declaration)) return undefined;
    active.add(declaration);
    try {
      return findResult(declaration);
    } finally {
      active.delete(declaration);
    }
  };

  const findResult = (declaration: ts.SignatureDeclaration): ResultEffects | undefined => {
    const context = contextFor(declaration);
    const values = returnedBy(declaration).map((expression) => evaluate(context, expression));
    const results: ResultEffects[] = [];
    for (const target of values.flatMap(({ targets, captured }) => [...targets, ...captured])) {
      const result = resultFor(declaration, target);
      if (!result) return undefined;
      results.push(result);
    }
    return results.length > 0 ? merge(results) : undefined;
  };

  const resultFor = (outer: ts.SignatureDeclaration, target: Target): ResultEffects | undefined => {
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
    const effects = [...analyzer.effectsOf(idOf(declaration, { isCreated: true, isCalled: true, mayChange: true }))].sort();
    return {
      effects,
      ...placesOf(declaration),
      ...returnsOf(declaration),
      ...(inner && returnedBy(declaration).every((value) => ts.isFunctionLike(value)) && { result: inner }),
      ...(keeps.length > 0 && { keeps }),
      ...(keepsInside.length > 0 && { keepsInside }),
    };
  };

  /** For a function without source, such as one of JavaScript itself. */
  const described = (declaration: ts.SignatureDeclaration): FunctionEffects => {
    const known = effectsIn(declaration);
    if (known) return withThrows(known);
    const builtin = builtinOf(context, declaration);
    if (!builtin || builtin.implicit) return isUnknown;
    const { effects, mutates, calls = [], later = [], rest, returns } = builtin;
    return {
      effects: canThrow(context, builtin) ? [...effects, "throws"] : effects,
      ...(mutates && { mutates }),
      callbacks: callbacksOf([...calls, ...later]),
      ...(rest !== undefined && { rest }),
      ...(returns !== undefined && returns !== "inside" && returns !== "callback" && { returns }),
    };
  };

  const describeFunction = (declaration: ts.SignatureDeclaration): FunctionEffects => {
    let found = known.get(declaration);
    if (!found) {
      // Functions can return each other.
      known.set(declaration, isUnknown);
      const result = resultOf(declaration);
      found = bodyOf(declaration)
        ? { effects: effectsOf(declaration), ...placesOf(declaration), ...returnsOf(declaration), ...(result && { result }) }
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
    const { result, ...entry } = merge(parts);
    // The result can hold what this function was made with.
    return { ...entry, effects: parts.includes(isUnknown) ? withUnknown(effects) : effects, ...(result && captured.length === 0 && { result }) };
  };

  const describeConstructor = (call: ts.NewExpression, effects: readonly Effect[]): FunctionEffects => {
    const declaration = context.checker.getResolvedSignature(call)?.declaration;
    if (!declaration || !ts.isConstructorDeclaration(declaration)) return { effects };
    const isNew = bodyOf(declaration) !== undefined && returnedBy(declaration).every((value) => isPrimitive(contextFor(declaration).checker, value));
    return { effects: isNew ? effects : withUnknown(effects), ...placesOf(declaration) };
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

  return { describeImport, describeCall: (caller: ts.ArrowFunction, call: Call) => guarded(describeCall(caller, call)), describeMethods: (call: ts.NewExpression) => describeMethods(call).map(([name, entry]): [string, FunctionEffects] => [name, guarded(entry)]) };
};

const withUnknown = (effects: readonly Effect[]): readonly Effect[] => (effects.includes("unknown") ? effects : [...effects, "unknown"]);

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

/** For a function that calls what it gets at these places, and nothing else. `count` is the number of parameters. */
const callbacksOf = (called: readonly Place[], calledInside: readonly Place[] = [], count = Infinity): Callbacks => {
  const places = [...new Set([...called, ...calledInside])].filter((place) => place !== "this").sort((a, b) => a - b);
  const callbacks = places.map((place): [number, Callback] => [place, { runs: called.includes(place) ? "now" : "later", ...(calledInside.includes(place) && { inside: "now" }) }]);
  return { ...Object.fromEntries(callbacks), ...((places.length === 0 || places.length < count) && { "*": LATER }) };
};

const mergeCallbacks = (all: readonly FunctionEffects[]): Callbacks => {
  const places = [...new Set(all.flatMap(({ callbacks = {} }) => Object.keys(callbacks)))].filter((key) => key !== "*").map(Number);
  const callbacks = places.map((place): [number, Callback] => {
    const found = all.map((entry) => callbackAt(entry, place));
    return [place, { runs: found.every((callback) => callback?.runs === "later") ? "later" : "now", ...(found.some((callback) => callback?.inside === "now") && { inside: "now" }) }];
  });
  return { ...Object.fromEntries(callbacks), ...(all.every(({ callbacks = {} }) => "*" in callbacks) && { "*": LATER }) };
};

/** What a function does that can be any of these. */
const merge = (all: readonly ResultEffects[]): ResultEffects => {
  const [first, ...others] = all;
  if (!first || others.length === 0) return first ?? isUnknown;
  const places = (key: "mutates" | "passesOn" | "passesOnInside" | "keeps" | "keepsInside") => {
    const found = [...new Set(all.flatMap((effects) => effects[key] ?? []))].sort();
    return found.length > 0 && { [key]: found };
  };
  const rests = new Set(all.flatMap(({ rest }) => rest ?? []));
  const returns = new Set(all.map(({ returns }) => returns));
  const results = all.flatMap(({ result }) => result ?? []);
  const [rest] = rests;
  const [returned] = returns;
  return {
    effects: [...new Set([...all.flatMap(({ effects }) => effects), ...(rests.size > 1 ? ["unknown" as const] : [])])].sort(),
    ...places("mutates"),
    ...(all.every(({ callbacks }) => callbacks) && { callbacks: mergeCallbacks(all) }),
    ...places("passesOn"),
    ...places("passesOnInside"),
    ...(rest !== undefined && { rest }),
    ...(returns.size === 1 && returned !== undefined && { returns: returned }),
    ...(results.length === all.length && results.length > 0 && { result: merge(results) }),
    ...places("keeps"),
    ...places("keepsInside"),
  };
};
