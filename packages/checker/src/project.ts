/** Checks all files of a TypeScript project. This needs TypeScript 7. */
import { availableParallelism, totalmem } from "node:os";
import { dirname, join, resolve } from "node:path";
import { Worker } from "node:worker_threads";
import { closeAll, openProject, type OpenProject } from "@pure-program/typescript/seven";
import { findConfig, readCheckConfig, readSettings, resolveVueFile, vueScriptOf, writtenName } from "@pure-program/analysis";
import ts from "@pure-program/typescript";
import { checkFile } from "./check.js";
import { createSelector, ERROR_NAMES } from "./config.js";
import { createPurity } from "./purity.js";
import type { Problem } from "./rule.js";
import { vueScripts } from "./vue.js";

export interface ProjectResult {
  problems: readonly LocatedProblem[];
  /** How many files were checked. */
  files: number;
}

export interface LocatedProblem extends Problem {
  /** From 1. */
  line: number;
  column: number;
}

/** The name in the place of a rule, for errors of TypeScript itself. */
export const TYPES = "types";

/**
 * Milliseconds for each file. An editor has to answer soon, but a command has to
 * give the same answer on a slow machine as on a fast one.
 */
const TIME_LIMIT = 300_000;

/** What one worker does at a time. */
const CHUNK = 16;
/** Starting a worker takes about as long as checking this many files. */
const WORTH_IT = 150;
/** Each has a TypeScript of its own, and everything that it learned about the project. */
const MEMORY = 2 ** 31;

const located = (text: string, problem: Problem): LocatedProblem => {
  const before = text.slice(0, problem.start);
  const lineStart = before.lastIndexOf("\n") + 1;
  return { ...problem, line: before.split("\n").length, column: problem.start - lineStart + 1 };
};

/** Opens a project with its `.vue` files, which TypeScript would leave out. */
export const openWithVue = (configFile: string): OpenProject => openProject(configFile, vueScripts(configFile));

/** Finds the problems in some files of an open project. */
export const createProjectChecker = ({ program }: OpenProject, folder: string): ((fileName: string) => LocatedProblem[]) => {
  const { timeLimit = TIME_LIMIT, ...settings } = readSettings({}, folder);
  const purity = createPurity(program, { ...settings, timeLimit }, folder);
  const config = findConfig(folder);
  const rulesFor = createSelector(readCheckConfig(folder), config === undefined ? folder : dirname(config), purity);
  return (fileName) => {
    const file = program.getSourceFile(fileName);
    if (!file) return [];
    const script = vueScriptOf(fileName);
    // JavaScript has no types that could be unsafe.
    const rules = rulesFor(writtenName(fileName)).filter(({ name }) => script?.isTypeScript !== false || !name.startsWith("no-"));
    const problems = checkFile(program, file, purity, rules, ERROR_NAMES).map((problem) => located(file.text, problem));
    if (!script) return problems;
    // The last line is ours: it stands for the component.
    return problems.filter(({ start }) => start < script.text.length).map((problem) => ({ ...problem, fileName: script.fileName }));
  };
};

/** Keeps one problem for each library without effects, since one command solves all of them. */
export const oncePerLibrary = (problems: readonly LocatedProblem[]): LocatedProblem[] => {
  const counts = new Map<string, number>();
  for (const { library } of problems) if (library !== undefined) counts.set(library, (counts.get(library) ?? 0) + 1);
  const seen = new Set<string>();
  return problems.flatMap((problem) => {
    const { library, message } = problem;
    if (library === undefined) return [problem];
    if (seen.has(library)) return [];
    seen.add(library);
    const others = counts.get(library)! - 1;
    return [others === 0 ? problem : { ...problem, message: `${message} So does code at ${others} other ${others === 1 ? "place" : "places"}.` }];
  });
};

/** Types depend on the template too, so `vue-tsc` has to check these. */
const isAboutVue = ({ program }: OpenProject, { fileName, pos, end }: { fileName?: string; pos: number; end: number }): boolean => {
  if (fileName === undefined) return false;
  if (vueScriptOf(fileName)) return true;
  // A package can have `.vue` files too, which are read without types.
  const text = program.getSourceFile(fileName)?.text.slice(pos, end).trim() ?? "";
  return /^["'].*\.vue["']$/.test(text) && resolveVueFile(text.slice(1, -1), fileName, program.getCompilerOptions()) !== undefined;
};

const typeErrorsIn = (project: OpenProject): LocatedProblem[] =>
  project.diagnostics().filter((diagnostic) => !isAboutVue(project, diagnostic)).map((diagnostic) => {
    const { fileName = "", pos = 0, end = 0, text, code } = diagnostic;
    const problem = { rule: TYPES, message: `${text} (TS${code})`, fileName, start: pos, end };
    return located(fileName === "" ? "" : (project.program.getSourceFile(fileName)?.text ?? ""), problem);
  });

export const isCode = (fileName: string): boolean => /\.[cm]?tsx?$/.test(fileName) && !/\.d\.([^.]+\.)?[cm]?ts$/.test(fileName);

/** A `tsconfig.json` can have no files itself, and only refer to others. */
export const projectsOf = (configFile: string, seen: ReadonlySet<string> = new Set()): string[] => {
  const path = resolve(configFile);
  if (seen.has(path)) return [];
  const { config, error } = ts.readConfigFile(path, ts.sys.readFile) as { config?: { references?: { path: string }[] }; error?: ts.Diagnostic };
  if (error) throw new Error(`${path}: ${ts.flattenDiagnosticMessageText(error.messageText, " ")}`);
  const others = (config?.references ?? []).map((reference) => {
    const target = resolve(dirname(path), reference.path);
    return target.endsWith(".json") ? target : join(target, "tsconfig.json");
  });
  return [...new Set([path, ...others.flatMap((other) => projectsOf(other, new Set([...seen, path])))])];
};

export interface WorkerData {
  configFile: string;
  folder: string;
  /** The index of the first file that no worker has taken yet. */
  next: Int32Array;
}

/** Takes files until there are none left. All workers and the main thread have them in the same order. */
export const takeFiles = (next: Int32Array, fileNames: readonly string[], check: (fileName: string) => LocatedProblem[]): LocatedProblem[] => {
  const problems: LocatedProblem[] = [];
  for (let start = Atomics.add(next, 0, CHUNK); start < fileNames.length; start = Atomics.add(next, 0, CHUNK)) {
    for (const fileName of fileNames.slice(start, start + CHUNK)) problems.push(...check(fileName));
  }
  return problems;
};

const runWorker = (workerData: WorkerData): Promise<LocatedProblem[]> =>
  new Promise((resolve, reject) => {
    const worker = new Worker(new URL("./worker.js", import.meta.url), { workerData });
    worker.once("message", resolve);
    worker.once("error", reject);
    worker.once("exit", (code) => reject(new Error(`A worker stopped with exit code ${code}`)));
  });

export interface ProjectOptions {
  /** The path of a `tsconfig.json`. */
  configFile: string;
  /** Where the config of pure-program is looked for, and what paths in messages start from. */
  folder: string;
  /** How many processes to use, besides this one. */
  workers?: number;
}

export const checkProject = async ({ configFile, folder, workers }: ProjectOptions): Promise<ProjectResult> => {
  const path = resolve(configFile);
  const project = openWithVue(path);
  try {
    const fileNames = project.fileNames.filter(isCode);
    // Finds mistakes in the config before anything else.
    const check = createProjectChecker(project, folder);
    const fitting = Math.min(availableParallelism() - 1, Math.floor(totalmem() / MEMORY) - 1);
    const others = workers ?? (fileNames.length < WORTH_IT ? 0 : Math.max(0, fitting));
    const next = new Int32Array(new SharedArrayBuffer(4));
    const running = Array.from({ length: others }, () => runWorker({ configFile: path, folder, next }));
    const own = [...typeErrorsIn(project), ...takeFiles(next, fileNames, check)];
    const problems = [...own, ...(await Promise.all(running)).flat()];
    return { files: fileNames.length, problems: problems.sort((a, b) => (a.fileName < b.fileName ? -1 : a.fileName > b.fileName ? 1 : a.start - b.start)) };
  } finally {
    project.close();
    closeAll();
  }
};
