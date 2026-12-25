import type { PureConfig as Settings } from "@pure-program/analysis";
import type { CheckEntry } from "@pure-program/checker";

export { componentsAndHooks, react, vue } from "@pure-program/presets";
export { withChanges } from "@pure-program/analysis/effects";
export type { DeclaredEffect, Effects, FunctionEffects, GlobalEffects, ImportEffects, LibraryEffects, ObjectEffects, ParameterEffects, ValueEffects, WrittenEffects } from "@pure-program/analysis/effects";
export type { Allowed, CheckEntry, Rules } from "@pure-program/checker";

export interface PureConfig extends Settings {
  /**
   * Which rules `pure-program check` runs, and on which files. For each rule, the
   * last entry that is about a file counts. Without this, all rules run except `pure-modules`.
   */
  check?: readonly CheckEntry[];
}

/** For `pure-program.config.ts`. It only helps the editor to complete and check the settings. */
export const defineConfig = (config: PureConfig): PureConfig => config;
