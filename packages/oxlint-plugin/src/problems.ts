/** Asks the checker of `pure-program check` what is wrong in a project, or in one of its files. */
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { cacheFor, readConfig, resultsFolderFor, runChecker, TYPESCRIPT_OPTIONS, type LinterProblem } from "@pure-program/checker";

export interface Place {
  /** Where Oxlint runs. Paths in messages start from here. */
  folder: string;
  tsconfig: string;
}

export interface Checked {
  /** By file, for all files that were checked. */
  files: ReadonlyMap<string, readonly LinterProblem[]>;
  /** What is wrong with the `tsconfig.json`. */
  ofProject: readonly LinterProblem[];
}

export const slashed = (path: string): string => path.replaceAll("\\", "/");

export const nearestProject = (folder: string): string | undefined => {
  const file = join(folder, "tsconfig.json");
  if (existsSync(file)) return file;
  const parent = dirname(folder);
  return parent === folder ? undefined : nearestProject(parent);
};

/** Without a file, this checks the whole project, and keeps the result for the next run. */
export const checkProject = ({ folder, tsconfig }: Place, file?: { name: string; text: string }): Checked => {
  const project = dirname(tsconfig);
  const config = readConfig(project);
  const input = {
    folder,
    config,
    isForLinter: true,
    runsExternalCode: "error" in config ? false : (config.runExternalCode ?? false),
    cache: cacheFor(project, config),
    ...(file ? { texts: { [file.name]: file.text }, files: [file.name] } : { results: resultsFolderFor(project) }),
  };
  const { code, output } = runChecker([slashed(tsconfig)], input, "pipe");
  if (code === 2) throw new Error(output.trim().replace(/^Error: /, ""));
  const { files: names, problems } = JSON.parse(output) as { files: string[]; problems: (LinterProblem & { fileName: string })[] };
  const files = new Map(names.map((name): [string, LinterProblem[]] => [name, []]));
  for (const problem of problems) if (problem.rule !== TYPESCRIPT_OPTIONS) files.get(problem.fileName)?.push(problem);
  return { files, ofProject: problems.filter(({ rule }) => rule === TYPESCRIPT_OPTIONS) };
};
