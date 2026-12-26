/** The list of a tag such as `@effects network, throws, mutates(items)`: the most that a function may do. */
import { EFFECTS } from "@pure-program/core/effects";
import type { Place } from "./catalog.js";
import { global, nameOfEffect, mutates as changing } from "./effects.js";
import { distance } from "./spelling.js";

/** What goes before a list is resolved: a place can still be the name of a parameter. */
export interface WrittenList {
  /** As it is in the code. */
  text: string;
  names: readonly string[];
  mutates: readonly string[];
  escapes: readonly string[];
  /** What is wrong with it, as a sentence. A list with a mistake still counts, but it allows less. */
  mistake?: string | undefined;
}

export interface EffectList {
  /** For a message. */
  text: string;
  names: readonly string[];
  mutates: readonly Place[];
  escapes: readonly Place[];
  /** How many parameters there are where the list is written. */
  count?: number;
  mistake?: string | undefined;
}

const SPLIT = /,(?![^()]*\))/;

/** Reads what goes after `@effects`. */
export const parseList = (text: string): WrittenList => {
  if (text === "") return { text, names: [], mutates: [], escapes: [], mistake: "`@effects` needs at least one effect, as in `@effects network, throws`. For a function without any, use `@pure`." };
  const names: string[] = [];
  const places = { mutates: [] as string[], escapes: [] as string[] };
  let mistake: string | undefined;
  for (const item of text.split(SPLIT).map((item) => item.trim())) {
    const [, about, place] = /^(mutates|escapes)\s*\(\s*([^\s,()]+)\s*\)$/.exec(item) ?? [];
    if (about !== undefined) places[about as keyof typeof places].push(place!);
    else if (/^(mutates|escapes)\b(?!:)/.test(item)) mistake ??= `\`${item}\` has to name one parameter, as in \`${/^\w+/.exec(item)![0]}(items)\`. It can also be a position such as \`0\`, or \`this\`.`;
    else if (item === "") mistake ??= "There is a comma too many in `@effects`.";
    else if (item.includes("@")) mistake ??= `\`${/@[\w-]*/.exec(item)![0]}\` has to go before \`@effects\`, or on a line of its own.`;
    else if (/^[^\s()]+$/.test(item)) names.push(item);
    else mistake ??= `\`${item}\` is not an effect. Put a comma between two effects, and other text on a line of its own.`;
  }
  return { text, names, ...places, mistake };
};

const WINDOW = "window.";
/** For `mutates(window.fetch)`. */
const isOnWindow = (place: string): boolean => place.startsWith(WINDOW) && place.length > WINDOW.length;
/** Whether it is one of the names that come from those. */
const isChange = (name: string): boolean => name.startsWith("mutates(");

/** Replaces the names of parameters by positions. A place that does not exist allows nothing. */
export const resolveList = (list: WrittenList, parameters: readonly (string | undefined)[]): EffectList => {
  let { mistake } = list;
  const resolve = (place: string): Place[] => {
    if (place === "this") return ["this"];
    const index = /^\d+$/.test(place) ? Number(place) : parameters.indexOf(place);
    if (index >= 0 && index < parameters.length) return [index];
    mistake ??= `There is no parameter \`${place}\` here.`;
    return [];
  };
  const outside = list.mutates.filter(isOnWindow).map((place) => nameOfEffect(changing(global(place.slice(WINDOW.length)))));
  const mutates = list.mutates.filter((place) => !isOnWindow(place)).flatMap(resolve);
  const escapes = list.escapes.flatMap(resolve);
  return { text: list.text, names: [...list.names, ...outside], mutates, escapes, count: parameters.length, mistake };
};

/** An effect that nothing has is a mistake in the name. */
export const mistakeIn = (list: EffectList, named: ReadonlySet<string>): string | undefined => {
  if (list.mistake !== undefined) return list.mistake;
  const known = [...EFFECTS, ...named];
  const unknown = list.names.find((name) => !known.includes(name) && !isChange(name));
  if (unknown === undefined) return undefined;
  const [similar] = known.filter((name) => distance(unknown.toLowerCase(), name.toLowerCase()) <= Math.max(1, Math.floor(name.length / 3)));
  return `There is no effect \`${unknown}\`. ${similar === undefined ? `These exist: ${known.join(", ")}. The settings can add more.` : `Did you mean \`${similar}\`?`}`;
};

export const TAGS = ["pure", "noThrow", "noMutation", "noEffect", "effects"] as const;

export type Tag = (typeof TAGS)[number];

/** What a tag asks for. */
export interface Requirement {
  tag: Tag;
  /** For `@effects`. */
  list?: EffectList;
}

/** For a message. */
export const labelOf = ({ tag, list }: Requirement): string => (list ? `${tag} ${list.text}`.trimEnd() : tag);

const PURE: readonly Tag[] = ["noThrow", "noMutation", "noEffect"];

/** Whether everything that a list allows is fine for a function that has to do what a tag says. */
const allows = ({ tag, list }: Requirement, { names, mutates, escapes, mistake }: EffectList, isCalled: boolean): boolean => {
  if (mistake !== undefined || (names.includes("unknown") && !list?.names.includes("unknown"))) return false;
  const places = mutates.length + escapes.length;
  switch (tag) {
    case "pure":
      return names.length + places === 0;
    case "noThrow":
      return !names.includes("throws");
    case "noMutation":
      return places === 0 && !names.some((name) => name === "sideEffect" || isChange(name));
    case "noEffect":
      return places === 0 && names.every((name) => name === "throws");
    case "effects": {
      const isWithin = (some: readonly Place[], all: readonly Place[]): boolean => some.every((place) => all.includes(place));
      // What a callback changes is not an argument of the function that calls it, unless that is looked at.
      const isPlaceFine = list!.names.includes("sideEffect") || (isCalled ? places === 0 : isWithin(mutates, list!.mutates) && isWithin(escapes, list!.escapes));
      return isPlaceFine && names.every((name) => list!.names.includes(name) || (isChange(name) && list!.names.includes("sideEffect")));
    }
  }
};

/**
 * Whether the tags on a function make sure that it does what another tag asks
 * for. With `isCalled`, that other tag is on a function that calls this one.
 */
export const covers = (tags: readonly Requirement[], required: Requirement, isCalled = false): boolean => {
  const has = (tag: Tag): boolean => tags.some((other) => other.tag === tag);
  // The others together are the same as `@pure`.
  if (has("pure") || PURE.every(has)) return true;
  if (required.tag !== "effects" && has(required.tag)) return true;
  return tags.some(({ list }) => list !== undefined && allows(required, list, isCalled));
};

/** What a function with these tags can do at most. */
export const effectsAllowedBy = (tags: readonly Requirement[]): readonly string[] | undefined => {
  if (covers(tags, { tag: "pure" })) return [];
  const list = tags.find(({ list }) => list && list.mistake === undefined)?.list;
  return list && [...new Set([...list.names.map((name) => (isChange(name) ? "sideEffect" : name)), ...(list.mutates.length + list.escapes.length > 0 ? ["sideEffect"] : [])])];
};
