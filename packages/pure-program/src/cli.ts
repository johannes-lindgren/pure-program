import { convert } from "./convert.js";
import { generate } from "./generate.js";
import { strip } from "./strip.js";
import { runWith } from "./usage.js";
import { validate } from "./validate.js";

/** Runs the command, and returns the exit code. With `given`, what it says does not go to the terminal. */
export const main = (args: readonly string[], folder: string, given?: (line: string) => void): number => {
  const print = given ?? console.log;
  if (args[0] === "generate") return generate(args, folder, given);
  if (args[0] === "validate") return validate(args, folder, given);
  return runWith(args, print, ({ command, names, options }) => {
    if (options.all || options.tsc) return false;
    if (command === "convert" && names.length > 0) {
      if (names.length > 1 && options.out !== undefined) throw new Error("--out is for one file");
      for (const name of names) convert(folder, name, options.out, print);
      return true;
    }
    if (command === "strip" && options.out === undefined) {
      strip(folder, names.length > 0 ? names : ["."], print);
      return true;
    }
    return false;
  });
};
