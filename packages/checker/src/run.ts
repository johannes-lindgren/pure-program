/** Runs the checker, which is a program of its own, written in Rust. */
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { totalmem } from "node:os";
import { dirname } from "node:path";
import type { Settings } from "@pure-program/analysis";
import { DESCRIPTIONS } from "./correctness.js";
import { findProgram } from "./program.js";

export interface Config {
  settings: Settings;
  /** Which rules run where. */
  check?: unknown;
  /** Whether TypeScript may start content mappers, as with `--runExternalCode`. */
  runExternalCode?: boolean | undefined;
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

/** Returns the exit code and what it printed, if that does not go to the terminal. */
export const runChecker = (args: readonly string[], { folder, ...input }: Input, output: "inherit" | "pipe" = "inherit"): { code: number; output: string } => {
  // Without this, it would seem as if the project used no libraries.
  if (process.versions["pnp"] !== undefined) throw new Error('TypeScript 7 cannot find packages with Yarn Plug\'n\'Play yet. Use "nodeLinker: node-modules" in .yarnrc.yml for now.');
  const text = JSON.stringify({ ...input, folder: slashed(folder), typescript: typescriptFolder, memory: totalmem(), descriptions: DESCRIPTIONS }, withExpressions);
  const { status, signal, error, stdout } = spawnSync(findProgram(), args, { input: text, stdio: ["pipe", output, "inherit"], encoding: "utf8", maxBuffer: 2 ** 30 });
  if (error) throw error;
  if (status === null) throw new Error(`The checker was stopped by ${signal ?? "the system"}`);
  return { code: status, output: stdout ?? "" };
};
