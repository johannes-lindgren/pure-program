/** Finds the checker. There is a package for each system, of which only the right one gets installed. */
import { createRequire } from "node:module";

const name = process.platform === "win32" ? "pure-program.exe" : "pure-program";
const system = `${process.platform}-${process.arch}`;

export const findProgram = (): string => {
  try {
    return createRequire(import.meta.url).resolve(`@pure-program/checker-${system}/${name}`);
  } catch {
    throw new Error(`The package @pure-program/checker-${system} is missing. It exists for Linux with glibc, macOS and Windows. If yours is one of those, install again with optional dependencies.`);
  }
};
