/** Which rules run on which files, from `check` in `pure-program.config.ts`. */
import { relative } from "node:path";
import type { NamedRule } from "./check.js";
import { createMatcher } from "./glob.js";
import type { Purity } from "./purity.js";
import type { FileContext, Rule } from "./rule.js";
import { allowedEffects, type Allowed } from "./rules/allowed-effects.js";
import { noAny } from "./rules/no-any.js";
import { noAssertion } from "./rules/no-assertion.js";
import { noNonNull } from "./rules/no-non-null.js";
import { noTsComment } from "./rules/no-ts-comment.js";
import { noUnsafeAny } from "./rules/no-unsafe-any.js";
import { pureModules } from "./rules/pure-modules.js";
import { requirePure } from "./rules/require-pure.js";

/** With `false`, a rule is off. */
export interface Rules {
  /** Which functions may have which effects. An empty list only checks what is passed to functions of libraries. */
  "allowed-effects"?: readonly Allowed[] | boolean;
  /** Importing a module must not do anything. Off if not set, because the module that starts an app has to. */
  "pure-modules"?: boolean;
  /** Functions with a tag such as `@pure` must be what that says. */
  "require-pure"?: boolean;
  /** Code that TypeScript accepts, but that is probably a mistake, such as `value as Type`. Each kind is an error with a name of its own. */
  correctness?: boolean;
}

export interface CheckEntry {
  /** Patterns such as `src/**`, from the folder of the config. Without it, all files. */
  files?: string | readonly string[];
  /** Files that this entry is not about. */
  ignores?: string | readonly string[];
  rules: Rules;
}

export type RuleName = keyof Rules;

/** The errors of the rule `correctness`, by the name that comments use. */
const CORRECTNESS: Readonly<Record<string, Rule<void>>> = {
  "no-any": noAny,
  "no-assertion": noAssertion,
  "no-non-null": noNonNull,
  "no-ts-comment": noTsComment,
  "no-unsafe-any": noUnsafeAny,
};

/** Rules by name, each with what `true` stands for. To add one, write it in `rules/`, and add it here and in `Rules`. */
const RULES: { [Name in RuleName]-?: { rules: Readonly<Record<string, Rule<never>>>; whenTrue: unknown; isOn: boolean } } = {
  "allowed-effects": { rules: { "allowed-effects": allowedEffects }, whenTrue: [], isOn: true },
  "pure-modules": { rules: { "pure-modules": pureModules }, whenTrue: undefined, isOn: false },
  "require-pure": { rules: { "require-pure": requirePure }, whenTrue: undefined, isOn: true },
  correctness: { rules: CORRECTNESS, whenTrue: undefined, isOn: true },
};

export const RULE_NAMES: ReadonlySet<string> = new Set(Object.keys(RULES));
/** The names that a comment may use. */
export const ERROR_NAMES: ReadonlySet<string> = new Set(Object.values(RULES).flatMap(({ rules }) => Object.keys(rules)));

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);

const patternsIn = (value: unknown, where: string): readonly string[] | undefined => {
  if (value === undefined) return undefined;
  const patterns: unknown[] = Array.isArray(value) ? value : [value];
  if (!patterns.every((pattern) => typeof pattern === "string")) throw new Error(`${where} must be a pattern or a list of them`);
  return patterns;
};

/** Gives the rules for a file. The last entry that is about a file and names a rule counts. */
export const createSelector = (check: unknown, folder: string, purity: Purity): ((fileName: string) => readonly NamedRule[]) => {
  if (check !== undefined && !Array.isArray(check)) throw new Error("The config: check must be a list, such as [{ rules: { \"pure-modules\": true } }]");
  const entries = ((check ?? []) as unknown[]).map((entry, index) => {
    const where = `The config: check[${index}]`;
    if (!isRecord(entry) || !isRecord(entry.rules)) throw new Error(`${where} must have \`rules\``);
    const { files, ignores, rules, ...others } = entry;
    const [other] = Object.keys(others);
    if (other !== undefined) throw new Error(`${where} has no option "${other}"`);
    for (const [name, options] of Object.entries(rules)) {
      if (name in CORRECTNESS) throw new Error(`${where}: "${name}" is an error of the rule "correctness", which is on or off as a whole. To accept one place, write a comment there: // pure-program-ignore ${name}: why this is safe`);
      if (!RULE_NAMES.has(name)) throw new Error(`${where}: there is no rule "${name}". These exist: ${[...RULE_NAMES].join(", ")}`);
      const rule: Rule<never> | undefined = RULES[name as RuleName].rules[name];
      const mistake = typeof options === "boolean" ? undefined : rule?.mistakeIn ? rule.mistakeIn(options, purity) : "it must be true or false";
      if (mistake !== undefined) throw new Error(`${where}, "${name}": ${mistake}`);
    }
    const isWanted = createMatcher(patternsIn(files, `${where}.files`) ?? ["**"]);
    const isIgnored = createMatcher(patternsIn(ignores, `${where}.ignores`) ?? []);
    return { rules, isAbout: (path: string) => isWanted(path) && !isIgnored(path) };
  });

  // Most files have the same rules.
  const known = new Map<string, readonly NamedRule[]>();
  return (fileName) => {
    const path = relative(folder, fileName).replaceAll("\\", "/");
    const about = entries.map(({ isAbout }) => isAbout(path));
    const key = about.join();
    let found = known.get(key);
    if (!found) {
      const chosen: Record<string, unknown> = Object.assign({}, ...entries.filter((_, index) => about[index]).map(({ rules }) => rules));
      found = Object.entries(RULES).flatMap(([name, { rules, whenTrue, isOn }]) => {
        const options = chosen[name] ?? isOn;
        if (options === false) return [];
        return Object.entries(rules).map(([error, rule]): NamedRule => {
          const create = rule.create as (context: FileContext, options: unknown) => ReturnType<NamedRule["create"]>;
          return { name: error, create: (context) => create(context, options === true ? whenTrue : options) };
        });
      });
      known.set(key, found);
    }
    return found;
  };
};
