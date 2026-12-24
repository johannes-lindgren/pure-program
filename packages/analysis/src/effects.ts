/**
 * What the functions of a library do, as `.d.ts` files say what their types are.
 * `effects` in the config has this for each library, and `pure-program generate`
 * writes it.
 */
import { EFFECTS, type Effect } from "@pure-program/core";
import type { Place } from "./builtins.js";
import { distance } from "./spelling.js";
import type { Platform, Target } from "./resolve.js";

/** What a function does with an argument that is a function, or has functions inside. */
export interface Callback {
  /**
   * Whether it can run during the call. What it does is then a part of what the
   * call does. With `"later"`, it can only run after that, if at all.
   */
  runs: "now" | "later";
  /** The same for functions inside of the argument, if that is different. */
  inside?: "now" | "later";
  /** The only effects that it may have, now or later, for the rule `allowed-effects`. Without this, it can do anything. */
  allow?: readonly Effect[];
}

/** By position. `"*"` stands for all others, and one that is not there runs now. */
export interface Callbacks {
  readonly [position: number]: Callback;
  readonly "*"?: Callback;
}

/** What a function does. */
export interface FunctionEffects {
  /**
   * What it does besides the things below. It does not include what functions that
   * are passed to it do. An effect can have a name of its own, such as `react:hook`.
   */
  effects: readonly Effect[];
  /** Whether it can throw an error, or return a promise that is rejected. It does not if this is left out. */
  throws?: boolean;
  /** The arguments that it changes, or `"this"`. */
  mutates?: readonly Place[];
  /** When it calls the functions that are passed to it. */
  callbacks?: Callbacks;
  /** The arguments that it passes on to a function that is passed to it, which can call them. */
  passesOn?: readonly Place[];
  /** The same for functions inside of the arguments. */
  passesOnInside?: readonly Place[];
  /** The position of the parameter that takes all further arguments. */
  rest?: number;
  /** What it returns: something new, or what was passed at this place. Without this, that is not known. */
  returns?: Place | "new" | "primitive";
  /** For a function that returns a function, what that one does. */
  result?: ResultEffects;
  /**
   * The version of the library that a person checked this entry for. It does not
   * count for other versions. With `"*"`, it does. In a file that was made by
   * `pure-program generate`, only entries with this are kept.
   */
  reviewed?: string;
}

export interface ResultEffects extends FunctionEffects {
  /** What was passed to the outer function, and can be called by this one. */
  keeps?: readonly Place[];
  /** The same for functions inside of what was passed. */
  keepsInside?: readonly Place[];
}

/** What importing a module does. */
export interface ImportEffects {
  effects: readonly Effect[];
  /** The same as for a function. */
  throws?: boolean;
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
  functions?: Readonly<Record<string, FunctionEffects>>;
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
}

/** The declaration for one import path of a library. */
export interface LibraryEffects extends EntryPoint, Partial<Origin> {}

/** A declaration that `pure-program generate` made. */
export interface MadeEffects extends EntryPoint, Origin {
  import: ImportEffects;
  functions: Readonly<Record<string, FunctionEffects>>;
}

/**
 * What functions of JavaScript and the platform do, by name: `Math.random`,
 * `new Date`, `Array.prototype.push`. An entry replaces what is known by default
 * about its function. What it calls and returns stays as it is.
 */
export type GlobalEffects = Readonly<Record<string, Pick<FunctionEffects, "effects" | "mutates" | "throws">>>;

/** Declarations by import path, without the globals. */
export type Libraries = Readonly<Record<string, LibraryEffects | false>>;

/**
 * Declarations by import path, exactly as in the import: `react/jsx-runtime` is
 * another one than `react`. An effects package exports this, and `effects` in the
 * config takes it.
 *
 * - `false` takes back what came before, such as from `extends`.
 * - In a path, `*` stands for any text: `{ "*.css": { import: { effects: [] } } }`.
 * - A function of the project itself goes under the path of its file, from the
 *   folder of the config: `{ "src/memo.ts": { functions: { memo: { effects: [] } } } }`.
 * - `globals` is not an import path. It has what JavaScript and the platform have.
 */
export interface Effects {
  readonly [path: string]: LibraryEffects | GlobalEffects | false | undefined;
  readonly globals?: GlobalEffects;
}

export const FORMAT = 5;

export const madeWith = (checker: string, { productionOnly, platform }: Target): MadeWith => ({ checker, format: FORMAT, productionOnly, platform });

export const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);

/** Whether `pure-program generate` made it, and not a person. */
export const isMade = (library: LibraryEffects): library is MadeEffects => library.checker !== undefined;

type Check = (value: unknown) => boolean;

const isText: Check = (value) => typeof value === "string";
const isPosition: Check = (value) => Number.isInteger(value) && (value as number) >= 0;
const isPlace: Check = (value) => value === "this" || isPosition(value);
const optional =
  (check: Check): Check =>
  (value) =>
    value === undefined || check(value);
const listOf =
  (isItem: Check): Check =>
  (value) =>
    Array.isArray(value) && value.every(isItem);
const isFlag = optional((value) => typeof value === "boolean");
const isPlaces = optional(listOf(isPlace));
const lettersOf = (name: string): string => name.toLowerCase().replace(/[^a-z]/g, "");
const isSimilar = (name: string, effect: string): boolean => distance(lettersOf(name), lettersOf(effect)) <= Math.floor(effect.length / 5);
/** An effect can have any name, but `"unknow"` is a mistake, and throwing has a field of its own. */
const isEffect: Check = (value) =>
  typeof value === "string" && /^\S+$/.test(value) && value !== "throws" && EFFECTS.every((effect) => effect === value || !isSimilar(value, effect));
const isEffects = listOf(isEffect);

const isMoment: Check = (value) => value === "now" || value === "later";
const CALLBACK_FIELDS: Record<keyof Callback, Check> = { runs: isMoment, inside: optional(isMoment), allow: optional(listOf(isText)) };

const FIELDS: Record<keyof FunctionEffects, Check> = {
  effects: isEffects,
  throws: isFlag,
  mutates: isPlaces,
  callbacks: optional((value) => isRecord(value) && Object.entries(value).every(([key, callback]) => (key === "*" || /^(?:0|[1-9]\d*)$/.test(key)) && findMistake(callback, CALLBACK_FIELDS) === undefined)),
  passesOn: isPlaces,
  passesOnInside: isPlaces,
  rest: optional(isPosition),
  returns: optional((value) => value === "new" || value === "primitive" || isPlace(value)),
  result: optional((value) => findMistake(value, { ...FIELDS, keeps: isPlaces, keepsInside: isPlaces }) === undefined),
  reviewed: optional(isText),
};

/** Those that an entry in `globals` can have. */
const GLOBAL_FIELDS: Record<keyof GlobalEffects[string], Check> = { effects: isEffects, throws: isFlag, mutates: isPlaces };

const IMPORT_FIELDS: Record<keyof ImportEffects, Check> = { effects: isEffects, throws: isFlag, hidden: optional(listOf(isText)), reviewed: optional(isText) };

const LIBRARY_FIELDS: Record<keyof LibraryEffects, Check> = {
  package: optional(isText),
  version: optional(isText),
  checker: optional(isText),
  format: optional(isPosition),
  productionOnly: isFlag,
  platform: optional((value) => value === "browser" || value === "node"),
  dependencies: optional((value) => isRecord(value) && Object.values(value).every(isText)),
  import: optional((value) => findMistake(value, IMPORT_FIELDS) === undefined),
  commonJs: isFlag,
  functions: optional(isRecord),
};

/** Everything that an entry says of a function, with throwing as one of the effects. */
export const effectsOfEntry = ({ effects, throws }: Pick<FunctionEffects, "effects" | "throws">): readonly Effect[] => (throws ? [...effects, "throws"] : effects);

/** The other way around, for an entry in which throwing is among the effects. */
export const toEntry = <T extends FunctionEffects | ImportEffects>({ effects, ...all }: T): T => {
  const { result, callbacks = {}, ...rest } = all as Partial<FunctionEffects>;
  // If a part of a function is unknown, it can call everything, so "none" would only be confusing.
  const isTelling = Object.keys(callbacks).some((key) => key !== "*") || !effects.includes("unknown");
  const others = { ...(isTelling && "callbacks" in all && { callbacks }), ...rest };
  return { effects: effects.filter((effect) => effect !== "throws"), ...(effects.includes("throws") && { throws: true }), ...others, ...(result && { result: toEntry(result) }) } as unknown as T;
};

/** A field that is wrong, or that does not exist. A typing error must not make a function pure. */
const findMistake = (value: unknown, fields: Record<string, Check>): string | undefined => {
  if (!isRecord(value)) return "it";
  return Object.keys({ ...fields, ...value }).find((key) => !Object.hasOwn(fields, key) || !fields[key]!(value[key]));
};

/** What an entry says about the argument at this position. */
export const callbackAt = ({ callbacks = {}, rest }: FunctionEffects, index: number): Callback | undefined => {
  return callbacks[index] ?? (rest !== undefined && index > rest ? callbacks[rest] : undefined) ?? callbacks["*"];
};

/** Whether something is said about a callback, or it only runs now because nothing is: `"maybe"` it is no function at all. */
export type IsRun = boolean | "maybe";

const isRunIn = (entry: FunctionEffects, index: number | undefined, momentOf: (callback: Callback) => IsRun): IsRun => {
  if (index !== undefined) {
    const callback = callbackAt(entry, index);
    return callback ? momentOf(callback) : "maybe";
  }
  const { callbacks = {} } = entry;
  const all = Object.values(callbacks).map(momentOf);
  return all.includes(true) || ((all.includes("maybe") || !("*" in callbacks)) && "maybe");
};

/** Whether a function calls the argument at this position, or if that is not known, any argument. */
export const isRunAt = (entry: FunctionEffects, index: number | undefined): IsRun => isRunIn(entry, index, ({ runs }) => runs === "now");

/** The same for functions inside of the argument. */
export const isInsideRunAt = (entry: FunctionEffects, index: number | undefined): IsRun =>
  isRunIn(entry, index, ({ runs, inside }) => (inside === undefined ? runs === "now" && "maybe" : inside === "now"));

/** The only effects that the argument at this position may have. Undefined if it may have any. */
export const allowedAt = (entry: FunctionEffects, index: number): readonly Effect[] | undefined => callbackAt(entry, index)?.allow;

const hintFor = (mistake: string): string => (mistake === "effects" ? ". It is a list of names, which is empty for a pure function. For a function that can throw, add throws: true" : mistake === "callbacks" ? '. For each position, or "*" for all others, it says when the function runs: { 0: { runs: "now" } } or { 0: { runs: "later" } }' : mistake === "it" ? ". It has to be an object, such as { effects: [] }" : "");

/** Checks a declaration, where `where` is what to call it in an error. */
export const parseLibraryEffects = (value: unknown, where: string): LibraryEffects => {
  const reject = (mistake: string | undefined, name = ""): void => {
    if (mistake !== undefined) throw new Error(`${where}: ${mistake} is missing or not valid${name}${hintFor(mistake)}`);
  };
  // One of another version can have other fields. It does not count, and says so where it is used.
  if (isRecord(value) && isText(value.checker) && value.format !== FORMAT) return { checker: value.checker as string, format: -1 };

  reject(findMistake(value, LIBRARY_FIELDS));
  const library = value as LibraryEffects;
  for (const [name, entry] of Object.entries(library.functions ?? {})) reject(findMistake(entry, FIELDS), ` in the entry for ${name}`);
  if (isMade(library)) {
    for (const key of ["package", "version", "productionOnly", "platform", "dependencies", "import", "functions"] as const) reject(library[key] === undefined ? key : undefined);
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
 * keeps the rest. The changes count for every version of the library, unless they
 * have `reviewed`.
 *
 *     effects: { ...effects, "fp-ts": withChanges(effects["fp-ts"], { functions: { pipe: { effects: [] } } }) }
 */
export const withChanges = (library: LibraryEffects, { import: imported, functions = {} }: Pick<EntryPoint, "import" | "functions">): LibraryEffects => {
  const { hidden } = library.import ?? {};
  const changed = Object.entries(functions).map(([name, entry]) => [name, { reviewed: "*", ...entry }]);
  return {
    ...library,
    ...(imported !== undefined && { import: { reviewed: "*", ...(hidden && { hidden }), ...imported } }),
    functions: { ...library.functions, ...Object.fromEntries(changed) },
  };
};

/** Writes each function on a line of its own, to make changes easy to review. `end` goes after the last one. */
export const writeLines = (value: unknown, { keyOf = JSON.stringify, end = "" }: { keyOf?: (key: string) => string; end?: string } = {}): string => {
  const format = (value: unknown, path: readonly string[]): string => {
    const isEntry = path.at(-2) === "functions" || path.at(-1) === "import";
    if (isEntry || !isRecord(value) || Object.keys(value).length === 0) return spaced(value);
    const indent = "  ".repeat(path.length + 1);
    const lines = Object.entries(value).map(([key, item]) => `${indent}${keyOf(key)}: ${format(item, [...path, key])}`);
    return `{\n${lines.join(",\n")}${end}\n${"  ".repeat(path.length)}}`;
  };
  const spaced = (value: unknown): string => {
    if (Array.isArray(value)) return `[${value.map(spaced).join(", ")}]`;
    if (!isRecord(value)) return JSON.stringify(value);
    const fields = Object.entries(value).filter(([, item]) => item !== undefined);
    return fields.length > 0 ? `{ ${fields.map(([key, item]) => `${keyOf(key)}: ${spaced(item)}`).join(", ")} }` : "{}";
  };
  return format(value, []);
};
