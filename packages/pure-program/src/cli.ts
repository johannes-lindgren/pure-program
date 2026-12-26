import { resolve } from "node:path";
import { parseArgs } from "node:util";
import { convert } from "./convert.js";
import { generateLibraries } from "./libraries.js";
import { generateOwn } from "./own-package.js";
import { strip } from "./strip.js";

const HELP = `Usage: pure-program check [<folder or tsconfig.json>...]
       pure-program generate <folder or library...> [--out <folder>]
       pure-program generate --all [--out <folder>]
       pure-program convert <file...> [--out <file>]
       pure-program strip [<folder or file>...]

Writes effect files, which say what the functions of a package do besides
returning a value. ESLint then reads those instead of the code.

  pure-program check             Finds type errors, effects that are not allowed, and
                                 unsafe code. With --help, it tells more.
  pure-program generate .          For the package in this folder, as a step of its
                                 build. "effects" in its exports says which files.
  pure-program generate dayjs      For an installed library, or an import path such
                                 as react-dom/client. You can name several.
  pure-program generate --all      For all libraries that your code uses, and those
                                 that have a file already, if it is out of date.

  --out <folder>  Where the files for libraries go, such as packages/effects.
                  Not needed once pure-program.config.ts uses the file there.

  pure-program convert effects/index.json
                                 Writes effects/index.d.pts, with the same
                                 declarations as signatures, for you to read.
                                 Nothing else reads it, so do not commit it.
  pure-program strip src         Writes ordinary TypeScript next to each .pts file
                                 in this folder, with tags in place of the facts.`;

/** What starts like a path is a folder, as in `npm install`. */
const isFolder = (name: string): boolean => /^(?:\.|\/|[a-z]:[\\/])/i.test(name);

/** Runs the command, and returns the exit code. */
export const main = (args: readonly string[], folder: string, print: (line: string) => void = console.log): number => {
  try {
    const { positionals, values } = parseArgs({
      args: [...args],
      allowPositionals: true,
      options: { all: { type: "boolean" }, help: { type: "boolean", short: "h" }, out: { type: "string" } },
    });
    const [command, ...names] = positionals;
    if (command === "convert" && names.length > 0 && !values.help && !values.all) {
      if (names.length > 1 && values.out !== undefined) throw new Error("--out is for one file");
      for (const name of names) convert(folder, name, values.out, print);
      return 0;
    }
    if (command === "strip" && !values.help && !values.all && values.out === undefined) {
      strip(folder, names.length > 0 ? names : ["."], print);
      return 0;
    }
    // Without a name, it is not clear what to do.
    if (values.help || command !== "generate" || (names.length === 0 && !values.all)) {
      print(HELP);
      return values.help ? 0 : 1;
    }
    for (const name of names.filter(isFolder)) generateOwn(resolve(folder, name), print);
    const libraries = names.filter((name) => !isFolder(name));
    if (libraries.length > 0 || values.all) {
      generateLibraries({ folder, names: libraries, isAll: values.all === true, ...(values.out !== undefined && { out: resolve(folder, values.out) }) }, print);
    }
    return 0;
  } catch (error) {
    print(`Error: ${(error as Error).message}`);
    return 1;
  }
};
