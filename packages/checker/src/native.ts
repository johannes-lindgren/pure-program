/** Runs the checker, which is a program of its own, written in Rust. Only the config is read here, since that is JavaScript. */
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { existsSync } from "node:fs";
import { totalmem } from "node:os";
import { dirname, join } from "node:path";
import { findConfig, readCheckConfig, readSettings, type Settings } from "@pure-program/analysis";

export interface Config {
  settings: Settings;
  /** Which rules run where. */
  check?: unknown;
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
}

const slashed = (path: string): string => path.replaceAll("\\", "/");

/** The mistakes in a config are told after those in the arguments, so this does not throw. */
export const readConfig = (folder: string): Config | { error: string } => {
  try {
    const file = findConfig(folder);
    return { settings: readSettings({}, folder), check: readCheckConfig(folder), folder: slashed(file === undefined ? folder : dirname(file)) };
  } catch (error) {
    return { error: (error as Error).message };
  }
};

/** JSON has no regular expressions. The config runs in another context, which has a `RegExp` of its own. */
const withExpressions = (_: string, value: unknown): unknown => {
  if (Object.prototype.toString.call(value) !== "[object RegExp]") return value;
  const { source, flags } = value as RegExp;
  return { regExp: { source, flags } };
};

const packageFile = createRequire(import.meta.url).resolve("@pure-program/typescript/seven");

/** In this repository, it is where Cargo puts it. */
const findProgram = (): string => {
  const name = process.platform === "win32" ? "pure-program.exe" : "pure-program";
  const target = join(import.meta.dirname, "../../../target");
  const found = [process.env["PURE_PROGRAM_BINARY"], join(target, "release", name), join(target, "debug", name)].find((path) => path !== undefined && existsSync(path));
  if (found === undefined) throw new Error("The checker is not built. Run `cargo build --release`.");
  return found;
};

/** Returns the exit code and what it printed, if that does not go to the terminal. */
export const runChecker = (args: readonly string[], { folder, ...input }: Input, output: "inherit" | "pipe" = "inherit"): { code: number; output: string } => {
  const text = JSON.stringify({ ...input, folder: slashed(folder), typescript: dirname(packageFile), memory: totalmem() }, withExpressions);
  const { status, signal, error, stdout } = spawnSync(findProgram(), args, { input: text, stdio: ["pipe", output, "inherit"], encoding: "utf8", maxBuffer: 2 ** 30 });
  if (error) throw error;
  if (status === null) throw new Error(`The checker was stopped by ${signal ?? "the system"}`);
  return { code: status, output: stdout ?? "" };
};
