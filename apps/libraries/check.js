/**
 * Checks what each library in this package does when it is imported, without
 * settings: `pnpm check`, or `pnpm check rxjs dayjs` for some of them.
 * `results.json` has what is expected. `more.js` does the same for libraries that
 * are not installed with this repository.
 */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { findLibrary, isAction, libraryOptions } from "@pure-program/analysis";
import { describeImports } from "@pure-program/checker";

export const readResults = () => JSON.parse(readFileSync(new URL("results.json", import.meta.url), "utf8"));

/** The effects of importing each of these from a file, by name. */
export const check = (names, from = fileURLToPath(import.meta.url)) => {
  const files = names.map((name) => findLibrary(name, from, libraryOptions()).resolvedFileName);
  const found = describeImports(files);
  return Object.fromEntries(names.map((name, index) => [name, found[index].effects]));
};

/** An error, or reading something that can change, does not matter for an import. */
export const isPure = (effects) => !effects.some(isAction);

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { pure, sideEffect, notProven } = readResults();
  const names = process.argv.slice(2);
  const found = Object.entries(check(names.length > 0 ? names : [...pure, ...Object.keys(sideEffect), ...Object.keys(notProven)]));
  for (const [name, effects] of found) {
    const reason = sideEffect[name] ?? notProven[name];
    console.log(`${isPure(effects) ? "pure    " : "not pure"} ${name}${reason && !isPure(effects) ? `: ${reason}` : ""}`);
  }
  console.log(`\n${found.filter(([, effects]) => isPure(effects)).length} of ${found.length} pass`);
}
