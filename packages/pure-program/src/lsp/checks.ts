/**
 * Decides what to check, and when. Each check is a process of its own, so it can
 * be stopped when its result would be out of date, and leaves no memory behind.
 *
 * There are two kinds. One is about the open files, with their unsaved text. It
 * is fast, but does not notice what a change means for other files. The other is
 * about the whole project.
 */
import { fork } from "node:child_process";
import { once } from "node:events";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { runCheckerInBackground, type Config, type LinterResult } from "@pure-program/checker";
import { cacheFor, resultsFolderFor } from "../cache.js";
import type { ConfigAnswer } from "./read-config.js";

export type Problem = LinterResult["problems"][number];

/** A file that is open in the editor. */
export interface Document {
  uri: string;
  /** With `/` on each system. */
  path: string;
  text: string;
  version: number;
}

export interface Editor {
  /** The open files, by path. */
  documents: ReadonlyMap<string, Document>;
  /** Shows the problems of a file, in the place of those from before. */
  show: (path: string, problems: readonly Problem[]) => void;
  /** Tells that a project cannot be checked. */
  fail: (message: string) => void;
}

export interface Checks {
  /** The text of an open file changed. */
  changed: (path: string) => void;
  /** It has to be among the documents already. */
  opened: (document: Document) => void;
  /** It must not be among the documents any more. */
  closed: (document: Document) => void;
  /** Anything can have changed on the disk. */
  checkAll: () => void;
  stop: () => void;
}

interface Project {
  tsconfig: string;
  /** From the last check of everything. */
  config?: Config;
  files: ReadonlySet<string>;
  problems: ReadonlyMap<string, readonly Problem[]>;
  needsOpenFiles: boolean;
  needsAll: boolean;
  /** Why the last check failed. It is told once. */
  failure?: string | undefined;
}

/** Milliseconds without a change, so that not each key starts a check. */
const PAUSE = 300;

/** What TypeScript says is about its own command. */
const NO_EXTERNAL_CODE = "The tsconfig.json names content mappers, which are packages with code that TypeScript has to run. Allow that with `runExternalCode: true` in pure-program.config.ts.";

/** The one that an editor uses for a file, which is the nearest. */
const tsconfigFor = (path: string): string | undefined => {
  // Nobody can fix the code of installed packages.
  if (path.includes("/node_modules/")) return undefined;
  for (let folder = dirname(path); ; folder = dirname(folder)) {
    const file = join(folder, "tsconfig.json").replaceAll("\\", "/");
    if (existsSync(file)) return file;
    if (dirname(folder) === folder) return undefined;
  }
};

/** Without an answer, `signal` stopped it. */
const readConfig = async (folder: string, signal: AbortSignal): Promise<ConfigAnswer | undefined> => {
  if (signal.aborted) return undefined;
  // What the config prints goes to the log.
  const child = fork(join(import.meta.dirname, "read-config.js"), [folder], { stdio: ["ignore", 2, 2, "ipc"] });
  const stop = (): boolean => child.kill("SIGKILL");
  signal.addEventListener("abort", stop);
  try {
    let answer: ConfigAnswer | undefined;
    child.on("message", (text) => {
      answer = JSON.parse(String(text)) as ConfigAnswer;
    });
    await once(child, "close");
    if (signal.aborted) return undefined;
    if (answer === undefined) throw new Error("The config stopped the process that reads it");
    return answer;
  } finally {
    signal.removeEventListener("abort", stop);
  }
};

const isSaved = ({ path, text }: Document): boolean => {
  try {
    return readFileSync(path, "utf8").replace(/^\uFEFF/, "") === text.replace(/^\uFEFF/, "");
  } catch {
    return false;
  }
};

const byFile = (problems: readonly Problem[]): Map<string, Problem[]> => {
  const found = new Map<string, Problem[]>();
  for (const problem of problems) {
    const list = found.get(problem.fileName);
    if (list) list.push(problem);
    else found.set(problem.fileName, [problem]);
  }
  return found;
};

export const startChecks = ({ documents, show, fail }: Editor): Checks => {
  const projects = new Map<string, Project>();
  let current: AbortController | undefined;
  let timer: NodeJS.Timeout | undefined;
  let isRunning = false;

  /** A file can be in more than one project, which then mostly find the same. */
  const showFiles = (paths: Iterable<string>): void => {
    for (const path of new Set(paths)) {
      const found = [...projects.values()].flatMap(({ problems }) => problems.get(path) ?? []);
      show(path, [...new Map(found.map((problem) => [JSON.stringify([problem.start, problem.end, problem.rule, problem.message]), problem])).values()]);
    }
  };

  const setProblems = (project: Project, problems: ReadonlyMap<string, readonly Problem[]>): void => {
    // An open file without problems is told too, so that an editor knows that it was checked.
    const paths = [...project.problems.keys(), ...problems.keys(), ...[...documents.keys()].filter((path) => project.files.has(path))];
    project.problems = problems;
    showFiles(paths);
  };

  /** Returns whether it came to an end. */
  const check = async (project: Project, isAll: boolean, signal: AbortSignal): Promise<boolean> => {
    const folder = dirname(project.tsconfig);
    if (isAll) {
      const answer = await readConfig(folder, signal);
      if (answer === undefined) return false;
      if (answer.config === undefined) {
        // An editor can start this for every project, also those that do not use it.
        project.files = new Set();
        setProblems(project, new Map());
        return true;
      }
      if ("error" in answer.config) throw new Error(answer.config.error);
      project.config = answer.config;
    }
    const { config } = project;
    if (config === undefined) return true;
    const texts = Object.fromEntries([...documents.values()].filter((document) => !isSaved(document)).map(({ path, text }) => [path, text]));
    const files = [...documents.keys()].filter((path) => project.files.has(path));
    const result = await runCheckerInBackground(
      [project.tsconfig],
      { folder, config, texts, isForLinter: true, runsExternalCode: config.runExternalCode ?? false, cache: cacheFor(folder, config), results: resultsFolderFor(folder), ...(!isAll && { files }) },
      signal,
    );
    if (result === undefined) return false;
    if (result.code === 2) throw new Error(!config.runExternalCode && result.output.includes("--runExternalCode") ? NO_EXTERNAL_CODE : result.output.trim().replace(/^Error: /, ""));
    const { files: checked, problems } = JSON.parse(result.output) as LinterResult;
    const found = byFile(problems);
    if (isAll) {
      project.files = new Set(checked);
      setProblems(project, found);
    } else {
      project.problems = new Map([...project.problems, ...files.map((path) => [path, found.get(path) ?? []] as const)]);
      showFiles(files);
    }
    return true;
  };

  const next = (): Project | undefined => {
    const all = [...projects.values()];
    return all.find(({ needsOpenFiles }) => needsOpenFiles) ?? all.find(({ needsAll }) => needsAll);
  };

  const run = async (): Promise<void> => {
    if (isRunning) return;
    isRunning = true;
    // With a timer, there was a change, and the next check waits for it.
    for (let project = next(); project !== undefined && timer === undefined; project = next()) {
      const isAll = !project.needsOpenFiles;
      project[isAll ? "needsAll" : "needsOpenFiles"] = false;
      current = new AbortController();
      try {
        if (await check(project, isAll, current.signal)) project.failure = undefined;
        else project[isAll ? "needsAll" : "needsOpenFiles"] = true;
      } catch (error) {
        const { message } = error as Error;
        if (message !== project.failure) fail(`${project.tsconfig}: ${message}`);
        project.failure = message;
      }
      current = undefined;
    }
    isRunning = false;
  };

  /** The result of a check that runs would be about the old text. */
  const runSoon = (): void => {
    current?.abort();
    clearTimeout(timer);
    timer = setTimeout(() => {
      timer = undefined;
      void run();
    }, PAUSE);
  };

  /** Returns whether there is a new one. */
  const findProjects = (): boolean => {
    let isNew = false;
    for (const [tsconfig, project] of projects) {
      if (existsSync(tsconfig)) continue;
      setProblems(project, new Map());
      projects.delete(tsconfig);
    }
    for (const path of documents.keys()) {
      const tsconfig = tsconfigFor(path);
      if (tsconfig === undefined || projects.has(tsconfig)) continue;
      projects.set(tsconfig, { tsconfig, files: new Set(), problems: new Map(), needsOpenFiles: false, needsAll: false });
      isNew = true;
    }
    return isNew;
  };

  const checkAll = (): void => {
    findProjects();
    for (const project of projects.values()) {
      project.needsAll = true;
      // The other check does more.
      project.needsOpenFiles = false;
    }
    runSoon();
  };

  return {
    opened: (document) => {
      // People switch between files all the time, which changes nothing.
      const isKnown = [...projects.values()].some(({ files }) => files.has(document.path));
      if (!findProjects() && isKnown && isSaved(document)) showFiles([document.path]);
      else checkAll();
    },
    closed: (document) => {
      // What is on the disk counts again.
      if (!isSaved(document)) checkAll();
    },
    checkAll,
    changed: (path) => {
      for (const project of projects.values()) if (project.files.has(path)) project.needsOpenFiles = true;
      runSoon();
    },
    stop: () => {
      projects.clear();
      clearTimeout(timer);
      current?.abort();
    },
  };
};
