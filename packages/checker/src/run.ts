/** Runs the checker, which is a program of its own, written in Rust. */
import { once } from "node:events";
import { existsSync } from "node:fs";
import { createRequire } from "node:module";
import { totalmem } from "node:os";
import { dirname, join } from "node:path";
import { EffectsInFiles, type Settings } from "@pure-program/analysis";
import { accessTo } from "./access.js";
import { DESCRIPTIONS } from "./correctness.js";
import { startChecker, startCheckerInBackground, type Access } from "./program.js";

export interface Config {
  settings: Settings;
  /** Which rules run where. */
  check?: unknown;
  /** Whether TypeScript may start content mappers, as with `--runExternalCode`. */
  runExternalCode?: boolean | undefined;
  /** Where the effects of libraries go, as a full path. */
  effectsFolder?: string | undefined;
  /** Patterns in `check` start here. */
  folder: string;
}

export interface Input {
  /** Where the config is looked for, and what paths in messages start from. */
  folder: string;
  config: Config | { error: string };
  /** Texts that count instead of what is on the disk. */
  texts?: Readonly<Record<string, string>>;
  /** Only these files, and no type errors. */
  files?: readonly string[];
  /** Gives no type errors, but also which files were checked. */
  isForLinter?: boolean;
  /** Whether TypeScript may start the content mappers that a `tsconfig.json` names, which runs code of packages. */
  runsExternalCode?: boolean;
  /** Where to keep the effects of libraries that the checker works out itself. Without it, a library that has none is an error. */
  cache?: { folder: string; ownFolder: string; version: string; isChosen: boolean };
  /** Where to keep the results of checks, so that a project in which nothing changed is not checked again. */
  results?: string;
}

export const slashed = (path: string): string => path.replaceAll("\\", "/");

/** JSON has no regular expressions. The config runs in another context, which has a `RegExp` of its own. */
export const withExpressions = (_: string, value: unknown): unknown => {
  if (Object.prototype.toString.call(value) !== "[object RegExp]") return value;
  const { source, flags } = value as RegExp;
  return { regExp: { source, flags } };
};

/** The official TypeScript is found from here. */
export const typescriptFolder = dirname(createRequire(import.meta.url).resolve("@pure-program/typescript/seven"));

/** The folder of the package around a folder. */
const packageAround = (folder: string): string => {
  for (let current = folder; ; current = dirname(current)) {
    if (existsSync(join(current, "package.json"))) return current;
    if (dirname(current) === current) return folder;
  }
};

/**
 * The folder for what can be made again. It belongs to the package where the command
 * runs, and not to the repository, so that no package changes what others depend on.
 * Node.js says where that package has its dependencies.
 */
export const cacheFolderFor = (folder: string): string => {
  const own = packageAround(folder);
  const [first] = createRequire(join(own, "package.json")).resolve.paths("pure-program") ?? [];
  if (first === undefined) throw new Error("Node.js does not say where packages go, so name a folder in pure-program.config.ts: effectsFolder");
  return slashed(join(first, ".cache/pure-program"));
};

/** What the checker gets on its standard input, and the folders that it uses. */
const prepare = (args: readonly string[], { folder, config, files, texts, ...input }: Input): [string, Access] => {
  // Without this, it would seem as if the project used no libraries.
  if (process.versions["pnp"] !== undefined) throw new Error('TypeScript 7 cannot find packages with Yarn Plug\'n\'Play yet. Use "nodeLinker: node-modules" in .yarnrc.yml for now.');
  // The checker compares paths with those of TypeScript, which have `/` on each system.
  const paths = {
    folder: slashed(folder),
    config: "error" in config ? config : { ...config, folder: slashed(config.folder) },
    files: files?.map(slashed),
    texts: texts && Object.fromEntries(Object.entries(texts).map(([name, text]) => [slashed(name), text])),
  };
  const text = JSON.stringify({ ...input, ...paths, typescript: typescriptFolder, memory: totalmem(), descriptions: DESCRIPTIONS }, withExpressions);
  const named = args.filter((arg) => !arg.startsWith("-"));
  // The effects package can be in another repository.
  const libraries = "error" in config ? [] : (config.settings.effects ?? []).flatMap((layer) => Object.values(layer));
  const inFolders = new Set(libraries.flatMap((library) => (library instanceof EffectsInFiles ? library.files.map((file) => dirname(file)) : [])));
  const effectFolders = new Set([...inFolders].map(packageAround));
  const access = accessTo(folder, "error" in config ? named : [config.folder, ...effectFolders, ...named], [input.cache?.folder, input.results].filter((folder) => folder !== undefined));
  return [text, access];
};

/** Returns the exit code and what it printed, if that does not go to the terminal. */
export const runChecker = (args: readonly string[], input: Input, output: "inherit" | "pipe" = "inherit"): { code: number; output: string } => {
  const { status, signal, stdout } = startChecker(args, ...prepare(args, input), ["pipe", output, "inherit"]);
  if (status === null) throw new Error(`The checker was stopped by ${signal ?? "the system"}`);
  return { code: status, output: stdout ?? "" };
};

/** The same while other code goes on. `undefined` if `signal` stopped it. */
export const runCheckerInBackground = async (args: readonly string[], input: Input, signal: AbortSignal): Promise<{ code: number; output: string } | undefined> => {
  if (signal.aborted) return undefined;
  const child = startCheckerInBackground(args, ...prepare(args, input));
  const stop = (): boolean => child.kill("SIGKILL");
  signal.addEventListener("abort", stop);
  try {
    const parts: Buffer[] = [];
    child.stdout?.on("data", (part: Buffer) => parts.push(part));
    const [code, stoppedBy] = (await once(child, "close")) as [number | null, NodeJS.Signals | null];
    if (signal.aborted) return undefined;
    if (code === null) throw new Error(`The checker was stopped by ${stoppedBy ?? "the system"}`);
    return { code, output: Buffer.concat(parts).toString("utf8") };
  } finally {
    signal.removeEventListener("abort", stop);
  }
};
