/** `pure-program generate`. The program in Rust works out the effects. */
import { resolve } from "node:path";
import { generateLibraries } from "./libraries.js";
import { generateOwn } from "./own-package.js";
import { runWith } from "./usage.js";

/** What starts like a path is a folder, as in `npm install`. */
const isFolder = (name: string): boolean => /^(?:\.|\/|[a-z]:[\\/])/i.test(name);

/** Returns the exit code. With `print`, what it says does not go to the terminal. */
export const generate = (args: readonly string[], folder: string, print?: (line: string) => void): number =>
  runWith(args, print ?? console.log, ({ command, names, options }) => {
    // Without a name, it is not clear what to do.
    if (command !== "generate" || (names.length === 0 && !options.all)) return false;
    const usesOfficial = options.tsc === true;
    for (const name of names.filter(isFolder)) generateOwn({ folder: resolve(folder, name), usesOfficial }, print);
    const libraries = names.filter((name) => !isFolder(name));
    if (libraries.length > 0 || options.all) {
      generateLibraries({ folder, names: libraries, isAll: options.all === true, usesOfficial, ...(options.out !== undefined && { out: resolve(folder, options.out) }) }, print);
    }
    return true;
  });
