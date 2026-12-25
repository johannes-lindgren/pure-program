/** Looks up what the functions of standard JavaScript and of browsers do. */
import catalog from "@pure-program/builtins/catalog.json" with { type: "json" };
import type { Effect } from "@pure-program/core";
import ts from "@pure-program/typescript";
import { initialValue, nameOf } from "./callees.js";
import type { Context } from "./context.js";
import { effectsOfEntry, escapingIn, mutatedBy, promiseOf, type FunctionEffects, type GlobalEffects, type ParameterEffects, type ValueEffects } from "./effects.js";
import { isPrimitive } from "./ownership.js";
import { argumentsOf, isIndirect, isPropertyOrElement, isStandardLibrary, symbolOf, unwrap, type Call } from "./syntax.js";

/** The position of an argument, or the object that a method is called on. */
export type Place = number | "this";

/** An entry of the catalog. Its README explains the fields. */
export interface Builtin {
  name: string;
  /** This is from an effect file, which has more fields but does not have all of these. */
  described?: FunctionEffects;
  effects: readonly Effect[];
  /** What it is called in JavaScript, such as `Date.now`. */
  js?: string;
  /** For something from the platform, the name that it has in `globals` of the settings. */
  global?: string;
  /** What it reads or changes outside of the program, such as `clock`. */
  touches?: readonly string[];
  mutates?: readonly Place[];
  stores?: readonly Place[];
  /** For an entry that a person wrote, or of an effect file: what is kept after the call. */
  escapes?: readonly Place[];
  shares?: readonly Place[];
  returns?: Place | "new" | "inside" | "callback" | "primitive";
  calls?: readonly Place[];
  later?: readonly Place[];
  implicit?: Partial<Record<"convert" | "getters" | "iterate" | "then" | "toJSON" | "traps", readonly Place[]>>;
  /** For an entry that tells an error that is thrown from a promise that is rejected: which of those it can be. */
  errors?: { throws: boolean; rejects: boolean };
  /** Position of the parameter that takes all further arguments. */
  rest?: number;
  /** When it throws, for arguments of the right type. */
  throws?: string;
  /** What rules that out. */
  throwsUnless?: string;
  unless?: readonly ({ when: string } & Partial<Omit<Builtin, "name" | "unless">>)[];
}

/** The names of effects of built-ins. The rest of what those do to the outside is a `sideEffect`. */
export const DEFAULT_NAMES = {
  dom: "dom",
  log: "log",
  network: "network",
  random: "random",
  storage: "storage",
  time: "time",
  timer: "timer",
} as const;

/** By what the catalog says that a function touches. */
const TOUCHED: Readonly<Record<string, string>> = { clock: DEFAULT_NAMES.time, random: DEFAULT_NAMES.random };

/** Gives the side effect a name, if that says all of it. */
const named = (entry: Omit<Builtin, "name">): Omit<Builtin, "name"> => {
  const names = entry.touches?.map((touched) => TOUCHED[touched]) ?? [];
  if (names.length === 0 || names.includes(undefined)) return entry;
  return { ...entry, effects: entry.effects.flatMap((effect) => (effect === "sideEffect" ? (names as string[]) : [effect])) };
};

const standard = new Map(Object.entries({ ...catalog.withoutTypeScriptName, ...catalog.functions } as unknown as Record<string, Omit<Builtin, "name">>).map(([name, entry]) => [name, named(entry)]));

/** What browsers and Node.js add to JavaScript. Both declare some of these. */
const LISTED: Record<string, Omit<Builtin, "name">> = {
  ...Object.fromEntries(
    [
      ...["Storage.clear", "Storage.getItem", "Storage.removeItem", "Storage.setItem"].map((name) => [name, DEFAULT_NAMES.storage] as const),
      ...["alert", "confirm", "prompt"].map((name) => [name, DEFAULT_NAMES.dom] as const),
      ...["clearInterval", "clearTimeout", "queueMicrotask", "requestAnimationFrame", "setInterval", "setTimeout"].map((name) => [name, DEFAULT_NAMES.timer] as const),
      ["Performance.now", DEFAULT_NAMES.time] as const,
    ].map(([name, effect]) => [name, { effects: [effect] }]),
  ),
  ...Object.fromEntries(["AbortController", "Headers", "TextDecoder", "TextEncoder", "URL", "URLSearchParams"].map((name) => [`new ${name}`, { effects: [], returns: "new", throws: "when what it gets is not valid" }])),
  // Writing to what these give is not fine: setting the `src` of an image loads it.
  ...Object.fromEntries(["Document.createComment", "Document.createDocumentFragment", "Document.createRange", "Document.createTextNode", "Document.createTreeWalker", "DOMImplementation.createHTMLDocument", "DOMImplementation.hasFeature", "new EventTarget", "new MessageChannel"].map((name) => [name, { effects: [] }])),
  ...Object.fromEntries(["CSS.escape", "CSS.supports", "FormData.has", "Headers.get", "Headers.has", "URLSearchParams.get", "URLSearchParams.has", "URLSearchParams.toString", "URL.canParse", "URL.toJSON", "URL.toString"].map((name) => [name, { effects: [], returns: "primitive" }])),
  ...Object.fromEntries(["TextEncoder.encode", "URLSearchParams.getAll"].map((name) => [name, { effects: [], returns: "new" }])),
  ...Object.fromEntries(["FormData", "Headers", "URLSearchParams"].flatMap((name) => ["entries", "keys", "values", "[Symbol.iterator]"].map((method) => [`${name}.${method}`, { effects: [], returns: "new" }]))),
  ...Object.fromEntries(["FormData.append", "FormData.delete", "FormData.set", "Headers.append", "Headers.delete", "Headers.set", "URLSearchParams.append", "URLSearchParams.delete", "URLSearchParams.set", "URLSearchParams.sort"].map((name) => [name, { effects: [], mutates: ["this"], throws: "when what it gets is not valid" }])),
  // It can remember the start of a character for the next call.
  "TextDecoder.decode": { effects: [], mutates: ["this"], returns: "primitive", throws: "when what it gets is not valid" },
  ...Object.fromEntries(["new Blob", "new CustomEvent", "new DOMParser", "new Event", "new File", "new FormData", "new Request", "new Response", "new WebAssembly.Module", "new XMLSerializer", "WebAssembly.validate"].map((name) => [name, { effects: [], throws: "when what it gets is not valid" }])),
  ...Object.fromEntries(["Element.closest", "Element.getAttribute", "Element.hasAttribute", "Element.matches", "Node.contains", "ParentNode.querySelector", "ParentNode.querySelectorAll", "getComputedStyle", "matchMedia"].map((name) => [name, { effects: ["readsMutable"] }])),
  "Document.createElement": { effects: ["unknown"], unless: [{ when: "argument 0 is the name of an element of HTML", effects: [] }] },
  // Nothing in a document made this way runs or is loaded.
  "DOMParser.parseFromString": { effects: [], throws: "when what it gets is not valid" },
  "new ReadableStream": { effects: ["unknown"], unless: [{ when: "there is no argument 0", effects: [], returns: "new" }] },
  // What it runs at once can only reach what it is given.
  "new WebAssembly.Instance": { implicit: {}, effects: ["unknown"], throws: "when what it gets is not valid", unless: [{ when: "argument 1 is empty", effects: [] }] },
  "NonElementParentNode.getElementById": { effects: ["readsMutable"] },
  atob: { effects: [], returns: "primitive", throws: "when it is not valid" },
  btoa: { effects: [], returns: "primitive", throws: "when it is not valid" },
  fetch: { effects: [DEFAULT_NAMES.network], throws: "when there is no connection, as a promise that is rejected" },
  // The rest of a response comes in while it is read.
  ...Object.fromEntries(["arrayBuffer", "blob", "bytes", "formData", "json", "text"].map((name) => [`Body.${name}`, { effects: [DEFAULT_NAMES.network], throws: "when the connection fails or it is not valid, as a promise that is rejected" }])),
  structuredClone: { effects: [], returns: "new", throws: "when there is a function in it" },
};

/** They can turn what they get into text, and read its properties. */
const READS_ARGUMENTS: Pick<Builtin, "implicit" | "rest"> = { implicit: { convert: [0], getters: [0], iterate: [0] }, rest: 0 };

const PLATFORM = Object.fromEntries(Object.entries(LISTED).map(([name, entry]) => [name, { ...READS_ARGUMENTS, ...entry }]));

/** `Window` and every kind of element have these. */
const IMPURE = /^Console\.|(^|\.)(addEventListener|dispatchEvent|removeEventListener)$/;

/** What `globals` calls something of the platform: `console.log`, and `addEventListener` for every object that has it. */
const globalNameOf = (name: string): string => IMPURE.exec(name)?.[2] ?? name.replace(/^(?:Console|Performance)\./, (type) => type.toLowerCase());

/** All that an entry in `globals` can be about. More than one can have the same name, such as `Function.prototype.call`. */
const byGlobalName = new Map<string, Omit<Builtin, "name">[]>();
for (const [name, entry] of [...[...standard.values()].map((entry) => [entry.js, entry] as const), ...Object.entries(PLATFORM).map(([name, entry]) => [globalNameOf(name), entry] as const)]) {
  if (name !== undefined) byGlobalName.set(name, [...(byGlobalName.get(name) ?? []), entry]);
}

/** Whether it can throw for arguments of the right type. An assignment to a frozen object throws too, and no type tells that. */
export const mayThrow = ({ throws, throwsUnless = "" }: Pick<Builtin, "throws" | "throwsUnless">): boolean =>
  throws !== undefined && !/^(the types are right|nothing is (frozen|detached))$/.test(throwsUnless);

/** What is wrong with the name of an entry. */
export const mistakeInGlobal = (name: string): string | undefined =>
  byGlobalName.has(name) || /^(?:console\.\w+|(?:add|remove)EventListener|dispatchEvent)$/.test(name) ? undefined : `there is no function "${name}", or nothing is known about it`;

const replaced = new WeakMap<GlobalEffects, Map<Builtin, Builtin>>();

/** The list of an entry says everything that the function does. */
const withGlobals = (builtin: Builtin, globals: GlobalEffects = {}): Builtin => {
  if (builtin.global === undefined || !Object.hasOwn(globals, builtin.global)) return builtin;
  const all = replaced.get(globals) ?? new Map<Builtin, Builtin>();
  replaced.set(globals, all);
  let result = all.get(builtin);
  if (!result) {
    const written = globals[builtin.global]!;
    const names = effectsOfEntry(written);
    const { throws: when, throwsUnless, mutates: _, ...others } = builtin;
    // For which arguments it throws is still known, if it does by default.
    const conditions = !names.includes("throws") ? {} : mayThrow(builtin) ? { throws: when!, ...(throwsUnless !== undefined && { throwsUnless }) } : { throws: "always" };
    result = { ...others, ...conditions, effects: names.filter((effect) => effect !== "throws"), ...placesOf(written) };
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
    const isStandard = isStandardLibrary(program, declaration);
    // Another library can have, say, its own `Array.map`.
    const isPlatform = isStandard || declaration.getSourceFile().fileName.includes("/node_modules/@types/node/");
    // `window.atob` is the same as `atob`.
    const short = name.replace(/^Window(?:OrWorkerGlobalScope)?\./, "");
    const entry =
      (isStandard ? standard.get(name) : undefined) ??
      (isPlatform && Object.hasOwn(PLATFORM, short) ? PLATFORM[short] : undefined) ??
      (IMPURE.test(name) ? { effects: [name.startsWith("Console.") ? DEFAULT_NAMES.log : DEFAULT_NAMES.dom] } : undefined);
    // A function of the project with the same name is not the one that `globals` is about.
    found = entry ? { ...entry, name, ...(isPlatform && { global: entry.js ?? globalNameOf(short) }) } : "none";
    known.set(declaration, found);
  }
  return found === "none" ? undefined : withGlobals(found, settings.globals);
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
