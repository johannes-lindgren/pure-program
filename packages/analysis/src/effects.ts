/**
 * What the functions of a library do, as `.d.ts` files say what their types are.
 * `effects` in the config has this for each library, and `pure-program generate`
 * writes it.
 */
import { EFFECTS, type Effect } from "@pure-program/core/effects";
import type { Place } from "./catalog.js";
import type { ReadFiles } from "./digest.js";
import { distance } from "./spelling.js";
import type { Platform, Target } from "./resolve.js";

/**
 * What a function does with an argument from its caller. This is about functions,
 * and objects with functions inside, so anything else needs no description.
 *
 * It has the same shape at every level: what the argument gets is a value of the
 * library again, and that can be a function with arguments from the caller.
 */
export interface ParameterEffects {
  /**
   * Whether it can run during the call. What it does is then a part of what the
   * call does. With `"later"`, it can only run after that, if at all. If nothing
   * says when, it is now.
   */
  runs?: "now" | "later" | undefined;
  /**
   * The only effects that it may have, now or later, for the rule `allowed-effects`.
   * With an empty list, it has to be pure. Without a list, it can do anything.
   */
  effects?: readonly Effect[];
  /** For a promise instead of a function: the most that it may do. */
  promise?: PromiseEffects | undefined;
  /** What it gets, by position. `"*"` stands for all others. A function that it gets is unknown if it is not described. */
  params?: Positions<ValueEffects>;
  /** What the library does with a function that it returns. If nothing is known about that, it runs too. */
  returns?: ParameterEffects;
  /** What the library does with functions inside of it, by name. `"*"` stands for all others. Without this, they run when it does. */
  inside?: Readonly<Record<string, ParameterEffects>> | undefined;
}

export interface Positions<Item> {
  readonly [position: number]: Item;
  readonly "*"?: Item;
}

/**
 * Something that a function does. Most effects are only a name, which anyone can
 * make up. Two are about an argument, or about `this`, because the checker has to
 * follow where objects come from:
 *
 * - `mutates`: it changes the object. That is no effect for a caller that created it.
 * - `escapes`: something keeps a reference to the object after the call, such as
 *   a cache, another argument or a field of `this`. Who created the object can then
 *   no longer change it without others noticing.
 */
export type DeclaredEffect = Effect | Mutates | Escapes;
export interface Mutates {
  mutates: Place;
}
export interface Escapes {
  escapes: Place;
}

/**
 * What a promise does to who waits for it, or in `params`, the most that it may do.
 * That can only be `"throws"`, if it can be rejected. With an empty list, it never is.
 */
export interface PromiseEffects {
  effects: readonly "throws"[];
}

/** What a function does. In an entry that `pure-program generate` made, what is left out does not happen. */
export interface FunctionEffects {
  /**
   * Everything that it does besides returning a value: `["network", "throws", { mutates: 0 }]`.
   * The list is complete, so what is not in it does not happen. It does not include
   * what functions that are passed to it do.
   */
  effects: readonly DeclaredEffect[];
  /** What it does with functions that are passed to it, by position. `"*"` stands for all others. One that is not described runs now. */
  params?: Positions<ParameterEffects>;
  /** The arguments that it passes on to a function that is passed to it, which can call them. */
  passesOn?: readonly Place[];
  /** The same for functions inside of the arguments. */
  passesOnInside?: readonly Place[];
  /** The position of the parameter that takes all further arguments. */
  rest?: number;
  /** What it returns. Without this, that is not known. */
  returns?: ValueEffects;
  /**
   * The version of the library that a person checked this entry for. It does not
   * count for other versions. With `"*"`, it does. In a file that was made by
   * `pure-program generate`, only entries with this are kept.
   */
  reviewed?: string;
}

/**
 * What a person writes about a function. What it leaves out, at any depth, comes
 * from what `pure-program generate` found, or from the code if that can be read.
 * If neither tells, it is unknown, so that the function could do anything.
 */
export interface WrittenEffects extends Partial<FunctionEffects> {
  /**
   * Whether the library can be without this function, for a declaration that
   * several versions share. Otherwise, a function that its types do not have is a mistake.
   */
  optional?: boolean;
  /** What `pure-program generate` found for the same function. It writes this, and `withChanges` does. */
  generated?: FunctionEffects;
}

/**
 * A value that a library gives: what a function returns, or passes to a function
 * of its caller. `"new"` is something that was created in the call, so that its
 * caller may change it, and `"primitive"` is a text, a number or the like.
 */
export type ValueEffects = "new" | "primitive" | ObjectEffects;

/** With `effects`, it is a function, and all fields of one can be there. */
export interface ObjectEffects extends Partial<Omit<FunctionEffects, "reviewed">> {
  /** It is the argument at this position. Without `effects`, calling it calls that argument. With them, it can also be a part of it. */
  param?: Place;
  /** The same as `"new"`, for a value of which there is more to say. */
  new?: true;
  /**
   * It is a promise, which does this. Without it, `"throws"` in the effects of the
   * function that returns it stands for both: the function can throw, and the promise can be rejected.
   */
  promise?: PromiseEffects;
  /** The values inside of it, by name. `"*"` stands for all others. For a promise, those of what it resolves to. */
  inside?: Readonly<Record<string, ValueEffects>>;
  /** For a function: the arguments of the function that gave it which it can call. `"*"` stands for all of them, which is so if nothing is known. */
  keeps?: readonly (Place | "*")[];
  /** The same for functions inside of those arguments. */
  keepsInside?: readonly (Place | "*")[];
  /** Whether the library can be without it, for a declaration that several versions share. */
  optional?: boolean;
}

/** What importing a module does. */
export interface ImportEffects {
  effects: readonly Effect[];
  /**
   * The names of functions with an effect, such as `toString` or a getter, that
   * JavaScript calls by itself. The import creates objects with these, and does
   * not run them. Code that uses those objects can.
   */
  hidden?: readonly string[];
  /** The same as for a function. */
  reviewed?: string;
}

/** What is behind one import path. */
export interface EntryPoint {
  /** What importing it does. */
  import?: ImportEffects;
  /** For a CommonJS module, `x.default.f` can stand for `x.f`. */
  commonJs?: boolean;
  /**
   * By name, such as `add`, `vec3.add`, or for a method, `Duration.add`. A class
   * stands for its constructor, and `"*"` for all others.
   */
  functions?: Readonly<Record<string, WrittenEffects>>;
}

/** How a declaration was made. One that was made in another way does not count. */
export interface MadeWith {
  /** The version of pure-program that made it. */
  checker: string;
  /** Goes up when declarations say more than before, so that the old ones have to be made again. */
  format: number;
  /** The setting with this name. */
  productionOnly: boolean;
  /** The same. */
  platform: Platform;
}

/** What `pure-program generate` adds, to see whether the declaration fits what is installed. */
export interface Origin extends MadeWith {
  package: string;
  version: string;
  /** The versions of other packages that it uses, by the import that leads there. */
  dependencies: Readonly<Record<string, string>>;
  /** The files that were read, by the same imports, with `"."` for the library itself. */
  files: Readonly<Record<string, ReadFiles>>;
}

/** The declaration for one import path of a library. */
export interface LibraryEffects extends EntryPoint, Partial<Origin> {}

/** A declaration that `pure-program generate` made. */
export interface MadeEffects extends EntryPoint, Origin {
  import: ImportEffects;
  functions: Readonly<Record<string, WrittenEffects>>;
}

/**
 * What functions of JavaScript and the platform do, by name: `Math.random`,
 * `new Date`, `Array.prototype.push`. The list of an entry replaces the default
 * one as a whole. What its function calls and returns stays as it is.
 */
export type GlobalEffects = Readonly<Record<string, Pick<FunctionEffects, "effects">>>;

/** The declaration of a library, or if a repository has several versions of it, one for each. */
export type VersionedEffects = LibraryEffects | readonly LibraryEffects[];

/** Declarations by import path, without the globals. */
export type Libraries = Readonly<Record<string, VersionedEffects | false>>;

/**
 * Declarations by import path, exactly as in the import: `react/jsx-runtime` is
 * another one than `react`. An effects package exports this, and `effects` in the
 * config takes it.
 *
 * - `false` takes back what came before, such as from `extends`.
 * - A list has several versions of one library, each with its `version`. The one
 *   that is installed counts, or if there is none, the first.
 * - In a path, `*` stands for any text: `{ "*.css": { import: { effects: [] } } }`.
 * - A function of the project itself goes under the path of its file, from the
 *   folder of the config: `{ "src/memo.ts": { functions: { memo: { effects: [] } } } }`.
 * - `globals` is not an import path. It has what JavaScript and the platform have.
 */
export interface Effects {
  readonly [path: string]: VersionedEffects | GlobalEffects | false | undefined;
  readonly globals?: GlobalEffects;
}

export const FORMAT = 9;

export const madeWith = (checker: string, { productionOnly, platform }: Target): MadeWith => ({ checker, format: FORMAT, productionOnly, platform });

export const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);

/** Whether `pure-program generate` made it, and not a person. */
export const isMade = (library: LibraryEffects): library is MadeEffects => library.checker !== undefined;

export const hasVersions = (library: VersionedEffects): library is readonly LibraryEffects[] => Array.isArray(library);

/** The declarations for all versions. */
export const versionsOf = (library: VersionedEffects | false): readonly LibraryEffects[] => (library === false ? [] : hasVersions(library) ? library : [library]);

/** Whether a value is right, or if it is not, where in it the mistake is. */
type Check = (value: unknown) => boolean | string;

const isText: Check = (value) => typeof value === "string";
const isPosition: Check = (value) => Number.isInteger(value) && (value as number) >= 0;
const isPlace: Check = (value) => value === "this" || isPosition(value);
const optional =
  (check: Check): Check =>
  (value) =>
    value === undefined ? true : check(value);
const listOf =
  (isItem: Check): Check =>
  (value) =>
    Array.isArray(value) && value.every((item) => isItem(item) === true);
const isFlag = optional((value) => typeof value === "boolean");
const isPlaces = optional(listOf(isPlace));
const isAnyPlaces = optional(listOf((value) => value === "*" || isPlace(value) === true));
const lettersOf = (name: string): string => name.toLowerCase().replace(/[^a-z]/g, "");
const isSimilar = (name: string, effect: string): boolean => distance(lettersOf(name), lettersOf(effect)) <= Math.floor(effect.length / 5);
/** The effects that are about an argument. */
const ABOUT_ARGUMENTS = ["mutates", "escapes"] as const;
/** An effect can have any name, but `"unknow"` is a mistake, and so is `"mutates"` without telling what. */
const isNameOfEffect = (name: string): boolean =>
  /^[^\s,()]+$/.test(name) && EFFECTS.every((effect) => effect === name || !isSimilar(name, effect)) && !ABOUT_ARGUMENTS.some((effect) => isSimilar(name, effect));
/** Effect files have the same few names thousands of times. */
const knownNames = new Map<string, boolean>();
const isName: Check = (value) => {
  if (typeof value !== "string") return false;
  const isRight = knownNames.get(value) ?? isNameOfEffect(value);
  knownNames.set(value, isRight);
  return isRight;
};
const isEffect: Check = (value) =>
  isRecord(value) ? Object.keys(value).length === 1 && ABOUT_ARGUMENTS.some((effect) => Object.hasOwn(value, effect) && isPlace(value[effect]) === true) : isName(value);
const isEffects = listOf(isEffect);

/** A record of which the keys fit, and all values are right. */
const recordOf =
  (isKey: (key: string) => boolean, isItem: Check): Check =>
  (value) => {
    if (!isRecord(value)) return false;
    for (const [key, item] of Object.entries(value)) {
      if (!isKey(key)) return key;
      const result = isItem(item);
      if (result !== true) return result === false ? key : `${key}.${result}`;
    }
    return true;
  };
const positionsOf = (isItem: Check): Check => recordOf((key) => key === "*" || /^(?:0|[1-9]\d*)$/.test(key), isItem);
const namesOf = (isItem: Check): Check => recordOf(() => true, isItem);
const shapeOf =
  (fields: () => Record<string, Check>): Check =>
  (value) =>
    isRecord(value) ? (findMistake(value, fields()) ?? true) : false;

const isParameter: Check = shapeOf(() => PARAMETER_FIELDS);
const isObject: Check = shapeOf(() => OBJECT_FIELDS);
const isValue: Check = (value) => {
  if (value === "new" || value === "primitive") return true;
  const result = isObject(value);
  if (result !== true) return result;
  const { optional: _, ...others } = value as ObjectEffects;
  return Object.values(others).some((field) => field !== undefined);
};

const isPromise: Check = shapeOf(() => ({ effects: listOf((effect) => effect === "throws") }));

const PARAMETER_FIELDS: Record<keyof ParameterEffects, Check> = {
  runs: optional((value) => value === "now" || value === "later"),
  effects: optional(listOf(isText)),
  promise: optional(isPromise),
  params: optional(positionsOf(isValue)),
  returns: optional(isParameter),
  inside: optional(namesOf(isParameter)),
};

const FIELDS: Record<keyof WrittenEffects, Check> = {
  effects: optional(isEffects),
  params: optional(positionsOf(isParameter)),
  passesOn: isPlaces,
  passesOnInside: isPlaces,
  rest: optional(isPosition),
  returns: optional(isValue),
  reviewed: optional(isText),
  optional: isFlag,
  generated: optional((value) => findMistake(value, FIELDS) ?? findGap(value as WrittenEffects) ?? true),
};

const { reviewed: _, optional: __, generated: ___, ...OF_FUNCTION } = FIELDS;
const OBJECT_FIELDS: Record<keyof ObjectEffects, Check> = {
  ...OF_FUNCTION,
  param: optional(isPlace),
  new: optional((value) => value === true),
  promise: optional(isPromise),
  inside: optional(namesOf(isValue)),
  keeps: isAnyPlaces,
  keepsInside: isAnyPlaces,
  optional: isFlag,
};

/** Those that an entry in `globals` can have. */
const GLOBAL_FIELDS: Record<keyof GlobalEffects[string], Check> = { effects: isEffects };

const IMPORT_FIELDS: Record<keyof ImportEffects, Check> = { effects: listOf(isName), hidden: optional(listOf(isText)), reviewed: optional(isText) };

const LIBRARY_FIELDS: Record<keyof LibraryEffects, Check> = {
  package: optional(isText),
  version: optional(isText),
  checker: optional(isText),
  format: optional(isPosition),
  productionOnly: isFlag,
  platform: optional((value) => value === "browser" || value === "node"),
  dependencies: optional((value) => isRecord(value) && Object.values(value).every(isText)),
  files: optional((value) => isRecord(value) && Object.values(value).every((files) => isRecord(files) && isText(files.digest) && Array.isArray(files.names) && files.names.every(isText))),
  import: optional((value) => findMistake(value, IMPORT_FIELDS) === undefined),
  commonJs: isFlag,
  functions: optional(isRecord),
};

export const isAboutArgument = (effect: DeclaredEffect): effect is Mutates | Escapes => typeof effect === "object";

/** The arguments that a function changes. */
export const mutatedBy = ({ effects }: Pick<FunctionEffects, "effects">): readonly Place[] => effects.flatMap((effect) => (isAboutArgument(effect) && "mutates" in effect ? [effect.mutates] : []));

/** The arguments that something keeps after the call. */
export const escapingIn = ({ effects }: Pick<FunctionEffects, "effects">): readonly Place[] => effects.flatMap((effect) => (isAboutArgument(effect) && "escapes" in effect ? [effect.escapes] : []));

/** Whether an effect says that something outside changes, so that an argument can be kept there. */
const isOutside = (effect: DeclaredEffect): boolean => !isAboutArgument(effect) && effect !== "throws" && effect !== "readsMutable" && effect !== "readsReactive";

/** Whether an argument that escapes can end up somewhere else than in the arguments that the function changes. */
export const keepsOutside = (entry: Pick<FunctionEffects, "effects">): boolean => mutatedBy(entry).length === 0 || entry.effects.some(isOutside);

/** What is said about the promise that a function returns. */
export const promiseOf = ({ returns }: Pick<FunctionEffects, "returns">): PromiseEffects | undefined => (typeof returns === "object" ? returns.promise : undefined);

/** What is said about the value that a function returns, besides that it is a promise. */
export const resultOf = ({ returns }: Pick<FunctionEffects, "returns">): ValueEffects | undefined =>
  typeof returns === "object" && Object.entries(returns).every(([key, field]) => key === "promise" || field === undefined) ? undefined : returns;

/** The effects of an entry that are only a name. If it does not say where an argument is kept, that is a side effect. */
export const effectsOfEntry = (entry: Pick<FunctionEffects, "effects" | "returns">): readonly Effect[] => {
  const own = entry.effects.filter((effect): effect is Effect => !isAboutArgument(effect));
  // For the function as a whole, an error is an error, also if it comes later.
  const names = promiseOf(entry)?.effects.includes("throws") && !own.includes("throws") ? [...own, "throws" as const] : own;
  return escapingIn(entry).length > 0 && keepsOutside(entry) && !names.some(isOutside) ? [...names, "sideEffect"] : names;
};

/** Puts lists of effects together, in a fixed order. */
export const unite = (...lists: readonly (readonly DeclaredEffect[])[]): readonly DeclaredEffect[] => {
  const orderOf = (effect: DeclaredEffect): string => (isAboutArgument(effect) ? ("mutates" in effect ? `1 ${effect.mutates}` : `2 ${effect.escapes}`) : `0 ${effect}`);
  const all = new Map(lists.flat().map((effect) => [orderOf(effect), effect]));
  return [...all].sort(([a], [b]) => (a < b ? -1 : 1)).map(([, effect]) => effect);
};

/** Changes all functions that an entry is about, but not the entry itself. */
export const mapFunctions = <T extends Partial<FunctionEffects>>(entry: T, change: (entry: FunctionValue) => FunctionEffects): T => {
  const ofValue = (value: ValueEffects): ValueEffects => {
    if (typeof value !== "object") return value;
    const own = isFunctionValue(value) ? (change(value) as ObjectEffects) : value;
    return own.inside ? { ...own, inside: mapValues(own.inside, ofValue) } : own;
  };
  const ofParameter = (parameter: ParameterEffects): ParameterEffects => ({
    ...parameter,
    ...(parameter.params && { params: mapValues(parameter.params, ofValue) }),
    ...(parameter.returns && { returns: ofParameter(parameter.returns) }),
    ...(parameter.inside && { inside: mapValues(parameter.inside, ofParameter) }),
  });
  return { ...entry, ...(entry.params && { params: mapValues(entry.params, ofParameter) }), ...(entry.returns !== undefined && { returns: ofValue(entry.returns) }) };
};

const mapValues = <Item, T extends object>(all: T, change: (value: Item) => Item): T =>
  Object.fromEntries(Object.entries(all).map(([key, value]) => [key, change(value as Item)])) as T;

/** Leaves out what does not say anything. */
export const toEntry = <T extends FunctionEffects | ImportEffects>({ effects, ...all }: T): T => {
  const { params, ...rest } = mapFunctions(all as Partial<FunctionEffects>, toEntry);
  // If a part of a function is unknown, it can call everything, so "none" would only be confusing.
  const isTelling = params && (Object.keys(params).some((key) => key !== "*") || !effects.includes("unknown"));
  return { effects, ...(isTelling && { params }), ...rest } as unknown as T;
};

/** What is known about calling a value. */
export type FunctionValue = ObjectEffects & FunctionEffects;

export const isFunctionValue = (value: ValueEffects | undefined): value is FunctionValue => typeof value === "object" && value.effects !== undefined;

/** A field that is wrong, or that does not exist. A typing error must not make a function pure. */
const findMistake = (value: unknown, fields: Record<string, Check>): string | undefined => {
  if (!isRecord(value)) return "it";
  for (const key of Object.keys({ ...fields, ...value })) {
    const result = Object.hasOwn(fields, key) ? fields[key]!(value[key]) : false;
    if (result !== true) return result === false ? key : `${key}.${result}`;
  }
  return undefined;
};

/** The place in an entry that was made where it does not say what a function does. There, that is always known, or `"unknown"`. */
const findGap = (entry: WrittenEffects): string | undefined => {
  const inValue = (value: ValueEffects | undefined, isFunction = false): string | undefined => {
    if (typeof value !== "object") return undefined;
    if (value.effects === undefined && (isFunction || saysOfCalling(value))) return "effects";
    return inPart("params", value.params, inParameter) ?? inPart("inside", value.inside, inValue) ?? inPart("", { returns: value.returns }, inValue);
  };
  const inParameter = (parameter: ParameterEffects | undefined): string | undefined => {
    if (!parameter) return undefined;
    if (parameter.runs === undefined) return "runs";
    return inPart("params", parameter.params, inValue) ?? inPart("inside", parameter.inside, inParameter) ?? inPart("", { returns: parameter.returns }, inParameter);
  };
  const inPart = <Item>(field: string, all: object = {}, find: (item: Item) => string | undefined): string | undefined => {
    for (const [key, item] of Object.entries(all)) {
      const gap = find(item as Item);
      if (gap !== undefined) return [field, key, gap].filter((part) => part !== "").join(".");
    }
    return undefined;
  };
  const { reviewed: _, optional: __, generated: ___, ...value } = entry;
  return inValue(value, true);
};

/** Whether something is said about a value that only a function has. */
const saysOfCalling = ({ param: _, new: __, inside: ___, optional: ____, promise: _____, ...others }: ObjectEffects): boolean => Object.values(others).some((field) => field !== undefined);

/** For a function about which nothing is said. It runs, and so does a function that it returns. */
export const UNDESCRIBED: ParameterEffects = { runs: "now" };

/** What happens to a function that a callback returns. */
export const returnedOf = (parameter: ParameterEffects): ParameterEffects | undefined => (parameter === UNDESCRIBED ? UNDESCRIBED : parameter.returns);

/** An entry without gaps. */
export interface Completed {
  entry: FunctionEffects;
  /** What nothing is known about, such as `effects` or `returns.effects`. Because of that, `"unknown"` is among the effects. */
  missing: readonly string[];
}

const completed = new WeakMap<WrittenEffects, Map<FunctionEffects | undefined, Completed>>();

/**
 * Fills in what a person left out from what was made for the same function. It
 * gives the same object each time, by which answers are remembered.
 */
export const complete = (written: WrittenEffects, made?: FunctionEffects): Completed => {
  const known = completed.get(written) ?? new Map<FunctionEffects | undefined, Completed>();
  completed.set(written, known);
  let result = known.get(made);
  if (!result) {
    const { reviewed: _, optional: __, generated: ___, ...own } = written;
    const missing: string[] = [];
    result = { entry: completeFunction(own, made, [], missing), missing };
    known.set(made, result);
  }
  return result;
};

const completeFunction = (written: Partial<FunctionEffects>, made: FunctionEffects | undefined, path: readonly string[], missing: string[]): FunctionEffects => {
  // If a part of it is unknown, what it does not say can happen too.
  const known = made?.effects.includes("unknown") ? undefined : made;
  const all = { ...known, ...withoutGaps(written) };
  const effects = written.effects ?? made?.effects ?? ["unknown"];
  if (written.effects === undefined && !known) missing.push([...path, "effects"].join("."));
  const { returns } = written;
  const result = returns === undefined ? made?.returns : completeValue(returns, made?.returns, [...path, "returns"], missing);
  const params = completeAll(written.params, known?.params, (key) => (known && key !== "*" ? parameterAt(known, Number(key)) : known?.params?.["*"]), (parameter, other, key) => completeParameter(parameter, other, [...path, "params", key], missing));
  return {
    ...all,
    effects,
    ...(params && { params }),
    ...(result !== undefined && { returns: result }),
  };
};

const completeParameter = (written: ParameterEffects, made: ParameterEffects | undefined, path: readonly string[], missing: string[]): ParameterEffects => {
  const runs = written.runs ?? made?.runs ?? "now";
  const returns = written.returns ? completeParameter(written.returns, made?.returns, [...path, "returns"], missing) : made ? made.returns : runs === "now" ? UNDESCRIBED : undefined;
  const params = completeAll(written.params, made?.params, (key) => (made && key !== "*" ? givenAt(made, Number(key)) : made?.params?.["*"]), (value, other, key) => completeValue(value, other, [...path, "params", key], missing));
  const inside = completeAll(written.inside, made?.inside, (key) => insideAt(made?.inside, key), (parameter, other, key) => completeParameter(parameter, other, [...path, "inside", key], missing));
  return { ...withoutGaps(written), runs, ...(params && { params }), ...(returns && { returns }), ...(inside && { inside }) };
};

const completeValue = (written: ValueEffects, made: ValueEffects | undefined, path: readonly string[], missing: string[]): ValueEffects => {
  if (written === "primitive") return written;
  const own: ObjectEffects = written === "new" ? { new: true } : written;
  // Only that it is a promise does not say what is in there.
  if (own.promise && Object.keys(own).every((key) => key === "promise")) return { ...(made === "new" ? { new: true } : typeof made === "object" ? made : {}), promise: own.promise };
  // What a person says that it is goes before what was found.
  const other = typeof made === "object" && own.param === undefined ? made : undefined;
  const inside = completeAll(own.inside, other?.inside, (key) => insideAt(other?.inside, key), (value, found, key) => completeValue(value, found, [...path, "inside", key], missing));
  if (!saysOfCalling(own) && !isFunctionValue(other)) return inside || typeof written === "object" ? { ...own, ...(inside && { inside }) } : written;
  const called = isFunctionValue(other) ? other : undefined;
  const { keeps = called ? called.keeps : EVERY, keepsInside = called ? called.keepsInside : EVERY } = own;
  return { ...own, ...completeFunction(own, called, path, missing), ...(keeps && { keeps }), ...(keepsInside && { keepsInside }), ...(inside && { inside }) };
};

const EVERY = ["*"] as const;

/** Fills in each item, and adds those that only `made` has. */
const completeAll = <Item, All extends object>(written: All | undefined, made: All | undefined, madeAt: (key: string) => Item | undefined, change: (item: Item, made: Item | undefined, key: string) => Item): All | undefined => {
  if (!written) return made;
  const own = written as Readonly<Record<string, Item>>;
  const found = Object.keys(own).map((key) => [key, change(own[key]!, madeAt(key), key)]);
  const others = Object.entries((made ?? {}) as Readonly<Record<string, Item>>).filter(([key]) => !Object.hasOwn(own, key)).map(([key, item]) => [key, Object.hasOwn(own, "*") ? change(own["*"]!, item, key) : item]);
  return Object.fromEntries([...found, ...others]) as All;
};

const withoutGaps = <T extends object>(all: T): T => Object.fromEntries(Object.entries(all).filter(([, value]) => value !== undefined)) as T;

const at = <Item>(positions: Positions<Item> = {}, index: number, rest?: number): Item | undefined =>
  positions[index] ?? (rest !== undefined && index > rest ? positions[rest] : undefined) ?? positions["*"];

/** What an entry says about the argument at this position. */
export const parameterAt = ({ params, rest }: FunctionEffects, index: number): ParameterEffects | undefined => at(params, index, rest);

/** What a function that is passed gets at this position. */
export const givenAt = ({ params }: ParameterEffects, index: number): ValueEffects | undefined => at(params, index);

/** Whether some function in it may only have some effects. */
export const hasLimitIn = (parameter: ParameterEffects): boolean =>
  parameter.effects !== undefined || parameter.promise !== undefined || (parameter.returns !== undefined && hasLimitIn(parameter.returns)) || Object.values(parameter.inside ?? {}).some(hasLimitIn);

/** What is said about something inside, by its name. */
export const insideAt = <Item>(inside: Readonly<Record<string, Item>> = {}, name: string | undefined): Item | undefined =>
  (name !== undefined && Object.hasOwn(inside, name) ? inside[name] : undefined) ?? (Object.hasOwn(inside, "*") ? inside["*"] : undefined);

/** Whether something is said about a parameter, or it only runs now because nothing is: `"maybe"` it is no function at all. */
export type IsRun = boolean | "maybe";

const isRunIn = (entry: FunctionEffects, index: number | undefined, momentOf: (parameter: ParameterEffects) => IsRun): IsRun => {
  if (index !== undefined) {
    const parameter = parameterAt(entry, index);
    return parameter ? momentOf(parameter) : "maybe";
  }
  const { params = {} } = entry;
  return anyOf(Object.values(params).map(momentOf), "*" in params);
};

/** What is not described can run. */
const anyOf = (all: readonly IsRun[], isComplete: boolean): IsRun => all.includes(true) || ((all.includes("maybe") || !isComplete) && "maybe");

/** Whether a function calls the argument at this position, or if that is not known, any argument. */
export const isRunAt = (entry: FunctionEffects, index: number | undefined): IsRun => isRunIn(entry, index, ({ runs }) => runs === "now");

/** Whether something inside of an argument runs. */
export const isInsideRun = ({ runs, inside }: ParameterEffects): IsRun =>
  inside === undefined ? runs === "now" && "maybe" : anyOf(Object.values(inside).map((item) => item.runs === "now" || isInsideRun(item)), "*" in inside);

/** The same for functions inside of the argument. */
export const isInsideRunAt = (entry: FunctionEffects, index: number | undefined): IsRun => isRunIn(entry, index, isInsideRun);

const hintFor = (mistake: string): string => (/(^|\.)promise(\.effects)?$/.test(mistake) ? '. For a promise, that is { effects: ["throws"] } if it can be rejected, and { effects: [] } if it cannot' : /^params\.[^.]+(\.returns|\.inside\.[^.]+)*\.effects$/.test(mistake) ? '. For a function that is passed, it is a list of names, such as ["log"], which is empty if it has to be pure' : /(^|\.)allow$/.test(mistake) ? ". What a function that is passed may do is in `effects` too: { runs: \"now\", effects: [] }" : /(^|\.)(throws|mutates|escapes)$/.test(mistake) ? '. It goes in the list of effects: ["throws", { mutates: 0 }, { escapes: "this" }]' : /(^|\.)effects$/.test(mistake) ? '. It is a list such as ["network", "throws", { mutates: 0 }], which is empty for a function that only depends on what it gets' : mistake.startsWith("params") ? '. For each position, or "*" for all others, it says what happens to a function that is passed: { 0: { runs: "now" } } or { 0: { runs: "later" } }' : mistake === "it" ? ". It has to be an object, such as { effects: [] }" : "");

/** Checks a declaration, where `where` is what to call it in an error. */
export const parseLibraryEffects = (value: unknown, where: string): LibraryEffects => {
  const reject = (mistake: string | undefined, name = ""): void => {
    if (mistake !== undefined) throw new Error(`${where}: ${mistake} is missing or not valid${name}${hintFor(mistake)}`);
  };
  // One of another version can have other fields. It does not count, and says so where it is used.
  if (isRecord(value) && isText(value.checker) && value.format !== FORMAT) return { checker: value.checker as string, format: -1 };

  reject(findMistake(value, LIBRARY_FIELDS));
  const library = value as LibraryEffects;
  for (const [name, entry] of Object.entries(library.functions ?? {})) {
    reject(findMistake(entry, FIELDS) ?? (isMade(library) && entry.reviewed === undefined ? findGap(entry) : undefined), ` in the entry for ${name}`);
  }
  if (isMade(library)) {
    for (const key of ["package", "version", "productionOnly", "platform", "dependencies", "files", "import", "functions"] as const) reject(library[key] === undefined ? key : undefined);
  }
  return library;
};

/** Checks `globals`. What a name stands for is checked with the built-ins. */
export const parseGlobalEffects = (value: unknown, where: string): GlobalEffects => {
  if (!isRecord(value)) throw new Error(`${where} must give the effects of functions by name`);
  for (const [name, entry] of Object.entries(value)) {
    const mistake = findMistake(entry, GLOBAL_FIELDS);
    if (mistake !== undefined) throw new Error(`${where}: ${mistake} is missing or not valid in the entry for ${name}${hintFor(mistake)}`);
  }
  return value as GlobalEffects;
};

/**
 * Changes what a declaration says about the import, or about some functions, and
 * keeps the rest. That is also so for what the new entry of a function leaves out. The changes count for every version of the library, unless they
 * have `reviewed`. In a list, each version is changed.
 *
 *     effects: { ...effects, "fp-ts": withChanges(effects["fp-ts"], { functions: { pipe: { effects: [] } } }) }
 */
export const withChanges = <Library extends VersionedEffects>(library: Library, changes: Pick<EntryPoint, "import" | "functions">): Library extends readonly unknown[] ? readonly LibraryEffects[] : LibraryEffects => {
  const changed = hasVersions(library) ? library.map((version) => changeVersion(version, changes)) : changeVersion(library as LibraryEffects, changes);
  return changed as ReturnType<typeof withChanges<Library>>;
};

const changeVersion = (library: LibraryEffects, { import: imported, functions = {} }: Pick<EntryPoint, "import" | "functions">): LibraryEffects => {
  const { hidden } = library.import ?? {};
  const changed = Object.entries(functions).map(([name, entry]) => {
    const old = library.functions && Object.hasOwn(library.functions, name) ? library.functions[name] : undefined;
    const generated = isMade(library) ? generatedIn(old) : undefined;
    // For another change, what it leaves out comes from the first one.
    const first = old && generated !== old ? old : undefined;
    return [name, { ...first, reviewed: "*", ...entry, ...(generated && { generated }) }];
  });
  return {
    ...library,
    ...(imported !== undefined && { import: { reviewed: "*", ...(hidden && { hidden }), ...imported } }),
    functions: { ...library.functions, ...Object.fromEntries(changed) },
  };
};

/** What `pure-program generate` found for a function, if a person changed the entry or not. */
export const generatedIn = (entry: WrittenEffects | undefined): FunctionEffects | undefined => (entry?.reviewed === undefined ? (entry as FunctionEffects | undefined) : entry.generated);

/** Writes each function on a line of its own, to make changes easy to review. */
export const writeLines = (value: unknown): string => {
  const format = (value: unknown, path: readonly string[]): string => {
    const isEntry = path.at(-2) === "functions" || path.at(-1) === "import";
    const indent = "  ".repeat(path.length + 1);
    // The versions of a library.
    if (Array.isArray(value) && value.some(isRecord) && !isEntry) return `[\n${value.map((item) => indent + format(item, [...path, ""])).join(",\n")}\n${indent.slice(2)}]`;
    if (isEntry || !isRecord(value) || Object.keys(value).length === 0) return spaced(value, JSON.stringify);
    const lines = Object.entries(value).filter(([, item]) => item !== undefined).map(([key, item]) => `${indent}${JSON.stringify(key)}: ${format(item, [...path, key])}`);
    return `{\n${lines.join(",\n")}\n${indent.slice(2)}}`;
  };
  return format(value, []);
};

/** Writes a value on one line. */
export const spaced = (value: unknown, keyOf: (key: string) => string): string => {
  if (Array.isArray(value)) return `[${value.map((item) => spaced(item, keyOf)).join(", ")}]`;
  if (!isRecord(value)) return JSON.stringify(value);
  const fields = Object.entries(value).filter(([, item]) => item !== undefined);
  return fields.length > 0 ? `{ ${fields.map(([key, item]) => `${keyOf(key)}: ${spaced(item, keyOf)}`).join(", ")} }` : "{}";
};
