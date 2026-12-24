/**
 * What the functions of a library do, as `.d.ts` files say what their types are.
 * `effects` in the config has this for each library, and `pure-program generate`
 * writes it.
 */
import type { Effect } from "@pure-program/core";
import type { Place } from "./builtins.js";
import type { Platform, Target } from "./resolve.js";

/** What a function does. These fields are the same as in the catalog of built-ins. */
export interface FunctionEffects {
  /** What it does besides the things below. It does not include what functions that are passed to it do. */
  effects: readonly Effect[];
  /** The arguments that it changes, or `"this"`. */
  mutates?: readonly Place[];
  /**
   * The arguments that it can call. If a person wrote the entry, and it has none
   * of these four, then the function can call everything that is passed to it.
   */
  calls?: readonly Place[];
  /** The arguments that have functions inside which it can call. */
  callsInside?: readonly Place[];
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
  /**
   * The names of functions with an effect, such as `toString` or a getter, that
   * JavaScript calls by itself. The import creates objects with these, and does
   * not run them. Code that uses those objects can.
   */
  hidden?: readonly string[];
  /** The same as for a function. */
  reviewed?: string;
}

/** What is behind one import path. `"pure"` is short for `{ effects: [] }`. */
export interface EntryPoint {
  /** What importing it does. */
  import?: ImportEffects | "pure";
  /** For a CommonJS module, `x.default.f` can stand for `x.f`. */
  commonJs?: boolean;
  /**
   * By name, such as `add`, `vec3.add`, or for a method, `Duration.add`. A class
   * stands for its constructor. `"*"` stands for all others, and `"pure"` is short
   * for `{ "*": "pure" }`.
   */
  functions?: Readonly<Record<string, FunctionEffects | "pure">> | "pure";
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
  import: ImportEffects | "pure";
  functions: Readonly<Record<string, FunctionEffects | "pure">>;
}

/**
 * Declarations by import path, exactly as in the import: `react/jsx-runtime` is
 * another one than `react`. An effects package exports this, and `effects` in the
 * config takes it.
 *
 * - `"pure"` stands for a library of which the import and all functions are pure.
 * - `false` takes back what came before, such as from `extends`.
 * - In a path, `*` stands for any text: `{ "*.css": "pure" }`.
 * - A function of the project itself goes under the path of its file, from the
 *   folder of the config: `{ "src/memo.ts": { functions: { memo: "pure" } } }`.
 */
export type Effects = Readonly<Record<string, LibraryEffects | "pure" | false>>;

export const FORMAT = 4;

export const madeWith = (checker: string, { productionOnly, platform }: Target): MadeWith => ({ checker, format: FORMAT, productionOnly, platform });

const PURE: { effects: readonly Effect[] } = { effects: [] };

export const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);

/** Whether `pure-program generate` made it, and not a person. */
export const isMade = (library: LibraryEffects): library is MadeEffects => library.checker !== undefined;

const EFFECTS: readonly Effect[] = ["sideEffect", "unknown", "readsReactive", "readsMutable", "throws"];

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
const isPlaces = optional(listOf(isPlace));
const isEffects = listOf((effect) => EFFECTS.includes(effect as Effect));

const FIELDS: Record<keyof FunctionEffects, Check> = {
  effects: isEffects,
  mutates: isPlaces,
  calls: isPlaces,
  callsInside: isPlaces,
  passesOn: isPlaces,
  passesOnInside: isPlaces,
  rest: optional(isPosition),
  returns: optional((value) => value === "new" || value === "primitive" || isPlace(value)),
  result: optional((value) => findMistake(value, { ...FIELDS, keeps: isPlaces, keepsInside: isPlaces }) === undefined),
  reviewed: optional(isText),
};

const IMPORT_FIELDS: Record<keyof ImportEffects, Check> = { effects: isEffects, hidden: optional(listOf(isText)), reviewed: optional(isText) };

const LIBRARY_FIELDS: Record<keyof LibraryEffects, Check> = {
  package: optional(isText),
  version: optional(isText),
  checker: optional(isText),
  format: optional(isPosition),
  productionOnly: optional((value) => typeof value === "boolean"),
  platform: optional((value) => value === "browser" || value === "node"),
  dependencies: optional((value) => isRecord(value) && Object.values(value).every(isText)),
  import: optional((value) => value === "pure" || isRecord(value)),
  commonJs: optional((value) => typeof value === "boolean"),
  functions: optional((value) => value === "pure" || isRecord(value)),
};

/** A field that is wrong, or that does not exist. A typing error must not make a function pure. */
const findMistake = (value: unknown, fields: Record<string, Check>): string | undefined => {
  if (!isRecord(value)) return "it";
  return Object.keys({ ...fields, ...value }).find((key) => !Object.hasOwn(fields, key) || !fields[key]!(value[key]));
};

/** Checks a declaration, where `where` is what to call it in an error. */
export const parseLibraryEffects = (value: unknown, where: string): LibraryEffects => {
  const reject = (mistake: string | undefined, name = ""): void => {
    if (mistake !== undefined) throw new Error(`${where}: ${mistake} is missing or not valid${name}`);
  };
  // One of another version can have other fields. It does not count, and says so where it is used.
  if (isRecord(value) && isText(value.checker) && value.format !== FORMAT) return { checker: value.checker as string, format: -1 };

  reject(findMistake(value, LIBRARY_FIELDS));
  const library = value as LibraryEffects;
  const { import: imported, functions } = library;
  if (isRecord(imported)) reject(findMistake(imported, IMPORT_FIELDS), " in import");
  for (const [name, entry] of isRecord(functions) ? Object.entries(functions) : []) {
    if (entry !== "pure") reject(findMistake(entry, FIELDS), ` in the entry for ${name}`);
  }
  if (isMade(library)) {
    for (const key of ["package", "version", "productionOnly", "platform", "dependencies", "import", "functions"] as const) reject(library[key] === undefined || (library[key] as unknown) === "pure" && key === "functions" ? key : undefined);
  }
  return library;
};

/**
 * Changes what a declaration says about the import, or about some functions, and
 * keeps the rest. The changes count for every version of the library, unless they
 * have `reviewed`.
 *
 *     effects: { ...effects, "fp-ts": withChanges(effects["fp-ts"], { functions: { pipe: "pure" } }) }
 */
export const withChanges = (library: LibraryEffects | "pure", { import: imported, functions = {} }: Pick<EntryPoint, "import" | "functions">): LibraryEffects => {
  const old: LibraryEffects = library === "pure" ? { import: "pure", functions: "pure" } : library;
  const { hidden } = isRecord(old.import) ? (old.import as ImportEffects) : {};
  const changed = Object.entries(allOf(functions)).map(([name, entry]) => [name, { reviewed: "*", ...entryOf(entry) }]);
  return {
    ...old,
    ...(imported !== undefined && { import: { reviewed: "*", ...(hidden && { hidden }), ...entryOf(imported) } }),
    functions: { ...allOf(old.functions ?? {}), ...Object.fromEntries(changed) },
  };
};

/** `"pure"` instead of a list stands for all functions. */
export const allOf = (functions: NonNullable<EntryPoint["functions"]>): Readonly<Record<string, FunctionEffects | "pure">> => (functions === "pure" ? { "*": "pure" } : functions);

export const entryOf = <T extends ImportEffects | FunctionEffects>(entry: T | "pure"): T | typeof PURE => (entry === "pure" ? PURE : entry);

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
