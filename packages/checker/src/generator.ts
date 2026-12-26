/** Works out what the functions of packages do, for `pure-program generate`. */
import { spawnSync } from "node:child_process";
import { totalmem } from "node:os";
import type { EntryPoint, ImportEffects, Target } from "@pure-program/analysis";
import { findProgram } from "./program.js";
import { typescriptFolder, withExpressions, type Config, type Input } from "./run.js";

/** Libraries from npm, for which there is one file with everything. */
export interface LibraryTask {
  root: string;
  /** The folders of the packages to look in. */
  folders: readonly string[];
  /** Libraries, or import paths. */
  names: readonly string[];
  /** Whether to renew everything else that is out of date. */
  isAll: boolean;
  /** Where to write. */
  out: string;
  /** The path from there to the JSON Schema. */
  schema: string;
}

/** A package of the repository, which names effect files in its `exports`. */
export interface OwnTask {
  /** Its folder. */
  package: string;
  configFile: string;
  files: readonly {
    /** Such as `"."` or `"./dates"`. */
    path: string;
    effects: string;
    /** The TypeScript file that it is about, if `exports` has that too. */
    source?: string;
  }[];
}

/** Libraries of which the declarations are compared with the code. */
export interface ValidateTask {
  root: string;
  /** The folders of the packages to look in. */
  folders: readonly string[];
  /** Import paths. Without any, those that the code imports. */
  names: readonly string[];
}

type Task = { libraries: LibraryTask } | { validate: ValidateTask } | { own: OwnTask } | { describe: readonly string[] } | { imports: readonly string[] };

export interface GeneratorOptions {
  /** Where the command runs. */
  folder: string;
  /** Only for a package of the repository. */
  config?: Config;
  /** Without it, the config says that. */
  target?: Target;
  /** Where to keep the effects of libraries that a package of the repository uses. */
  cache?: Input["cache"];
  /** The version to write into the files. */
  version?: string;
  /** Whether the official TypeScript answers in the place of tsrs. */
  usesOfficial?: boolean;
}

export interface Outcome {
  /** Whether the file has any effects. */
  hasEntries: boolean;
  hasChanged: boolean;
  /** The libraries for which there are no new effects. */
  failed: readonly string[];
}

/** Without `print`, what it says goes to the terminal while it runs. */
export const runGenerator = (task: Task, { folder, config, cache, target, version = "", usesOfficial = false }: GeneratorOptions, print?: (line: string) => void): Outcome => {
  const input = JSON.stringify({ folder, typescript: typescriptFolder, memory: totalmem(), config, cache, usesOfficial, generate: { task, version, target } }, withExpressions);
  const { status, signal, error, stdout, stderr } = spawnSync(findProgram(), ["--generate"], { input, stdio: ["pipe", print ? "pipe" : "inherit", "pipe"], encoding: "utf8", maxBuffer: 2 ** 30 });
  if (error) throw error;
  if (print) for (const line of stdout.split("\n").slice(0, -1)) print(line);
  if (status === null) throw new Error(`The program was stopped by ${signal ?? "the system"}`);
  // Messages of the system can come before it.
  const last = stderr.trimEnd().split("\n").at(-1) ?? "";
  if (!last.startsWith("{")) throw new Error(stderr.trim() || `The program ended with the code ${status}`);
  const outcome = JSON.parse(last) as Outcome | { error: string };
  if ("error" in outcome) throw new Error(outcome.error);
  return outcome;
};

const ask = (task: Task, options: Partial<GeneratorOptions>): unknown => {
  const lines: string[] = [];
  runGenerator(task, { folder: process.cwd(), ...options }, (line) => lines.push(line));
  const answer = JSON.parse(lines.join("\n")) as { error?: string };
  if (answer.error !== undefined) throw new Error(answer.error);
  return answer;
};

/** What the files of one package do, which are JavaScript. The command asks the same for each library. */
export const describeFiles = (files: readonly string[], options: Partial<GeneratorOptions> = {}): EntryPoint[] => (ask({ describe: files }, options) as { entryPoints: EntryPoint[] }).entryPoints;

/** The program only gives memory back when it ends, and each file has a copy of the types of JavaScript. */
const AT_ONCE = 100;

/** Only what importing each of these files does, which takes far less time. They can be from many packages. */
export const describeImports = (files: readonly string[], options: Partial<GeneratorOptions> = {}): ImportEffects[] => {
  const parts = Array.from({ length: Math.ceil(files.length / AT_ONCE) }, (_, index) => files.slice(index * AT_ONCE, (index + 1) * AT_ONCE));
  return parts.flatMap((part) => ask({ imports: part }, options) as ImportEffects[]);
};
