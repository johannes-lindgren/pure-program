/** What is known about standard JavaScript and browsers, by name. This is apart from the analysis, because the settings need it too. */
import { createRequire } from "node:module";
import type catalog from "@pure-program/builtins/catalog.json";
import type { Effect } from "@pure-program/core/effects";
import type { FunctionEffects } from "./effects.js";
import type { PlatformName } from "./platform-names.js";

type Entry = Omit<Builtin, "name">;

/** Most settings say nothing about these, so that nothing has to be read. */
const once = <Value>(make: () => Value): (() => Value) => {
  let made: { value: Value } | undefined;
  return () => (made ??= { value: make() }).value;
};
const read = createRequire(import.meta.url);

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
  /** The only platform that has it. */
  onlyIn?: PlatformName;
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
const named = (entry: Entry): Entry => {
  const names = entry.touches?.map((touched) => TOUCHED[touched]) ?? [];
  if (names.length === 0 || names.includes(undefined)) return entry;
  return { ...entry, effects: entry.effects.flatMap((effect) => (effect === "sideEffect" ? (names as string[]) : [effect])) };
};

export const standard = once(() => {
  const { withoutTypeScriptName, functions } = read("@pure-program/builtins/catalog.json") as typeof catalog;
  return new Map(Object.entries({ ...withoutTypeScriptName, ...functions } as unknown as Record<string, Entry>).map(([name, entry]) => [name, named(entry)]));
});

/** They can turn what they get into text, and read its properties. */
const READS_ARGUMENTS: Pick<Builtin, "implicit" | "rest"> = { implicit: { convert: [0], getters: [0], iterate: [0] }, rest: 0 };

const readList = (name: string) =>
  once(() => {
    const listed = read(`@pure-program/builtins/${name}.json`) as Record<string, Entry>;
    return new Map(Object.entries(listed).map(([name, entry]): [string, Entry] => [name, { ...READS_ARGUMENTS, ...entry }]));
  });

/** What browsers, Node.js and Cloudflare Workers all add to JavaScript. */
export const shared = readList("shared");

/** What only one of them adds. Functions in a module start with its name, as in `fs.readFileSync`. */
export const additions: Readonly<Record<PlatformName, () => ReadonlyMap<string, Entry>>> = {
  browser: readList("browser"),
  node: readList("node"),
  cloudflare: readList("cloudflare"),
};

/** `Window` and every kind of element have these. */
export const IMPURE = /^Console\.|(^|\.)(addEventListener|dispatchEvent|removeEventListener)$/;

/** What code calls an object, by what the start of the name is in the types. */
const OBJECTS = [
  ["Console.", "console."],
  ["Performance.", "performance."],
  ["BufferConstructor.", "Buffer."],
  ["NodeJS.EventEmitter.", "events.EventEmitter."],
  ["NodeJS.Process.", "process."],
  ["NodeJS.HRTime.", "process.hrtime."],
  ["HRTime", "process.hrtime"],
  ["ErrorConstructor.", "Error."],
  ["events.EventEmitter.InternalEventEmitter.", "events.EventEmitter."],
  ["path.PlatformPath.", "path."],
] as const;

/** What `globals` calls something of a platform: `console.log`, and `addEventListener` for every object that has it. */
export const globalNameOf = (name: string): string => {
  const [type, object] = OBJECTS.find(([type]) => name.startsWith(type)) ?? ["", ""];
  return IMPURE.exec(name)?.[2] ?? object + name.slice(type.length);
};

/** All that an entry in `globals` can be about. */
const globalNames = once(() => new Set([...[...standard().values()].map(({ js }) => js), ...[shared, ...Object.values(additions)].flatMap((list) => [...list().keys()].map(globalNameOf))]));

/** Whether it can throw for arguments of the right type. An assignment to a frozen object throws too, and no type tells that. */
export const mayThrow = ({ throws, throwsUnless = "" }: Pick<Builtin, "throws" | "throwsUnless">): boolean =>
  throws !== undefined && !/^(the types are right|nothing is (frozen|detached))$/.test(throwsUnless);

const rootOf = (name: string): string => name.replace(/^new /, "").split(".")[0]!;

const roots = once(() => new Set([...globalNames()].filter((name) => name !== undefined).map(rootOf)));

/** Whether an entry has to be about something that is known, such as `Math.random`. Any other name can be a function that a script on the page brings. */
export const isOfPlatform = (name: string): boolean => roots().has(rootOf(name)) || mistakeInGlobal(name) === undefined;

/** What is wrong with the name of an entry. */
export const mistakeInGlobal = (name: string): string | undefined =>
  globalNames().has(name) || /^(?:console\.\w+|(?:add|remove)EventListener|dispatchEvent)$/.test(name) ? undefined : `there is no function "${name}", or nothing is known about it`;
