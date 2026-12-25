/** `pure-program check`. It runs on TypeScript 7, unlike the other commands, so nothing else may be imported before it. */
import { checkProject, oncePerLibrary, projectsOf, type LocatedProblem } from "@pure-program/checker/project";
import { existsSync, statSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { parseArgs } from "node:util";

const HELP = `Usage: pure-program check [<folder or tsconfig.json>...] [--workers <number>] [--json]

Finds type errors, effects that are not allowed, and unsafe code such as type
assertions. "check" in pure-program.config.ts says which rules run where.

  --workers <number>  How many processes to use besides the first one. By default,
                      that depends on the project and the computer.
  --json              Prints the problems as JSON.`;

const configIn = (path: string): string => {
  const found = existsSync(path) && statSync(path).isDirectory() ? join(path, "tsconfig.json") : path;
  if (!existsSync(found)) throw new Error(`There is no ${found}`);
  return found;
};

const textOf = ({ fileName, line, column, message, rule }: LocatedProblem, folder: string): string =>
  `${fileName === "" ? "tsconfig.json" : `${relative(folder, fileName).replaceAll("\\", "/")}:${line}:${column}`} ${message} [${rule}]`;

const count = (number: number, name: string): string => `${number} ${name}${number === 1 ? "" : "s"}`;

/** Runs the command, and returns the exit code: 1 for problems in the code, 2 if it could not be checked. */
export const check = async (args: readonly string[], folder: string, print: (line: string) => void = console.log): Promise<number> => {
  try {
    const { positionals, values } = parseArgs({
      args: [...args],
      allowPositionals: true,
      options: { help: { type: "boolean", short: "h" }, json: { type: "boolean" }, workers: { type: "string" } },
    });
    if (values.help) {
      print(HELP);
      return 0;
    }
    const workers = values.workers === undefined ? undefined : Number(values.workers);
    if (workers !== undefined && !(Number.isInteger(workers) && workers >= 0)) throw new Error("--workers needs a whole number");
    const configs = [...new Set((positionals.length > 0 ? positionals : ["."]).flatMap((name) => projectsOf(configIn(resolve(folder, name)))))];

    const start = performance.now();
    const problems = new Map<string, LocatedProblem>();
    let files = 0;
    for (const configFile of configs) {
      const result = await checkProject({ configFile, folder, ...(workers !== undefined && { workers }) });
      files += result.files;
      // A file can be in more than one project.
      for (const problem of result.problems) problems.set([problem.fileName, problem.start, problem.rule, problem.message].join("\n"), problem);
    }
    const all = oncePerLibrary([...problems.values()]);
    if (values.json) print(JSON.stringify(all, null, 2));
    else {
      for (const problem of all) print(textOf(problem, folder));
      if (files === 0) throw new Error(`There are no TypeScript files in ${configs.map((name) => relative(folder, name)).join(", ")}`);
      print(`${all.length > 0 ? "\n" : ""}${count(all.length, "problem")} in ${count(files, "file")} (${((performance.now() - start) / 1000).toFixed(1)} s)`);
    }
    return all.length > 0 ? 1 : 0;
  } catch (error) {
    print(`Error: ${(error as Error).message}`);
    return 2;
  }
};
