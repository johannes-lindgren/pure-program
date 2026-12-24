/**
 * What the import of a library does. A module can create objects with a
 * `toString` or getter that has an effect, but as long as no code uses those
 * objects, nothing happens. So these functions only count if the import also has
 * code that could run one with that name.
 */
import { createAnalyzer, type Effect } from "@pure-program/core";
import ts from "typescript";
import type { Context } from "./context.js";
import { isTriggered } from "./triggers.js";
import { createHost, type HiddenEffects } from "./typescript-host.js";

export interface LibraryImport {
  effects: readonly Effect[];
  /** The names of the hidden functions with an effect that did not run. */
  hidden: readonly string[];
}

export interface Imports {
  describe(file: ts.SourceFile): LibraryImport;
  /** The names of the hidden functions that a function could run. */
  triggersOf(unit: ts.SignatureDeclaration): ReadonlySet<string>;
}

/** The effects that matter to an import. */
const COUNTED: readonly Effect[] = ["sideEffect", "unknown"];

export const createImports = (context: Context): Imports => {
  const { host, idOf, sitesOf } = createHost(context, { isHiddenApart: true });
  const analyzer = createAnalyzer(host);
  const circumstances = { isCreated: true, isCalled: true, mayChange: true };

  /** Goes through everything that can run, without the hidden functions. */
  const walk = (roots: readonly number[], seen = new Set<number>()): { hidden: HiddenEffects[]; triggers: Set<string> } => {
    const hidden: HiddenEffects[] = [];
    const triggers = new Set<string>();
    const waiting = [...roots];
    for (let id = waiting.pop(); id !== undefined; id = waiting.pop()) {
      if (seen.has(id)) continue;
      seen.add(id);
      const { callees, caught = [] } = host.facts(id);
      const found = sitesOf(id);
      hidden.push(...(found.hidden ?? []));
      for (const name of found.triggers?.keys() ?? []) triggers.add(name);
      waiting.push(...callees, ...caught);
    }
    return { hidden, triggers };
  };

  const effectsOf = ({ callees, effects }: Pick<HiddenEffects, "callees" | "effects">): Effect[] => [...effects, ...callees.flatMap((id) => [...analyzer.effectsOf(id)])];

  /** Whether a hidden function has an effect, or creates another one that has. */
  const hasEffect = (first: HiddenEffects): boolean => {
    const seen = new Set<number>();
    const waiting = [first];
    for (let next = waiting.pop(); next; next = waiting.pop()) {
      if (effectsOf(next).some((effect) => COUNTED.includes(effect))) return true;
      waiting.push(...walk(next.callees, seen).hidden);
    }
    return false;
  };

  const describe = (file: ts.SourceFile): LibraryImport => {
    const root = idOf(file, circumstances);
    const effects = new Set<Effect>(analyzer.effectsOf(root));
    const seen = new Set<number>();
    const triggers = new Set<string>();
    let left: HiddenEffects[] = [];
    let roots: readonly number[] = [root];
    // What runs can run others in turn.
    while (roots.length > 0) {
      const found = walk(roots, seen);
      for (const name of found.triggers) triggers.add(name);
      const all = [...left, ...found.hidden];
      const isRun = ({ name }: HiddenEffects): boolean => name === undefined || isTriggered(name, triggers);
      const run = all.filter(isRun);
      left = all.filter((hidden) => !isRun(hidden));
      for (const hidden of run) for (const effect of effectsOf(hidden)) effects.add(effect);
      roots = run.flatMap(({ callees }) => callees);
    }
    return { effects: [...effects].sort(), hidden: [...new Set(left.filter(hasEffect).map(({ name }) => name!))].sort() };
  };

  const described = new Map<ts.SourceFile, LibraryImport>();
  return {
    describe: (file) => {
      const found = described.get(file) ?? describe(file);
      described.set(file, found);
      return found;
    },
    triggersOf: (unit) => {
      const triggers = new Set<string>();
      const seen = new Set<number>();
      let roots: readonly number[] = [idOf(unit, circumstances)];
      while (roots.length > 0) {
        const found = walk(roots, seen);
        for (const name of found.triggers) triggers.add(name);
        roots = found.hidden.flatMap(({ callees }) => callees);
      }
      return triggers;
    },
  };
};
