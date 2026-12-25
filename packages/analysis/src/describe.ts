import { relative } from "node:path";
import { isKnown, isNamed, type Effect, type KnownEffect } from "@pure-program/core";
import { DEFAULT_NAMES } from "./builtins.js";
import type { Explanation } from "./typescript-host.js";
import { writtenName } from "./vue.js";

const ACTIONS: Record<KnownEffect, (code: string) => string> = {
  sideEffect: (code) => `assigns to \`${code}\``,
  unknown: (code) => `uses a function that cannot be traced: \`${code}\``,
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

const isDefault = (effect: Effect): boolean => Object.values<string>(DEFAULT_NAMES).includes(effect);

const abilityOf = (effect: Effect): string | undefined => (isKnown(effect) ? CAN[effect] : `has the effect \`${effect}\``);

const actionOf = (effect: Effect, code: string, isImport = false): string => {
  if (!isKnown(effect)) return `${isImport ? "imports" : "calls"} \`${code}\`, which ${abilityOf(effect)}`;
  return (isImport ? IMPORTS : ACTIONS)[effect]?.(code) ?? "";
};

const listed = (steps: readonly string[]): string => steps.map((step) => `\`${step}\``).join(" → ");

/** For example: "calls `total` → `Math.random` (src/pricing.ts:20)". */
export const describe = ({ effect, imports = [], calls, cause, problem, location }: Explanation, cwd: string): string => {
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
  // The required function is itself one from the lists in the core.
  if (parts.length === 0) return "is not known to be free of side effects";

  const reason = parts.join(", which ");
  return location
    ? `${reason} (${shorten(relative(cwd, writtenName(location.fileName)))}:${location.line})`
    : reason;
};

/** Leaves out where a package is installed, which is a long path with pnpm. */
const shorten = (path: string): string => path.replaceAll("\\", "/").replace(/^.*\/node_modules\//, "node_modules/");
