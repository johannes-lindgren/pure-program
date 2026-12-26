/** What browsers, Node.js and Cloudflare Workers add to JavaScript, as plain data that a config can change. This is apart from the analysis, because the config needs it too. */
import { additions, DEFAULT_NAMES, globalNameOf, mayThrow, shared, type Builtin } from "./catalog.js";
import { argumentAt, isRecord, mutates, type DeclaredEffect, type GlobalEffects, type Libraries, type LibraryEffects, type PackageEffects, type PlatformEffects, type WrittenEffects } from "./effects.js";
import { inOrder, isPlatformName, PLATFORM_NAMES, type PlatformName, type PlatformNames } from "./platform-names.js";

/**
 * What code runs on, for the setting `platform`. Each platform is an object that
 * can be copied and changed, and a config can have one of its own:
 *
 *     const tests: Platform = {
 *       ...node,
 *       globals: { ...browser.globals, ...node.globals },
 *       packages: { ...browser.packages, ...node.packages },
 *     };
 */
export interface Platform {
  /** Which build of a package is analysed, if it has several: the one that is made for browsers, Node.js or Cloudflare Workers. */
  readonly build: PlatformName;
  /** What the functions do that code can use without an import, by name. A function that is not listed is unknown. */
  readonly globals: GlobalEffects;
  /** What the functions do of the modules that the platform has, by import path. */
  readonly packages: PackageEffects;
}

/** A function in the lists. */
interface Listed {
  /** Undefined for a global function. */
  module?: string;
  /** What it is called in `globals`, or in the `functions` of its module. */
  name: string;
  /** What the setting `globals` calls it, which has the functions of modules too. */
  key: string;
  effects: readonly DeclaredEffect[];
}

const CONSOLE = "assert clear count countReset debug dir dirxml error group groupCollapsed groupEnd info log table time timeEnd timeLog trace warn".split(" ");

/** Those that the lists leave out, because every object with a method of this name is meant. */
const EVERYWHERE: readonly Listed[] = [
  ...CONSOLE.map((name) => ({ name: `console.${name}`, effects: [DEFAULT_NAMES.log] })),
  ...["addEventListener", "dispatchEvent", "removeEventListener"].map((name) => ({ name, effects: [DEFAULT_NAMES.dom] })),
].map((one) => ({ ...one, key: one.name }));

/** Objects whose names start with a small letter, as those of modules do. */
const OBJECTS = ["console", "performance", "process"];

/** Where code finds a function, by its name in a list: `join` of `node:path` for `path.PlatformPath.join`. */
const placeOf = (listed: string): Pick<Listed, "module" | "name"> => {
  const [, worker] = /^(?:CloudflareWorkersModule\.|new (?=(?:DurableObject|WorkerEntrypoint|WorkflowEntrypoint)$))(.*)$/.exec(listed) ?? [];
  if (worker !== undefined) return { module: "cloudflare:workers", name: worker };
  const name = globalNameOf(listed);
  if (name === "assert") return { module: "node:assert", name: "default" };
  const [, module, own] = /^(?:new )?([a-z][\w:/]*)\.(.*)$/.exec(name) ?? [];
  if (module === undefined || own === undefined || OBJECTS.includes(module)) return { name };
  return { module: module.includes(":") ? module : `node:${module}`, name: own.replace(/^(?:Module\.|_)/, "") };
};

const effectsOf = (entry: Omit<Builtin, "name">): readonly DeclaredEffect[] => [
  ...entry.effects,
  ...(entry.mutates ?? []).map((place) => mutates(argumentAt(place))),
  ...(mayThrow(entry) ? ["throws" as const] : []),
];

const idOf = ({ module = "", name }: Pick<Listed, "module" | "name">): string => `${module.replace(/^node:/, "")} ${name}`;

const listOf = (platform: PlatformName): ReadonlyMap<string, Listed> => {
  const entries = [shared(), additions[platform]()].flatMap((list) => [...list]);
  const listed = entries.map(([name, entry]): Listed => ({ ...placeOf(name), key: globalNameOf(name), effects: effectsOf(entry) }));
  return new Map([...EVERYWHERE, ...listed].map((one) => [idOf(one), one]));
};

const lists: Readonly<Record<PlatformName, ReadonlyMap<string, Listed>>> = { browser: listOf("browser"), node: listOf("node"), cloudflare: listOf("cloudflare") };

const platformOf = (build: PlatformName): Platform => {
  const globals: Record<string, WrittenEffects> = {};
  const packages: Record<string, { functions: Record<string, WrittenEffects> }> = {};
  const all = [...lists[build].values()].sort((one, other) => (one.name < other.name ? -1 : 1));
  for (const { module, name, effects } of all) (module === undefined ? globals : (packages[module] ??= { functions: {} }).functions)[name] = { effects };
  return { build, globals, packages };
};

/** Browsers, with the DOM. */
export const browser: Platform = platformOf("browser");

/** Node.js, with its modules such as `node:path`. */
export const node: Platform = platformOf("node");

/** Cloudflare Workers, with its modules such as `cloudflare:workers`. With the flag `nodejs_compat`, add the functions of `node`. */
export const cloudflare: Platform = platformOf("cloudflare");

/** Whether this is meant as a platform, and not as one for each `tsconfig.json`. */
export const isLikePlatform = (value: unknown): value is Readonly<Record<string, unknown>> => isRecord(value) && ["build", "globals", "packages"].some((key) => Object.hasOwn(value, key));

const UNKNOWN = { effects: ["unknown"] } as const;

/** The same text for the same effect, whatever order its fields are in. */
const textOf = (effect: DeclaredEffect): string => (typeof effect === "string" ? effect : JSON.stringify([effect.kind, Object.entries(effect.target).sort(([one], [other]) => (one < other ? -1 : 1))]));

const isSame = (one: readonly DeclaredEffect[], other: readonly DeclaredEffect[]): boolean => {
  const texts = new Set(one.map(textOf));
  return texts.size === other.length && other.every((effect) => texts.has(textOf(effect)));
};

/** The functions of a package, unless it has several versions, which no platform has. */
const functionsIn = (library: unknown): Readonly<Record<string, unknown>> => (isRecord(library) && isRecord(library.functions) ? library.functions : {});

/** Which lists a platform is made of. Nothing has to be right in it, because the command asks for this before it checks the config. */
export const namesOf = ({ build, globals, packages }: Readonly<Record<string, unknown>>): PlatformNames | undefined => {
  if (!isPlatformName(build)) return undefined;
  const given = new Set([
    ...Object.keys(isRecord(globals) ? globals : {}).map((name) => idOf({ name })),
    ...Object.entries(isRecord(packages) ? packages : {}).flatMap(([module, library]) => Object.keys(functionsIn(library)).map((name) => idOf({ module, name }))),
  ]);
  const isOnlyIn = (id: string, own: PlatformName): boolean => PLATFORM_NAMES.every((name) => name === own || !lists[name].has(id));
  return inOrder(build, PLATFORM_NAMES.filter((name) => [...lists[name].keys()].some((id) => given.has(id) && isOnlyIn(id, name))));
};

/** What a platform says that the lists do not. Those tell more about a function than its effects, such as whose object it returns, so they stay in use. */
export interface PlatformDifference {
  names: PlatformNames;
  /** Functions in the lists that have other effects, or that are left out. */
  changed: PlatformEffects;
  /** The rest. */
  globals: GlobalEffects;
  packages: Libraries;
}

export const differenceOf = (build: PlatformName, globals: GlobalEffects, packages: Libraries): PlatformDifference => {
  const names = namesOf({ build, globals, packages })!;
  const missing = new Map(names.flatMap((name) => [...lists[name]]));
  const changed: Record<string, PlatformEffects[string]> = {};
  /** Whether an entry says no more than an entry in `globals` can. */
  const take = (id: string, entry: WrittenEffects): boolean => {
    const listed = missing.get(id);
    if (!listed) return false;
    missing.delete(id);
    const { effects, ...others } = entry;
    if (!effects || Object.keys(others).length > 0) return false;
    if (!isSame(effects, listed.effects)) changed[listed.key] = { effects };
    return true;
  };
  const without = <Entry extends WrittenEffects>(functions: Readonly<Record<string, Entry>>, module?: string): Record<string, Entry> =>
    Object.fromEntries(Object.entries(functions).filter(([name, entry]) => !take(idOf({ ...(module !== undefined && { module }), name }), entry)));

  const otherGlobals = without(globals);
  const otherPackages = Object.entries(packages).flatMap(([module, library]): [string, Libraries[string]][] => {
    if (library === false) return [];
    if (Array.isArray(library)) return [[module, library]];
    const { functions = {}, ...others } = library as LibraryEffects;
    const rest = without(functions, module);
    return Object.keys(rest).length === 0 && Object.keys(others).length === 0 ? [] : [[module, { ...others, functions: rest } as LibraryEffects]];
  });
  for (const { key } of missing.values()) changed[key] = UNKNOWN;
  return { names, changed, globals: otherGlobals, packages: Object.fromEntries(otherPackages) };
};
