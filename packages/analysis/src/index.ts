export { EFFECTS, isAction, isNamed, type Effect, type KnownEffect, type NamedEffect, type Purity } from "@pure-program/core";
export { findConfig, loadConfig, readCheckConfig, readForCommand, rootOf, type PureConfig } from "./config.js";
export { readDpts, writeDpts, type Names } from "./dpts.js";
export { describe } from "./describe.js";
export { describeImport, describeLibrary, describeSource, type Described } from "./describe-library.js";

export { digestFiles, isInRepo, packageNameOf, staleness, type Missing, type Problem } from "./effect-files.js";
export {
  generatedIn,
  isMade,
  isRecord,
  madeWith,
  parseLibraryEffects,
  withChanges,
  writeLines,
  type DeclaredEffect,
  type Effects,
  type Escapes,
  type Mutates,
  type EntryPoint,
  type FunctionEffects,
  type GlobalEffects,
  type ImportEffects,
  type LibraryEffects,
  type MadeEffects,
  type ObjectEffects,
  type ParameterEffects,
  type ValueEffects,
  type WrittenEffects,
} from "./effects.js";
export { stripPts, STRIPPED } from "./pts.js";
export { createNames } from "./names.js";
export { distance } from "./spelling.js";
export { labelOf, mistakeIn, TAGS, type EffectList, type Requirement, type Tag } from "./effect-list.js";
export { taggedIn, tagNamesIn, type RequiredTag, type Tagged } from "./tags.js";
export { DEFAULT_TARGET, targetOf, type Platform, type Target } from "./resolve.js";
export { findLibrary, libraryOptions, packageIdOf } from "./library-source.js";
export { importOf } from "./modules.js";
export type { Call } from "./syntax.js";
export { DEFAULT_NAMES } from "./builtins.js";
export { checkEffects, hasLimit, hasLimitInside, namesIn, readSettings, type FunctionList, type PuritySettings, type Settings } from "./trust.js";
export { analyze, isFunctionDefinition, type Explanation, type FunctionNode, type RestrictingCall } from "./typescript-host.js";
export { isInSetup, isSetupCode, isVueFile, readVueFile, resolveVueFile, vueScriptFor, vueScriptOf, writtenName, type VueScript } from "./vue.js";
