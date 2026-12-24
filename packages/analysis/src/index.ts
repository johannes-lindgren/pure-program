export type { Effect, Purity } from "@pure-program/core";
export { loadConfig, readForCommand, rootOf, type PureConfig } from "./config.js";
export { describe } from "./describe.js";
export { describeImport, describeLibrary, describeSource, type Described } from "./describe-library.js";

export { isInRepo, packageNameOf, staleness } from "./effect-files.js";
export {
  entryOf,
  isMade,
  isRecord,
  madeWith,
  parseLibraryEffects,
  withChanges,
  writeLines,
  type Effects,
  type EntryPoint,
  type FunctionEffects,
  type ImportEffects,
  type LibraryEffects,
  type MadeEffects,
  type ResultEffects,
} from "./effects.js";
export { taggedIn, tagNamesIn, TAGS, type RequiredTag, type Tag, type Tagged } from "./tags.js";
export { DEFAULT_TARGET, targetOf, type Platform, type Target } from "./resolve.js";
export { findLibrary, libraryOptions, packageIdOf } from "./library-source.js";
export { importOf } from "./modules.js";
export { isComponent, isHook, nameNodeOf } from "./react.js";
export type { Call } from "./syntax.js";
export { readSettings, type FunctionList, type PuritySettings, type Settings } from "./trust.js";
export { analyze, isFunctionDefinition, type Explanation, type FunctionNode } from "./typescript-host.js";
export { isInSetup, isVueFile, readVueFile } from "./vue.js";
