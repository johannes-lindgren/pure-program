/** Finds the checker, which is a program of its own. */
import { existsSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";

const name = process.platform === "win32" ? "pure-program.exe" : "pure-program";
const system = `${process.platform}-${process.arch}`;

/** There is a package for each system, of which only the right one gets installed. In this repository, Cargo makes it. */
const installed = (): string | undefined => {
  try {
    return createRequire(import.meta.url).resolve(`@pure-program/checker-${system}/${name}`);
  } catch {
    return undefined;
  }
};

export const findProgram = (): string => {
  const built = join(import.meta.dirname, "../../../target/release", name);
  const found = installed() ?? (existsSync(built) ? built : undefined);
  if (found === undefined) throw new Error(`There is no checker for ${system}. In the repository of pure-program, \`pnpm build\` makes it.`);
  return found;
};
