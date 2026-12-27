/** The checker is a program of its own, written in Rust. Only the config is read here, since that is JavaScript. */
import { dirname } from "node:path";
// Not the whole analysis, which takes longer to load than some projects take to check.
import { findConfig, readRunOptions } from "@pure-program/analysis/config";
import { readSettings } from "@pure-program/analysis/settings";
import { slashed, type Config } from "./run.js";

export { findConfig } from "@pure-program/analysis/config";
export { mayRunExternalCode } from "@pure-program/analysis/settings";
export { CORRECTNESS_ERRORS, DESCRIPTIONS, OFF_BY_DEFAULT, type CorrectnessError } from "./correctness.js";
export { correctnessOf, TYPESCRIPT_OPTIONS, type LinterProblem, type LinterResult } from "./linter.js";
export { describeFiles, describeImports, runGenerator, type GeneratorOptions, type LibraryTask, type Outcome, type OwnTask } from "./generator.js";
export { cacheFor, resultsFolderFor } from "./cache.js";
export { cacheFolderFor, runChecker, runCheckerInBackground, slashed, withExpressions, type Config, type Input } from "./run.js";
export type { Allowed, PureModules, Script, CheckEntry, Rules } from "./rules.js";

/** The mistakes in a config are told after those in the arguments, so this does not throw. */
export const readConfig = (folder: string): Config | { error: string } => {
  try {
    const file = findConfig(folder);
    return { settings: readSettings({}, folder), ...readRunOptions(folder), folder: slashed(file === undefined ? folder : dirname(file)) };
  } catch (error) {
    return { error: (error as Error).message };
  }
};
