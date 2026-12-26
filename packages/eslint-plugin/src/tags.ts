/** Recognizes tags such as `@pure`, also if they are misspelled. */
import { distance, TAGS, type Tag } from "@pure-program/eslint-utils";

/** Tags of other tools that look like ours. */
const OTHERS = new Set(["pre"]);

/** Names that suggest themselves for `@pure`, without the capital letters. */
const FOR_PURE = new Set(["noeffect", "noeffects"]);

/** The same for `@effects`, whose list leaves out what a function may not do. */
const FOR_EFFECTS = /^no(throws?|mutat(ions?|es?))$/;

/** The tag that was meant. Undefined if this is about something else, such as `@param`. */
export const similarTag = (name: string): Tag | undefined => {
  if (OTHERS.has(name)) return undefined;
  const simple = name.toLowerCase().replace(/[-_]/g, "");
  if (FOR_PURE.has(simple)) return "pure";
  if (FOR_EFFECTS.test(simple)) return "effects";
  const distanceTo = (tag: Tag): number => distance(simple, tag.toLowerCase());
  const [closest] = TAGS.toSorted((a, b) => distanceTo(a) - distanceTo(b));
  return TAGS.find((tag) => tag === name) ?? (distanceTo(closest!) <= Math.floor(closest!.length / 3) ? closest : undefined);
};
