/** Looks up what the functions of standard JavaScript, browsers, Node.js and Cloudflare Workers do. */
import type { Effect } from "@pure-program/core";
import ts from "@pure-program/typescript";
import { initialValue, nameOf } from "./callees.js";
import { additions, DEFAULT_NAMES, globalNameOf, IMPURE, mayThrow, shared, standard, type Builtin, type Place } from "./catalog.js";
import type { Context } from "./context.js";
import { effectsOfEntry, escapingIn, mutatedBy, promiseOf, type FunctionEffects, type PlatformEffects, type ParameterEffects, type ValueEffects } from "./effects.js";
import { PLATFORM_FOLDER, type PlatformName } from "./platform-names.js";
import { isPrimitive } from "./ownership.js";
import { argumentsOf, isIndirect, isPropertyOrElement, isStandardLibrary, symbolOf, unwrap, type Call } from "./syntax.js";

const replaced = new WeakMap<PlatformEffects, Map<Builtin, Builtin>>();

/** The list of an entry says everything that the function does. */
const withGlobals = (builtin: Builtin, globals: PlatformEffects = {}): Builtin => {
  if (builtin.global === undefined || !Object.hasOwn(globals, builtin.global)) return builtin;
  const all = replaced.get(globals) ?? new Map<Builtin, Builtin>();
  replaced.set(globals, all);
  let result = all.get(builtin);
  if (!result) {
    const written = globals[builtin.global]!;
    const names = effectsOfEntry(written);
    const { throws: when, throwsUnless, unless, mutates: _, ...others } = builtin;
    // For which arguments it throws is still known, if it does by default.
    const conditions = !names.includes("throws") ? {} : mayThrow(builtin) ? { throws: when!, ...(throwsUnless !== undefined && { throwsUnless }) } : { throws: "always" };
    // The arguments for which it does less are no longer known either, if nothing is known.
    const purer = unless && !names.includes("unknown") ? { unless } : {};
    result = { ...others, ...purer, ...conditions, effects: names.filter((effect) => effect !== "throws"), ...placesOf(written) };
    all.set(builtin, result);
  }
  return result;
};

const placesOf = (entry: Pick<FunctionEffects, "effects">): Pick<Builtin, "mutates" | "escapes"> => {
  const [mutates, escapes] = [mutatedBy(entry), escapingIn(entry)];
  return { ...(mutates.length > 0 && { mutates }), ...(escapes.length > 0 && { escapes }) };
};

const known = new WeakMap<ts.Declaration, Builtin | "none">();

/** Makes a declaration for a function in an effect file, so that it is treated as one of the built-ins. */
export const declarationFor = (described: FunctionEffects, file: ts.SourceFile): ts.SignatureDeclaration => {
  const byFile = declarations.get(described) ?? new WeakMap<ts.SourceFile, ts.SignatureDeclaration>();
  declarations.set(described, byFile);
  let declaration = byFile.get(file);
  if (!declaration) {
    declaration = ts.factory.createFunctionDeclaration(undefined, undefined, undefined, undefined, [], undefined, undefined);
    Object.assign(declaration, { parent: file });
    const { params = {}, rest, returns } = described;
    const calls = (Object.entries(params) as [string, ParameterEffects][]).flatMap(([key, { runs }]) => (key !== "*" && runs === "now" ? [Number(key)] : []));
    const promise = promiseOf(described);
    known.set(declaration, {
      name: "a function in an effect file",
      described,
      effects: effectsOfEntry(described),
      ...(promise && { errors: { throws: described.effects.includes("throws"), rejects: promise.effects.includes("throws") } }),
      ...placesOf(described),
      ...(calls.length > 0 && { calls }),
      ...(rest !== undefined && { rest }),
      ...ownershipOf(returns),
    });
    byFile.set(file, declaration);
  }
  return declaration;
};

/** Whose object it is that a function returns. */
const ownershipOf = (returns: ValueEffects | undefined): Pick<Builtin, "returns"> => {
  if (typeof returns !== "object") return returns === undefined ? {} : { returns };
  return returns.param !== undefined ? { returns: returns.param } : returns.new ? { returns: "new" } : {};
};

const declarations = new WeakMap<FunctionEffects, WeakMap<ts.SourceFile, ts.SignatureDeclaration>>();

export const effectsIn = (declaration: ts.SignatureDeclaration): FunctionEffects | undefined => {
  const builtin = known.get(declaration);
  return builtin === "none" ? undefined : builtin?.described;
};

/** Undefined for a function that is not listed, so that nothing is known about it. */
export const builtinOf = ({ program, checker, settings }: Context, declaration: ts.SignatureDeclaration): Builtin | undefined => {
  let found = known.get(declaration);
  if (!found) {
    const name = nameOf(checker, declaration);
    // Another library can have, say, its own `Array.map`.
    const origin = originOf(program, declaration);
    // `window.atob` is the same as `atob`.
    const own = name.replace(/^Window(?:OrWorkerGlobalScope)?\./, "");
    const short = origin === undefined || origin === "browser" ? own : withModule(declaration, own);
    const added = origin && additions[origin]().get(short);
    const entry =
      (origin === "browser" ? standard().get(name) : undefined) ??
      (added && { ...added, onlyIn: origin }) ??
      (origin && (shared().get(short) ?? shared().get(withoutModule(declaration, short)))) ??
      (IMPURE.test(name) ? { effects: [name.startsWith("Console.") ? DEFAULT_NAMES.log : DEFAULT_NAMES.dom] } : undefined);
    // A function of the project with the same name is not the one that `globals` is about.
    found = entry ? { ...entry, name, ...(origin && { global: entry.js ?? globalNameOf(short) }) } : "none";
    known.set(declaration, found);
  }
  if (found === "none" || (found.onlyIn && settings.platform && !settings.platform.includes(found.onlyIn))) return undefined;
  return withGlobals(found, settings.globals);
};

/** Who declares something that is not part of a library. The types of JavaScript come with those of browsers. */
export const originOf = (program: ts.Program, declaration: ts.Declaration): PlatformName | undefined => {
  if (isStandardLibrary(program, declaration)) return "browser";
  const file = declaration.getSourceFile();
  const [, name] = file.fileName.split(PLATFORM_FOLDER);
  if (name !== undefined) return name === "cloudflare.d.ts" ? "cloudflare" : "node";
  const [, own, folder] = /^.*\/node_modules\/(@types\/node|undici-types|@cloudflare\/workers-types)\/|(\/node_modules\/)/s.exec(file.fileName) ?? [];
  // `@types/node` takes `fetch` and what belongs to it from `undici-types`.
  if (own !== undefined) return own.startsWith("@cloudflare") ? "cloudflare" : "node";
  return folder === undefined && file.isDeclarationFile && isFromWrangler(file.text) ? "cloudflare" : undefined;
};

/** Whether `wrangler types` wrote this file. It tells so in the comments at the start. */
const isFromWrangler = (text: string): boolean => {
  const lines = text.slice(0, 10_000).split("\n").map((line) => line.trim());
  const end = lines.findIndex((line) => line !== "" && !/^\/[/*]/.test(line));
  return lines.slice(0, end === -1 ? undefined : end).some((line) => line.startsWith("// Runtime types generated with workerd@"));
};

/** The module that a declaration is in: `fs` for `declare module "node:fs"`. What is in `declare global` in there is in none. */
const moduleAround = (declaration: ts.Declaration): string | undefined => {
  const around = ts.findAncestor(declaration, (node): node is ts.ModuleDeclaration => ts.isModuleDeclaration(node) && (ts.isStringLiteral(node.name) || node.name.text === "global"));
  return around && ts.isStringLiteral(around.name) ? around.name.text.replace(/^node:/, "") : undefined;
};

/** `new URL` for `new url.URL`. Node.js has its globals in modules too, and its types declare some only there. */
const withoutModule = (declaration: ts.Declaration, name: string): string => {
  const [, start = "", own = ""] = /^(new )?(.*)$/s.exec(name) ?? [];
  const module = moduleAround(declaration);
  return start + (module !== undefined && own.startsWith(`${module}.`) ? own.slice(module.length + 1) : own).replace(/^webcrypto\./, "");
};

/** The name in the lists of Node.js and Cloudflare Workers. The types of a package can also be in modules without a name. */
const withModule = (declaration: ts.Declaration, name: string): string => {
  const module = moduleAround(declaration);
  const [, start = "", quoted, rest = ""] = /^(new )?("[^"]*"\.?)?(.*)$/s.exec(name) ?? [];
  // `"node:fs".readFileSync`, or only `"node:assert"` for what the module itself is.
  const own = quoted !== undefined && rest === "" ? (module ?? quoted) : rest;
  // `declare module "path" { namespace path { ... } export = path }`
  const isWithModule = module === undefined || own === module || own.startsWith(`${module}.`);
  return start + (isWithModule ? own : `${module}.${own}`);
};

/** Whether this is `util.inherits` of Node.js, which makes the prototype of one class the parent of that of another. */
export const isInherits = (context: Context, declaration: ts.SignatureDeclaration): boolean => {
  const builtin = builtinOf(context, declaration);
  return builtin !== undefined && withModule(declaration, builtin.name) === "util.inherits";
};

/** When a purer answer holds. Regular expressions and texts are handled where it is checked what may be changed. */
const CONDITIONS: Record<string, (context: Context, call: Call) => boolean> = {
  "it has arguments": (_, call) => argumentsOf(call).length > 0 && !ts.isSpreadElement(argumentsOf(call)[0]!),
  "there is no argument 0": (_, call) => argumentsOf(call).length === 0,
  "argument 1 is empty": (_, call) => {
    const [module, imports] = argumentsOf(call);
    if ([module, imports].some((argument) => argument && ts.isSpreadElement(argument))) return false;
    return !imports || (ts.isObjectLiteralExpression(unwrap(imports)) && (unwrap(imports) as ts.ObjectLiteralExpression).properties.length === 0);
  },
  "there is no argument 1": (_, call) => argumentsOf(call).length < 2 && !argumentsOf(call).some(ts.isSpreadElement),
  // An element with a dash in its name is made by code of the page.
  "argument 0 is the name of an element of HTML": (_, call) => {
    const [name] = argumentsOf(call);
    return name !== undefined && ts.isStringLiteralLike(name) && /^[a-z]\w*$/i.test(name.text);
  },
  "argument 0 is not an object": ({ checker }, call) => isMissingOr(call, (argument) => isPrimitive(checker, argument)),
  "argument 0 is not an ArrayBuffer or SharedArrayBuffer": ({ checker }, call) =>
    isMissingOr(call, (argument) => {
      const type = checker.getTypeAtLocation(argument);
      return isPrimitive(checker, argument) || checker.isArrayType(type) || checker.isTupleType(type) || /Array$/.test(type.symbol?.name ?? "");
    }),
};

const isMissingOr = (call: Call, isMeant: (argument: ts.Expression) => boolean): boolean => {
  const [first] = argumentsOf(call);
  return !first || (!ts.isSpreadElement(first) && isMeant(first));
};

/** The same for one call. */
export const builtinIn = (context: Context, call: Call, declaration: ts.SignatureDeclaration): Builtin | undefined => {
  const builtin = builtinOf(context, declaration);
  if (!builtin?.unless || isIndirect(call)) return builtin;
  return builtin.unless.reduce<Builtin>(
    (all, { when, ...purer }) => (CONDITIONS[when]?.(context, call) ? { ...all, ...purer } : all),
    builtin,
  );
};

/** Whether an argument is at one of these positions. */
export const isAt = ({ rest }: Pick<Builtin, "rest">, index: number, places: readonly Place[] = []): boolean =>
  places.includes(index) || (rest !== undefined && index > rest && places.includes(rest));

/** Whether an argument can be a callback. If that is not clear, it is. */
export const isCallbackAt = (builtin: Builtin, call: Call, argument: ts.Expression): boolean => {
  const args = argumentsOf(call);
  const index = args.indexOf(argument);
  // `bind.call(f, object)` only makes another function.
  if (isIndirect(call) && /^\w*Function\.bind$/.test(builtin.name)) return false;
  if (isIndirect(call) || args.slice(0, index + 1).some(ts.isSpreadElement)) return true;
  return isAt(builtin, index, [...(builtin.calls ?? []), ...(builtin.later ?? [])]);
};

/** What a call passes at these places. It is undefined if that is not clear. */
export const objectsAt = (call: Call, places: readonly Place[], rest?: number): (ts.Expression | undefined)[] => {
  const args = argumentsOf(call);
  if (rest !== undefined && places.includes(rest) && !isIndirect(call)) {
    return objectsAt(call, [...places, ...args.keys()].filter((place, index, all) => (typeof place !== "number" || places.includes(place) || place > rest) && all.indexOf(place) === index));
  }
  const method = unwrap(ts.isTaggedTemplateExpression(call) ? call.tag : call.expression);
  const receiver = !ts.isNewExpression(call) && isPropertyOrElement(method) ? method.expression : undefined;
  return places.flatMap((place) => {
    // `push.call(list, 1)` changes `list`.
    if (isIndirect(call)) {
      const isCall = ts.isPropertyAccessExpression(method) && method.name.text === "call";
      const index = place === "this" ? 0 : place + 1;
      if ((place !== "this" && !isCall) || args.slice(0, index + 1).some(ts.isSpreadElement)) return [undefined];
      return args[index] ? [args[index]] : place === "this" ? [undefined] : [];
    }
    if (place === "this") return [receiver];
    // A tag gets the text first.
    const index = ts.isTaggedTemplateExpression(call) ? place - 1 : place;
    if (args.slice(0, index + 1).some(ts.isSpreadElement)) return [undefined];
    // Without an argument, there is nothing to change.
    return args[index] ? [args[index]] : [];
  });
};

/**
 * Whether an expression is a regular expression without the flags `g` and `y`.
 * With those, methods such as `test` change the position where they go on.
 */
export const isStatelessRegExp = (checker: ts.TypeChecker, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (ts.isRegularExpressionLiteral(node)) return !/[gy]/.test(node.text.slice(node.text.lastIndexOf("/")));
  if (ts.isNewExpression(node) || ts.isCallExpression(node)) {
    const [pattern, flags] = argumentsOf(node);
    if (!ts.isIdentifier(node.expression) || node.expression.text !== "RegExp" || !pattern || !isPrimitive(checker, pattern)) return false;
    return !flags || (ts.isStringLiteralLike(flags) && !/[gy]/.test(flags.text));
  }
  if (!ts.isIdentifier(node)) return false;
  const declaration = symbolOf(checker, node)?.valueDeclaration;
  const value = declaration && ts.isVariableDeclaration(declaration) ? initialValue(checker, declaration) : undefined;
  return value !== undefined && isStatelessRegExp(checker, value);
};
