// Puts the program that Cargo has built with a profile (`release` or `dist`) into the package for this system, where `src/program.ts` looks for it.
import { copyFileSync, renameSync } from "node:fs";
import { join } from "node:path";

const name = process.platform === "win32" ? "pure-program.exe" : "pure-program";
const target = join(import.meta.dirname, `../checker-${process.platform}-${process.arch}`, name);
// Replaced at once, because a program that runs can't be written to.
copyFileSync(join(import.meta.dirname, "../../target", process.argv[2], name), `${target}.new`);
renameSync(`${target}.new`, target);
