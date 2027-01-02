import type { SharedConfig as Settings } from "@pure-program/analysis";
import type { CheckEntry } from "@pure-program/checker";

export { browser, cloudflare, componentsAndHooks, node, react, reactImports, vue, vueImports } from "@pure-program/presets";
export type { Platform } from "@pure-program/presets";
export { escapes, global, mutates, param, thisObject, variable, withChanges } from "@pure-program/analysis/effects";
export type { Argument, DeclaredEffect, EffectOutside, EffectsByVersion, Escapes, FunctionEffects, GlobalEffects, ImportEffects, LibraryEffects, Mutates, ObjectEffects, Outside, PackageEffects, ParameterEffects, Reason, Reviewed, ValueEffects, VersionSource, WrittenEffects } from "@pure-program/analysis/effects";
export type { Effects } from "@pure-program/analysis";
export type { Allowed, CheckEntry, PureModules, Rules, Script } from "@pure-program/checker";

/** A config that others can start from. */
export interface SharedConfig extends Settings {
  /**
   * Which rules `pure-program check` runs, and on which files. For each rule, the
   * last entry that is about a file counts. Without this, all rules run except `pure-modules`.
   */
  check?: readonly CheckEntry[];
}

export interface PureConfig extends SharedConfig {
  /**
   * What to start from, such as `react`, or a config that several projects share. What is
   * in the config itself is added to these. For `check`, that means that its entries come last.
   */
  extends?: readonly SharedConfig[];
}

/** For `pure-program.config.ts`. It only helps the editor to complete and check the settings. */
export const defineConfig = (config: PureConfig): PureConfig => config;
