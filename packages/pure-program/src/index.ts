import type { PureConfig } from "@pure-program/analysis";

export { react, vue } from "@pure-program/presets";
export { withChanges } from "@pure-program/analysis/effects";
export type { DeclaredEffect, Effects, FunctionEffects, GlobalEffects, ImportEffects, LibraryEffects, ObjectEffects, ParameterEffects, ValueEffects, WrittenEffects } from "@pure-program/analysis/effects";
export type { PureConfig };

/** For `pure-program.config.ts`. It only helps the editor to complete and check the settings. */
export const defineConfig = (config: PureConfig): PureConfig => config;
