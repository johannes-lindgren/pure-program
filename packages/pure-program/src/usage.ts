/** What the arguments of the command mean. */
import { parseArgs } from "node:util";
import type { Print } from "./workspace.js";

const HELP = `Usage: pure-program check [<folder or tsconfig.json>...]
       pure-program generate <folder or library...> [--out <folder>] [--tsc]
       pure-program generate --all [--out <folder>] [--tsc]
       pure-program validate [<library>...] [--tsc]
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

  pure-program validate dayjs      Compares the declarations (.d.ts) of a library with
                                 its code, and tells what cannot be true. Without
                                 a name, it does that for all that your code uses.

  --out <folder>  Where the files for libraries go, such as packages/effects.
                  Not needed once pure-program.config.ts uses the file there.
  --tsc           Uses the official TypeScript 7.1, which is slower, instead
                  of the one that is built in.

  pure-program convert effects/index.json
                                 Writes effects/index.d.pts, with the same
                                 declarations as signatures, for you to read.
                                 Nothing else reads it, so do not commit it.
  pure-program strip src         Writes ordinary TypeScript next to each .pts file
                                 in this folder, with tags in place of the facts.`;

export interface Arguments {
  command: string | undefined;
  names: string[];
  options: { all?: boolean; help?: boolean; out?: string; tsc?: boolean };
}

/** Runs a command, which returns `false` if the arguments are not clear. Returns the exit code. */
export const runWith = (args: readonly string[], print: Print, run: (given: Arguments) => boolean): number => {
  try {
    const { positionals, values: options } = parseArgs({
      args: [...args],
      allowPositionals: true,
      options: { all: { type: "boolean" }, help: { type: "boolean", short: "h" }, out: { type: "string" }, tsc: { type: "boolean" } },
    });
    const [command, ...names] = positionals;
    if (!options.help && run({ command, names, options })) return 0;
    print(HELP);
    return options.help ? 0 : 1;
  } catch (error) {
    print(`Error: ${(error as Error).message}`);
    return 1;
  }
};
