/** `pure-program check`. It reads the config, and leaves the rest to the checker. */
import { readConfig, runChecker } from "@pure-program/checker";
import { closeAll } from "@pure-program/typescript/small";
import { cacheFor, resultsFolderFor } from "./cache.js";

/** Returns the exit code: 1 for problems in the code, 2 if it could not be checked. With `print`, what it says does not go to the terminal. */
export const check = (args: readonly string[], folder: string, print?: (text: string) => void): number => {
  try {
    const config = readConfig(folder);
    // The checker starts a TypeScript of its own.
    closeAll();
    const { runExternalCode = false } = "error" in config ? {} : config;
    const { code, output } = runChecker(args, { folder, config, runsExternalCode: runExternalCode, cache: cacheFor(folder, config), results: resultsFolderFor(folder) }, print ? "pipe" : "inherit");
    print?.(output.replace(/\n$/, ""));
    return code;
  } catch (error) {
    (print ?? console.error)(`Error: ${(error as Error).message}`);
    return 2;
  }
};
