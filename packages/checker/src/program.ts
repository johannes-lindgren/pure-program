/** Finds the checker, and starts it. There is a package for each system, and one with WebAssembly, which runs on all of them. */
import { spawnSync, type SpawnSyncReturns, type StdioOptions } from "node:child_process";
import { createRequire } from "node:module";

/** The folders that the checker uses, with everything inside. Only the one in WebAssembly is held to it. */
export interface Access {
  read: readonly string[];
  write: readonly string[];
}

const name = process.platform === "win32" ? "pure-program.exe" : "pure-program";
const system = `${process.platform}-${process.arch}`;
const { resolve } = createRequire(import.meta.url);

const find = (path: string): string | undefined => {
  try {
    return resolve(path);
  } catch {
    return undefined;
  }
};

/** How to start the checker. */
const findProgram = (access: Access): [string, ...string[]] => {
  // It is only there if someone chose it.
  const script = find("@pure-program/checker-wasm/run");
  if (script !== undefined) return [process.execPath, script, JSON.stringify(access)];
  const program = find(`@pure-program/checker-${system}/${name}`);
  if (program !== undefined) return [program];
  throw new Error(`The package @pure-program/checker-${system} is missing. It exists for Linux with glibc, macOS and Windows. If yours is one of those, install again with optional dependencies. Otherwise, install @pure-program/checker-wasm, which runs on every system.`);
};

/** Runs the checker until it ends. Throws if it cannot start. */
export const startChecker = (args: readonly string[], input: string, access: Access, stdio: StdioOptions = "pipe"): SpawnSyncReturns<string> => {
  const [program, ...first] = findProgram(access);
  const result = spawnSync(program, [...first, ...args], { input, stdio, encoding: "utf8", maxBuffer: 2 ** 30 });
  if (result.error) throw result.error;
  return result;
};
