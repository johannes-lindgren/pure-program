import { relative } from "node:path";
import type { Effect } from "@pure-program/core";
import type { Explanation } from "./typescript-host.js";

const ACTIONS: Record<Effect, (code: string) => string> = {
  sideEffect: (code) => `assigns to \`${code}\``,
  unknown: (code) => `uses a function that cannot be traced: \`${code}\``,
  readsReactive: (code) => `reads \`${code}\`, a reactive value`,
  readsMutable: (code) => `reads \`${code}\`, which can change`,
  throws: (code) => `throws \`${code}\``,
};

/** For the last function that is called, if its code is not known. */
const CAN: Partial<Record<Effect, string>> = {
  throws: "can throw",
  readsReactive: "reads a reactive value",
  readsMutable: "reads something that can change",
};

const IMPORTS: Partial<typeof ACTIONS> = {
  sideEffect: (code) => `imports the styles in \`${code}\``,
  unknown: (code) => `imports \`${code}\`, which cannot be traced`,
};

const listed = (steps: readonly string[]): string => steps.map((step) => `\`${step}\``).join(" → ");

/** For example: "calls `total` → `Math.random` (src/pricing.ts:20)". */
export const describe = ({ effect, imports = [], calls, cause, problem, location }: Explanation, cwd: string): string => {
  const parts: string[] = [];
  if (imports.length > 0) parts.push(`imports ${listed(imports)}`);
  if (calls.length > 0) parts.push(`calls ${listed(calls)}`);
  if (problem !== undefined) {
    if (cause) parts.push(cause.isImport ? `imports \`${cause.code}\`` : `calls \`${cause.code}\``);
    parts.push(problem);
  } else if (cause?.isOutOfTime) parts.push("takes longer to check than the time limit allows");
  else if (cause?.isChange && cause.effect === "sideEffect") parts.push(`changes \`${cause.code}\``);
  else if (cause) parts.push((cause.isImport ? IMPORTS : ACTIONS)[cause.effect]?.(cause.code) ?? "");
  // What a standard function does is only clear from its name if it is a side effect.
  else if (parts.length > 0 && CAN[effect]) parts.push(CAN[effect]);
  // The required function is itself one from the lists in the core.
  if (parts.length === 0) return "is not known to be free of side effects";

  const reason = parts.join(", which ");
  return location
    ? `${reason} (${shorten(relative(cwd, location.fileName))}:${location.line})`
    : reason;
};

/** Leaves out where a package is installed, which is a long path with pnpm. */
const shorten = (path: string): string => path.replaceAll("\\", "/").replace(/^.*\/node_modules\//, "node_modules/");
