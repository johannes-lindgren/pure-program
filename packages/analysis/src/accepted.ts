/** What importing a module does besides what the config accepts. */
import { EFFECTS, isAction, type Effect } from "@pure-program/core/effects";
import type ts from "@pure-program/typescript";
import { fits } from "./effect-files.js";
import { nameOfEffect, type EffectOutside } from "./effects.js";
import type { EffectNames } from "./trust.js";

/** The only effects that importing something may have. */
export interface AcceptedImport {
  /** As written in the import, where `*` stands for any text. */
  path: string;
  effects: readonly EffectOutside[];
}

/** Where in the code that runs an effect was found. */
export interface FoundEffect {
  effect: Effect;
  /** From the first function to the one that has the effect by itself. */
  path: number[];
  /** What causes it in there. */
  cause: ts.Node | undefined;
}

/** What the search needs to know about the code. */
export interface AcceptedHost {
  effectsOf(id: number): Effect[];
  /** The callees of a function with the first place of each, and the causes of its own effects. */
  factsOf(id: number): { calls: ReadonlyMap<number, ts.Node>; effects: readonly Effect[]; causes: ReadonlyMap<Effect, ts.Node>; imported: readonly { effect: Effect; specifier: ts.StringLiteral }[]; besidesImports: ReadonlyMap<Effect, ts.Node> };
  /** The text of an import, if this is one. */
  importedBy(node: ts.Node): ts.StringLiteral | undefined;
  /** Whether nothing is known about the library, so there is no telling what would be accepted. */
  isMissing(specifier: ts.StringLiteral): boolean;
}

/** Effects that are accepted at some point, as one text to compare them by. */
type Accepted = { effects: ReadonlySet<Effect>; key: string };

const accept = (effects: Iterable<Effect>): Accepted => {
  const all = new Set(effects);
  return { effects: all, key: [...all].sort().join("\n") };
};

interface Step {
  id: number;
  accepted: Accepted;
  /** The step before this one. */
  from?: Step;
}

/** Remembers from where everything is accepted, for each list of imports as text. */
export const createAcceptedSearch = ({ effectsOf, factsOf, importedBy, isMissing }: AcceptedHost) => {
  const allClean = new Map<string, Set<string>>();

  /** `accepted` goes for everything, and `imports` for what is imported there, also from a file that is imported. */
  return (first: number, accepted: readonly Effect[], imports: readonly AcceptedImport[]): FoundEffect[] => {
    const listKey = JSON.stringify(imports);
    const clean = allClean.get(listKey) ?? new Set<string>();
    allClean.set(listKey, clean);
    const acceptedFor = (outer: Accepted, specifier: ts.StringLiteral): Accepted => {
      const entries = imports.filter(({ path }) => fits(path, specifier.text));
      return entries.length === 0 ? outer : accept([...outer.effects, ...entries.flatMap(({ effects }) => effects.map(nameOfEffect))]);
    };
    const keyOf = (id: number, { key }: Accepted): string => `${id}\n${key}`;

    const possible = effectsOf(first).filter(isAction);
    const found = new Map<Effect, FoundEffect>();
    const start: Step = { id: first, accepted: accept(accepted) };
    const seen = new Set([keyOf(first, start.accepted)]);
    const steps = [start];
    // What is closest comes first. The list also gets what is added on the way.
    for (const step of steps) {
      if (found.size === possible.length) break;
      const { calls, effects, causes, imported, besidesImports } = factsOf(step.id);
      /** Where the code has an effect by itself that is not accepted. */
      const findCause = (effect: Effect): { cause: ts.Node | undefined } | undefined => {
        const cause = causes.get(effect);
        const isAccepted = step.accepted.effects.has(effect);
        if (!isAccepted && !(cause && importedBy(cause))) return { cause };
        const left = imported.find(({ effect: other, specifier }) => other === effect && (!acceptedFor(step.accepted, specifier).effects.has(effect) || (effect === "unknown" && isMissing(specifier))));
        if (left) return { cause: left.specifier };
        const own = besidesImports.get(effect);
        return own && !isAccepted ? { cause: own } : undefined;
      };
      for (const effect of effects) {
        if (!isAction(effect) || found.has(effect)) continue;
        const left = findCause(effect);
        if (!left) continue;
        const path: number[] = [];
        for (let current: Step | undefined = step; current; current = current.from) path.unshift(current.id);
        found.set(effect, { effect, path, cause: left.cause });
      }
      for (const [id, site] of calls) {
        const specifier = importedBy(site);
        const inside = specifier ? acceptedFor(step.accepted, specifier) : step.accepted;
        const key = keyOf(id, inside);
        if (clean.has(key) || seen.has(key)) continue;
        // Something unknown can be a library without effects, which is never accepted.
        if (!effectsOf(id).some((effect) => isAction(effect) && (effect === "unknown" || !inside.effects.has(effect)) && !found.has(effect))) continue;
        seen.add(key);
        steps.push({ id, accepted: inside, from: step });
      }
    }
    if (found.size === 0) for (const key of seen) clean.add(key);
    return possible.flatMap((effect) => found.get(effect) ?? []);
  };
};

/** What is wrong with the names in a list of accepted effects. Otherwise, a typing error would only show as an error about something else, or not at all. */
export const unknownEffectIn = (effects: readonly string[], names: EffectNames): string | undefined => names.check((named) => {
  const known = new Set<string>([...EFFECTS, ...named]);
  const unknown = effects.find((effect) => !known.has(effect));
  return unknown === undefined ? undefined : `The rule allows the effect "${unknown}", but nothing in the settings has it. These exist: ${[...known].join(", ")}`;
});
