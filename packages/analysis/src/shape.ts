/** Compares what a person wrote about a library with its types, because both describe the same functions. */
import { mayBePromise } from "./errors.js";
import ts from "@pure-program/typescript";
import { codeFilesOf, ownFilesOf } from "./program-files.js";
import { holdsFunctions } from "./callees.js";
import { checkerOf } from "./checker.js";
import { fits, installedOf, packageNameOf } from "./effect-files.js";
import { EffectsInFiles } from "./effect-folder.js";
import { escapingIn, isMade, mutatedBy, versionsOf, type FunctionEffects, type LibraryEffects, type ParameterEffects, type ValueEffects, type VersionedEffects, type WrittenEffects } from "./effects.js";
import { libraryOptions } from "./library-source.js";
import { targetOf } from "./resolve.js";
import { isJavaScript, addTo } from "./syntax.js";
import { packageOf, settingsFor, type ParsedSettings, type Settings } from "./trust.js";

/**
 * Throws an error if an entry is about something that the types of a library do
 * not have, such as a function that does not exist. It only looks at what the
 * program imports, since other types are not there. A library without types has
 * nothing to compare with.
 */
export const checkShapes = (program: ts.Program, all: Settings): void => {
  const settings = settingsFor(all, program.getCompilerOptions()["configFilePath"] as string | undefined);
  const checker = checkerOf(program);
  let imports: ReturnType<typeof importsOf> | undefined;
  const isImported = (key: string): boolean => [...(imports ??= importsOf(program, checker)).keys()].some((specifier) => fits(withoutNode(key), withoutNode(specifier)));
  const written = writtenIn(settings.effects ?? [], isImported);
  if (written.length === 0) return;
  const target = targetOf(settings);
  const options = libraryOptions(target, program.getCompilerOptions());

  for (const { key, declared, library, functions } of written) {
    const own = program.getSourceFile(key);
    const check = (path: string, module: ts.Symbol | undefined, files: () => readonly ts.SourceFile[]): void => {
      const find = createFinder(checker, module, files);
      for (const [name, entry] of functions) {
        const types = find(name.split("."));
        if (!types && (entry.optional || key.includes("*"))) continue;
        const mistake = types ? mistakeIn(checker, types, entry) : "does not exist";
        if (mistake !== undefined) throw new Error(`The entry for \`${name}\` in \`effects\` of the config does not fit the types of \`${path}\`: ${mistake}`);
      }
    };
    if (own) {
      check(key, checker.getSymbolAtLocation(own), () => [own]);
      continue;
    }
    imports ??= importsOf(program, checker);
    for (const [specifier, { module, fromFile }] of imports) {
      if (!fits(withoutNode(key), withoutNode(specifier))) continue;
      const file = module.declarations?.[0]?.getSourceFile();
      if (!file || checked.get(library)?.has(file)) continue;
      // The types are those of one version.
      if (installedOf(declared, specifier, fromFile, options, target) !== library) continue;
      const packageName = packageNameOf(specifier);
      check(specifier, module, () => ownFilesOf(program, (name) => packageOf(name) === packageName).filter(({ isDeclarationFile }) => isDeclarationFile));
      // A mistake is reported each time.
      checked.set(library, (checked.get(library) ?? new WeakSet()).add(file));
    }
  }
};

/** The files with types that a declaration fits. An editor makes a new program for every change, but keeps most files. */
const checked = new WeakMap<LibraryEffects, WeakSet<ts.SourceFile>>();

const withoutNode = (specifier: string): string => specifier.replace(/^node:/, "");

type Written = { key: string; declared: VersionedEffects; library: LibraryEffects; functions: readonly [string, WrittenEffects][] };

/** What people wrote. What was made comes from the code, which can have more than its types tell. */
const writtenIn = (layers: NonNullable<ParsedSettings["effects"]>, isImported: (key: string) => boolean): Written[] => {
  const removed = new Set<string>();
  return layers.toReversed().flatMap((layer) =>
    Object.entries(layer).flatMap(([key, own]): Written[] => {
      if (removed.has(key)) return [];
      if (own === false) {
        removed.add(key);
        return [];
      }
      // Files about libraries that the program does not import stay closed.
      if (own instanceof EffectsInFiles && !isImported(key)) return [];
      const declared = own instanceof EffectsInFiles ? own.versions : own;
      return versionsOf(declared).flatMap((library) => {
        const functions = Object.entries(library.functions ?? {}).filter(([name, entry]) => name !== "*" && (!isMade(library) || entry.reviewed !== undefined));
        return functions.length > 0 ? [{ key, declared, library, functions }] : [];
      });
    }),
  );
};

/** The modules with types that the project imports, each with a file that does. */
const importsOf = (program: ts.Program, checker: ts.TypeChecker): ReadonlyMap<string, { module: ts.Symbol; fromFile: string }> => {
  const found = new Map<string, { module: ts.Symbol; fromFile: string }>();
  for (const file of codeFilesOf(program)) {
    if (program.isSourceFileFromExternalLibrary(file)) continue;
    for (const statement of file.statements) {
      const specifier =
        ts.isImportDeclaration(statement) || ts.isExportDeclaration(statement)
          ? statement.moduleSpecifier
          : ts.isImportEqualsDeclaration(statement) && ts.isExternalModuleReference(statement.moduleReference)
            ? statement.moduleReference.expression
            : undefined;
      if (!specifier || !ts.isStringLiteral(specifier) || specifier.text.startsWith(".") || found.has(specifier.text)) continue;
      const module = checker.getSymbolAtLocation(specifier);
      const declaration = module?.declarations?.[0];
      if (module && declaration && !isJavaScript(declaration.getSourceFile())) found.set(specifier.text, { module, fromFile: file.fileName });
    }
  }
  return found;
};

/** Finds the types of a function by the name that an entry has. Undefined if it does not exist. */
export const createFinder = (checker: ts.TypeChecker, module: ts.Symbol | undefined, files: () => readonly ts.SourceFile[]) => {
  const isOf = ({ flags }: ts.Symbol, kind: ts.SymbolFlags): boolean => (flags & kind) !== 0;
  const target = (symbol: ts.Symbol): ts.Symbol => (isOf(symbol, ts.SymbolFlags.Alias) ? checker.getAliasedSymbol(symbol) : symbol);
  const typesOf = (symbol: ts.Symbol): ts.Type[] => [
    ...(isOf(symbol, ts.SymbolFlags.Value) ? [checker.getTypeOfSymbol(symbol)] : []),
    ...(isOf(symbol, ts.SymbolFlags.TypeAlias) ? [checker.getDeclaredTypeOfSymbol(symbol)] : []),
  ];
  const typesAt = (symbol: ts.Symbol, path: readonly string[]): ts.Type[] => {
    const [name, ...rest] = path;
    if (name === undefined) return typesOf(symbol);
    // Of a class, a method can be static or not.
    const holders = [...typesOf(symbol), ...(isOf(symbol, ts.SymbolFlags.Class | ts.SymbolFlags.Interface) ? [checker.getDeclaredTypeOfSymbol(symbol)] : [])].flatMap((type) => partsOf(checker, type));
    const loose = holders.find((type) => isLoose(checker, type));
    if (loose) return [loose];
    const inside = isOf(symbol, ts.SymbolFlags.Module) ? checker.getExportsOfModule(symbol).filter((member) => member.name === name) : [];
    return [...inside, ...holders.flatMap((type) => checker.getPropertyOfType(type, name) ?? [])].flatMap((member) => typesAt(target(member), rest));
  };

  let declared: ReadonlyMap<string, readonly ts.Symbol[]> | undefined;
  return (path: readonly string[]): ts.Type[] | undefined => {
    const [first = "", ...rest] = path;
    const whole = module?.exports?.get(ts.InternalSymbolName.ExportEquals);
    const fromModule = [
      ...(module ? checker.getExportsOfModule(module).filter(({ name }) => name === first).flatMap((symbol) => typesAt(target(symbol), rest)) : []),
      ...(whole ? [...typesAt(target(whole), path), ...(first === "default" ? typesAt(target(whole), rest) : [])] : []),
    ];
    if (fromModule.length > 0) return fromModule;
    // A type does not have to be exported, such as the one that `create()` returns.
    declared ??= declaredIn(checker, files());
    const types = (declared.get(first) ?? []).flatMap((symbol) => typesAt(symbol, rest));
    return types.length > 0 ? types : undefined;
  };
};

/** What is declared in these files, by its own name. */
const declaredIn = (checker: ts.TypeChecker, files: readonly ts.SourceFile[]): ReadonlyMap<string, readonly ts.Symbol[]> => {
  const found = new Map<string, ts.Symbol[]>();
  const add = (name: ts.Node | undefined): void => {
    const symbol = name && checker.getSymbolAtLocation(name);
    if (symbol) addTo(found, symbol.name, symbol);
  };
  const visit = (statement: ts.Statement): void => {
    if (ts.isVariableStatement(statement)) for (const { name } of statement.declarationList.declarations) add(name);
    else if (ts.isFunctionDeclaration(statement) || ts.isClassDeclaration(statement) || ts.isInterfaceDeclaration(statement) || ts.isTypeAliasDeclaration(statement)) add(statement.name);
    else if (ts.isModuleDeclaration(statement)) {
      if (ts.isIdentifier(statement.name)) add(statement.name);
      const { body } = statement;
      if (body && ts.isModuleBlock(body)) body.statements.forEach(visit);
      else if (body && ts.isModuleDeclaration(body)) visit(body);
    }
  };
  for (const file of files) file.statements.forEach(visit);
  return found;
};

/** What a value of this type can be. */
export const partsOf = (checker: ts.TypeChecker, type: ts.Type): readonly ts.Type[] => {
  if (type.isUnionOrIntersection()) return type.types.flatMap((part) => partsOf(checker, part));
  const constraint = type.flags & ts.TypeFlags.Instantiable ? checker.getBaseConstraintOfType(type) : undefined;
  return constraint && constraint !== type ? partsOf(checker, constraint) : [type];
};

/** Whether a type allows anything, so that there is nothing to compare with. */
const isLoose = (checker: ts.TypeChecker, type: ts.Type): boolean =>
  (type.flags & (ts.TypeFlags.Any | ts.TypeFlags.Unknown | ts.TypeFlags.Instantiable | ts.TypeFlags.NonPrimitive)) !== 0 ||
  (type.symbol?.name === "Function" && checker.getSignaturesOfType(type, ts.SignatureKind.Call).length === 0) ||
  ((type.flags & ts.TypeFlags.Object) !== 0 && checker.getPropertiesOfType(type).length === 0 && signaturesOf(checker, type).length === 0 && checker.getIndexInfosOfType(type).length === 0);

export const signaturesOf = (checker: ts.TypeChecker, type: ts.Type): readonly ts.Signature[] => [...checker.getSignaturesOfType(type, ts.SignatureKind.Call), ...checker.getSignaturesOfType(type, ts.SignatureKind.Construct)];

/** What the types of an argument at this position are. Undefined if the function does not get that many. */
export const parameterTypes = (checker: ts.TypeChecker, signatures: readonly ts.Signature[], index: number): readonly ts.Type[] | undefined => {
  const found = signatures.flatMap((signature): ts.Type[] => {
    const parameters = signature.getParameters();
    const last = parameters.at(-1);
    const declaration = last?.valueDeclaration;
    const isRest = declaration !== undefined && ts.isParameter(declaration) && declaration.dotDotDotToken !== undefined;
    if (!isRest || index < parameters.length - 1) return parameters[index] ? [checker.getTypeOfSymbol(parameters[index])] : [];
    return partsOf(checker, checker.getTypeOfSymbol(last!)).flatMap((list): ts.Type[] => {
      if (isLoose(checker, list)) return [list];
      const items = checker.getTypeArguments(list as ts.TypeReference);
      if (checker.isTupleType(list)) return items[index - parameters.length + 1] ? [items[index - parameters.length + 1]!] : [];
      return items.slice(0, 1);
    });
  });
  return found.length > 0 ? found : undefined;
};

/** What in an entry does not fit the types of its function, such as "`params.0.params.1` is not there, ...". */
const mistakeIn = (checker: ts.TypeChecker, all: readonly ts.Type[], entry: WrittenEffects): string | undefined => {
  const at = (path: readonly string[]): string => (path.length > 0 ? `\`${path.join(".")}\` ` : "it ");
  const first = <Item>(items: Iterable<Item>, find: (item: Item) => string | undefined): string | undefined => {
    for (const item of items) {
      const mistake = find(item);
      if (mistake !== undefined) return mistake;
    }
    return undefined;
  };

  const inFunction = (types: readonly ts.Type[], { effects = [], params = {}, returns, passesOn = [], passesOnInside = [] }: Partial<FunctionEffects>, path: readonly string[]): string | undefined => {
    const parts = types.flatMap((type) => partsOf(checker, type));
    if (parts.some((type) => isLoose(checker, type))) return undefined;
    const signatures = parts.flatMap((type) => signaturesOf(checker, type));
    if (signatures.length === 0) return `${at(path)}is not a function`;
    const place = [...mutatedBy({ effects }), ...escapingIn({ effects }), ...passesOn, ...passesOnInside].find((place) => place !== "this" && !parameterTypes(checker, signatures, place));
    if (place !== undefined) return `${at(path)}has no parameter at position ${place}`;
    const results = signatures.map((signature) => signature.getReturnType());
    return (
      first(Object.entries(params) as [string, ParameterEffects][], ([key, parameter]) => {
        if (key === "*") return undefined;
        const types = parameterTypes(checker, signatures, Number(key));
        return types ? inParameter(types, parameter, [...path, "params", key]) : `${at([...path, "params", key])}does not exist, since the function has no parameter at that position`;
      }) ?? (returns === undefined ? undefined : typeof returns === "object" && returns.promise && results.every((type) => !mayBePromise(checker, type) && !isLoose(checker, type)) ? `${at([...path, "returns", "promise"])}is about a promise, but the function does not return one` : inValue([...results, ...results.flatMap((type) => checker.getAwaitedType(type) ?? [])], returns, [...path, "returns"], signatures))
    );
  };

  const inParameter = (types: readonly ts.Type[], { runs, params, returns, inside, promise }: ParameterEffects, path: readonly string[]): string | undefined => {
    const parts = types.flatMap((type) => partsOf(checker, type));
    if (parts.some((type) => isLoose(checker, type))) return undefined;
    const signatures = parts.flatMap((type) => signaturesOf(checker, type));
    if (promise) return parts.some((type) => mayBePromise(checker, type)) ? undefined : `${at([...path, "promise"])}is about a promise, but the parameter does not take one`;
    if (signatures.length === 0 && (params || returns)) return `${at(path)}is not a function`;
    if (signatures.length === 0 && !inside && !types.some((type) => holdsFunctions(checker, type))) return `${at(path)}is not a function, and has none inside`;
    return (
      first(Object.entries(params ?? {}) as [string, ValueEffects][], ([key, value]) => {
        if (key === "*") return undefined;
        const types = parameterTypes(checker, signatures, Number(key));
        return types ? inValue(types, value, [...path, "params", key]) : `${at([...path, "params", key])}does not exist, since the callback has no parameter at that position`;
      }) ??
      inInside(parts, inside, path, inParameter) ??
      // To say that nothing is called fits every type.
      (returns && (returns.runs !== "later" || returns.params || returns.returns || returns.inside) ? inParameter(signatures.flatMap((signature) => [signature.getReturnType(), checker.getAwaitedType(signature.getReturnType()) ?? []].flat()), { runs, ...returns }, [...path, "returns"]) : undefined)
    );
  };

  const inValue = (types: readonly ts.Type[], value: ValueEffects, path: readonly string[], outer: readonly ts.Signature[] = []): string | undefined => {
    const parts = types.flatMap((type) => partsOf(checker, type));
    if (typeof value !== "object" || parts.some((type) => isLoose(checker, type))) return undefined;
    const { param, new: _, inside, keeps, keepsInside, optional, promise: __, ...called } = value;
    if (typeof param === "number" && outer.length > 0 && !parameterTypes(checker, outer, param)) return `${at([...path, "param"])}is about a parameter that does not exist`;
    const isCalled = [keeps, keepsInside, ...Object.values(called)].some((field) => field !== undefined);
    const isMissing = optional && !parts.some((type) => signaturesOf(checker, type).length > 0);
    return (isCalled && !isMissing ? inFunction(types, called, path) : undefined) ?? inInside(parts, inside, path, inValue);
  };

  const inInside = <Item>(parts: readonly ts.Type[], inside: Readonly<Record<string, Item>> | undefined, path: readonly string[], check: (types: readonly ts.Type[], item: Item, path: readonly string[]) => string | undefined): string | undefined =>
    first(Object.entries(inside ?? {}), ([name, item]) => {
      if (name === "*") return undefined;
      const types = parts.flatMap((type) => {
        const property = checker.getPropertyOfType(type, name);
        if (property) return [checker.getTypeOfSymbol(property)];
        const isIndex = /^\d+$/.test(name);
        return checker.getIndexInfosOfType(type).flatMap(({ keyType, type }) => (keyType.flags & ts.TypeFlags.String || (isIndex && keyType.flags & ts.TypeFlags.Number) ? [type] : []));
      });
      if (types.length === 0 && (item as { optional?: boolean }).optional) return undefined;
      return types.length > 0 ? check(types, item, [...path, "inside", name]) : `${at([...path, "inside", name])}does not exist`;
    });

  return inFunction(all, entry, []);
};
