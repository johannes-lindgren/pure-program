/** `pure-program validate`. The program in Rust compares the declarations of libraries with their code. */
import { readForCommand, rootOf } from "@pure-program/analysis/config";
import { runGenerator } from "@pure-program/checker";
import { runWith } from "./usage.js";
import { VERSION } from "./version.js";
import { foldersOf } from "./workspace.js";

/** Returns the exit code, which is 1 if something in the declarations is wrong. With `print`, what it says does not go to the terminal. */
export const validate = (args: readonly string[], start: string, print?: (line: string) => void): number => {
  let hasMistakes = false;
  const code = runWith(args, print ?? console.log, ({ command, names, options }) => {
    if (command !== "validate" || options.all || options.out !== undefined) return false;
    const folder = start.replaceAll("\\", "/");
    const root = rootOf(folder);
    const all = foldersOf(root);
    const inside = all.filter((each) => each === folder || each.startsWith(`${folder}/`));
    const { target } = readForCommand(folder);
    const task = { root, folders: inside.length > 0 ? inside : all, names };
    const { failed } = runGenerator({ validate: task }, { folder, target, version: VERSION, usesOfficial: options.tsc === true }, print);
    hasMistakes = failed.length > 0;
    return true;
  });
  return hasMistakes ? 1 : code;
};
