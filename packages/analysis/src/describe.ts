import { relative } from "node:path";
import { isKnown, isNamed, type Effect, type KnownEffect } from "@pure-program/core";
import { DEFAULT_NAMES } from "./catalog.js";
import type { Explanation } from "./typescript-host.js";

const ACTIONS: Record<KnownEffect, (code: string) => string> = {
  sideEffect: (code) => `assigns to \`${code}\``,
  unknown: (code) => (code === "import" ? "loads a module with `import()`" : `uses a function that cannot be traced: \`${code}\``),
  readsReactive: (code) => `reads \`${code}\`, a reactive value`,
  readsMutable: (code) => `reads \`${code}\`, which can change`,
  throws: (code) => `throws \`${code}\``,
};

/** For the last function that is called, if its code is not known. */
const CAN: Partial<Record<KnownEffect, string>> = {
  throws: "can throw",
  readsReactive: "reads a reactive value",
  readsMutable: "reads something that can change",
};

const IMPORTS: Partial<typeof ACTIONS> = {
  sideEffect: (code) => `imports the styles in \`${code}\``,
  unknown: (code) => `imports \`${code}\`, which cannot be traced`,
};

/** What a function with one of the default names does. */
const MEANINGS: Readonly<Record<string, string>> = {
  [DEFAULT_NAMES.dom]: "works with the page",
  [DEFAULT_NAMES.log]: "writes to the console",
  [DEFAULT_NAMES.network]: "uses the network",
  [DEFAULT_NAMES.random]: "gives a random value",
  [DEFAULT_NAMES.storage]: "uses the storage of the browser",
  [DEFAULT_NAMES.time]: "reads the clock",
  [DEFAULT_NAMES.timer]: "starts or stops a timer",
};

const isDefault = (effect: Effect): boolean => Object.values<string>(DEFAULT_NAMES).includes(effect);

const abilityOf = (effect: Effect): string | undefined => (isKnown(effect) ? CAN[effect] : `has the effect \`${effect}\``);

const actionOf = (effect: Effect, code: string, isImport = false): string => {
  if (!isKnown(effect)) return `${isImport ? "imports" : "calls"} \`${code}\`, which ${abilityOf(effect)}`;
  return (isImport ? IMPORTS : ACTIONS)[effect]?.(code) ?? "";
};

const listed = (steps: readonly string[]): string => steps.map((step) => `\`${step}\``).join(" → ");

/** What it does step by step, such as "calls `total`", to join with "which". Empty if there is nothing to say. */
const stepsOf = ({ effect, imports = [], cause, problem }: Explanation, calls: readonly string[]): string[] => {
  const parts: string[] = [];
  if (imports.length > 0) parts.push(`imports ${listed(imports)}`);
  if (calls.length > 0) parts.push(`calls ${listed(calls)}`);
  if (problem !== undefined) {
    if (cause) parts.push(cause.isImport ? `imports \`${cause.code}\`` : `calls \`${cause.code}\``);
    if (problem !== "") parts.push(problem);
  } else if (cause?.isOutOfTime) parts.push("takes longer to check than the time limit allows");
  else if (cause?.isChange && cause.effect === "sideEffect") parts.push(`changes \`${cause.code}\``);
  else if (cause) parts.push(actionOf(cause.effect, cause.code, cause.isImport));
  // What a standard function does is only clear from its name if it is a side effect.
  // The same goes for one with a name, unless that is from the settings.
  else if ((parts.length > 0 && !isDefault(effect)) || (parts.length === 0 && isNamed(effect))) parts.push(...[abilityOf(effect)].filter((part) => part !== undefined));
  return parts;
};

const withPlace = (text: string, { location, isPlaced }: Explanation, cwd: string): string => (location && !isPlaced ? `${text} (${shorten(relative(cwd, location.fileName))}:${location.line})` : text);

// The required function is itself one from the lists in the core.
const reasonOf = (explanation: Explanation): string => stepsOf(explanation, explanation.calls).join(", which ") || "is not known to be free of side effects";

/** For example: "calls `total` → `Math.random` (src/pricing.ts:20)". */
export const describe = (explanation: Explanation, cwd: string): string => withPlace(reasonOf(explanation), explanation, cwd);

/** The import that has the effect by itself, instead of the code of a file that is imported: a library, or styles. */
const importedEffect = ({ calls, cause, imports = [] }: Explanation): string | undefined => {
  if (calls.length > 0) return undefined;
  if (cause) return cause.isImport ? cause.code : undefined;
  return imports.at(-1);
};

const helpForImport = (explanation: Explanation, effects: readonly Effect[]): string => {
  const { cause, imports = [], effect } = explanation;
  const path = importedEffect(explanation);
  if (path !== undefined) {
    // Another file can also import others.
    const isAll = imports.length + (cause ? 1 : 0) === 1;
    const names = (isAll ? effects : [effect]).map((name) => `"${name}"`).join(", ");
    return `Import it in the file that starts the program instead, or accept it in the config: add \`{ path: "${path}", effects: [${names}] }\` to \`allow\` of \`pure-modules\`.`;
  }
  const example = effect === "unknown" && cause?.code === "import" ? ', such as `() => import("./module.js")`' : "";
  return `Importing a file should only define things. Move ${imports.length > 0 ? "that code" : "this"} into a function${example}, and call it where it is needed.`;
};

const importSentence = (explanation: Explanation): string => {
  const { effect, imports = [], calls, cause } = explanation;
  if (imports.length > 0 || cause?.isImport) return `Importing this file also ${reasonOf(explanation)}`;
  const [first, ...others] = calls;
  if (first === undefined || explanation.isInCallback) return `This runs as soon as the file is imported, and it ${reasonOf(explanation)}`;
  const isLast = others.length === 0 && !cause && explanation.problem === undefined;
  const last = isNamed(effect) ? (MEANINGS[effect] ?? `has the effect \`${effect}\``) : effect === "unknown" ? "cannot be traced" : "has a side effect";
  return `\`${first}\` runs as soon as this file is imported, and it ${isLast ? last : stepsOf(explanation, others).join(", which ")}`;
};

/**
 * Why code that runs on import has these effects, of which the explanation is about one, and what to do about it. For
 * example: "`applyTheme` runs as soon as this file is imported, and it assigns to `document.title` (src/theme.ts:2)".
 */
export const describeImport = (explanation: Explanation, effects: readonly Effect[], cwd: string): { reason: string; help: string } => ({
  reason: withPlace(importSentence(explanation), explanation, cwd),
  help: helpForImport(explanation, effects),
});

/** Leaves out where a package is installed, which is a long path with pnpm. */
const shorten = (path: string): string => path.replaceAll("\\", "/").replace(/^.*\/node_modules\//, "node_modules/");
