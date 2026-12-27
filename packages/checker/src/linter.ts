/**
 * Finds errors of correctness for a linter, which asks about one file after the other.
 *
 * Checking one file means that TypeScript reads the whole project, so checking
 * all files at once takes hardly longer than checking a few. But an editor asks
 * about one file again and again, with a text that is not saved.
 */
import { mkdirSync, readFileSync, readdirSync, renameSync, rmdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { isMainThread, threadId } from "node:worker_threads";
import { OFF_BY_DEFAULT } from "./correctness.js";
import { runChecker, slashed } from "./run.js";

/** The name of the error about options that TypeScript needs. */
export const TYPESCRIPT_OPTIONS = "typescript-options";

export interface LinterProblem {
  rule: string;
  message: string;
  /** The places are in UTF-16 code units. For `typescript-options`, they mean nothing. */
  start: number;
  end: number;
}

/** From 1, in UTF-16 code units. */
interface Lines {
  line: number;
  column: number;
  endLine: number;
  endColumn: number;
}

/** What the checker prints with `isForLinter`. */
export interface LinterResult {
  /** All files that were checked. */
  files: string[];
  problems: (LinterProblem &
    Lines & {
      fileName: string;
      /** The parts of the message, if it has any. */
      details?: {
        /** Without the other places and the help. */
        text: string;
        help: string | null;
        related: { message: string; place: Lines & { fileName: string } }[];
      };
    })[];
}

/** What is known about each file of a project. Each answer is given once. */
interface Whole {
  byFile: Map<string, LinterProblem[]>;
  given: Set<string>;
}

interface Project {
  whole?: Whole | undefined;
  first?: string;
  /** An editor or the like asks about the same file again. */
  isRepeated: boolean;
  lastUse: number;
}

/** What is checked, and whether TypeScript may start the content mappers that it names. */
interface Place {
  tsconfig: string;
  runsExternalCode: boolean;
}

/** Milliseconds. A linter that runs once asks all the time. After a break, files can have changed. */
const BREAK = 10_000;

/** ESLint itself knows which rules are off. */
const RULES = { "allowed-effects": false, "pure-modules": false, "require-pure": false, ...Object.fromEntries([...OFF_BY_DEFAULT].map((name) => [name, true])) };

/** What TypeScript says is about its own command. */
const NO_EXTERNAL_CODE = "The `tsconfig.json` names content mappers, which are packages with code that TypeScript has to run. Allow that with `runExternalCode: true` in `settings[\"pure-program\"]` of the config of ESLint, or in `pure-program.config.ts`";

const run = ({ tsconfig, runsExternalCode }: Place, file?: { name: string; text: string }): LinterResult => {
  const folder = dirname(tsconfig);
  const only = file && { texts: { [file.name]: file.text }, files: [file.name] };
  const config = { settings: { root: folder }, check: [{ rules: RULES }], folder };
  const { code, output } = runChecker([tsconfig], { folder, config, isForLinter: true, runsExternalCode, ...only }, "pipe");
  if (code === 2) throw new Error(!runsExternalCode && output.includes("--runExternalCode") ? NO_EXTERNAL_CODE : output.trim());
  return JSON.parse(output) as LinterResult;
};

const sorted = ({ files, problems }: LinterResult): Whole["byFile"] => {
  const byFile = new Map(files.map((name): [string, LinterProblem[]] => [name, []]));
  for (const problem of problems) {
    // Something about the project counts for all of its files.
    const concerned = problem.rule === TYPESCRIPT_OPTIONS ? byFile.values() : [byFile.get(problem.fileName) ?? []];
    for (const list of concerned) list.push(problem);
  }
  return byFile;
};

const exists = (path: string): boolean => statSync(path, { throwIfNoEntry: false }) !== undefined;

/** Creates a folder, unless another thread was faster. */
const isFirst = (folder: string): boolean => {
  try {
    mkdirSync(folder, { mode: 0o700 });
    return true;
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "EEXIST") return false;
    throw error;
  }
};

/**
 * With `--concurrency`, ESLint runs in threads that know nothing of each other.
 * One of them checks the project, and leaves the result for the others in a file.
 */
const shared = (place: Place): LinterResult => {
  const start = Math.floor(Date.now() - process.uptime() * 1000);
  const user = process.getuid?.() ?? 0;
  const folder = join(tmpdir(), `pure-program-${user}-${process.pid}`);
  isFirst(folder);
  // Another user must not be able to say that all is well.
  const { uid, mtimeMs } = statSync(folder);
  if (process.getuid !== undefined && uid !== user) return run(place);
  // An earlier process with this number may have been stopped before it could clean up.
  const key = createHash("sha256").update(JSON.stringify(place)).digest("hex").slice(0, 16);
  if (mtimeMs < start - 1000) {
    rmSync(folder, { recursive: true, force: true });
    isFirst(folder);
  }
  const marker = join(folder, `thread-${threadId}`);
  if (!exists(marker)) {
    writeFileSync(marker, "");
    process.on("exit", () => {
      rmSync(marker, { force: true });
      if (readdirSync(folder).some((name) => name.startsWith("thread-"))) return;
      rmSync(folder, { recursive: true, force: true });
    });
  }

  const result = join(folder, `${key}.json`);
  const lock = join(folder, key);
  const signal = new Int32Array(new SharedArrayBuffer(4));
  while (!exists(result)) {
    if (isFirst(lock)) {
      try {
        // It may have come just before.
        if (exists(result)) break;
        const found = run(place);
        writeFileSync(`${result}.new`, JSON.stringify(found), { mode: 0o600 });
        renameSync(`${result}.new`, result);
        return found;
      } finally {
        rmdirSync(lock);
      }
    }
    Atomics.wait(signal, 0, 0, 50);
  }
  return JSON.parse(readFileSync(result, "utf8")) as LinterResult;
};

const projects = new Map<string, Project>();

const isSaved = (fileName: string, text: string): boolean => {
  try {
    return readFileSync(fileName, "utf8").replace(/^\uFEFF/, "") === text;
  } catch {
    return false;
  }
};

const fromWhole = (project: Project, place: Place, name: string): LinterProblem[] | undefined => {
  if (project.whole?.given.has(name) || (project.whole === undefined && project.first === name)) {
    project.isRepeated = true;
    project.whole = undefined;
  }
  if (project.isRepeated) return undefined;
  if (project.whole === undefined) {
    // Maybe there is only one file to check. ESLint only starts threads if there are many.
    if (isMainThread && project.first === undefined) {
      project.first = name;
      return undefined;
    }
    project.whole = { byFile: sorted(isMainThread ? run(place) : shared(place)), given: new Set(project.first === undefined ? [] : [project.first]) };
  }
  project.whole.given.add(name);
  return project.whole.byFile.get(name);
};

/** Without an answer, the file is in no project. */
export const correctnessOf = (fileName: string, text: string, tsconfigFile: string, runsExternalCode = false): readonly LinterProblem[] | undefined => {
  const name = slashed(fileName);
  const place = { tsconfig: slashed(tsconfigFile), runsExternalCode };
  const key = JSON.stringify(place);
  let project = projects.get(key);
  if (project === undefined || (!project.isRepeated && Date.now() - project.lastUse > BREAK)) {
    project = { isRepeated: false, lastUse: 0 };
    projects.set(key, project);
  }
  // While someone types, or ESLint fixes a file, the rest is as it was.
  if (!isSaved(fileName, text)) return sorted(run(place, { name, text })).get(name);
  const found = fromWhole(project, place, name) ?? sorted(run(place, { name, text })).get(name);
  project.lastUse = Date.now();
  return found;
};
