/** What `check` in `pure-program.config.ts` can have. The checker itself is written in Rust, and also looks for mistakes in it. */
import type { AcceptedImport, DeclaredEffect, EffectOutside, Mutates, Outside } from "@pure-program/analysis";
import type { CorrectnessError } from "./correctness.js";

/** Which functions this is about, and the only effects that those may have. */
export interface Allowed {
  /** Functions with these names. Without it, all of them. */
  functions?: RegExp;
  /**
   * Functions that give the function that they get, or one like it. In
   * `const Todo = memo(() => ...)`, the inner function has the name `Todo` if `memo` is listed.
   */
  wrappers?: readonly string[];
  /** The names of effects, and `mutates(param(0))` or `escapes(param(0))` for an argument that may be changed or kept. */
  allow: readonly DeclaredEffect[];
  /** Why, for the error. Without this, it lists what is allowed. */
  message?: string;
}

/** Files that are there to do something when they run. */
export interface Script {
  /** A file, or a pattern such as `scripts/*.ts`, from the folder of the config. */
  path: string;
  /** The only effects that they may have, at the top level and through what they import. Without it, they can have any. */
  effects?: readonly EffectOutside[];
}

export interface PureModules {
  /** What importing a library may do, by its path as written in the import. `*` stands for any text. */
  allow?: readonly AcceptedImport[];
  /** Files such as `src/main.ts`. What they do still counts for a file that imports them. */
  scripts?: readonly Script[];
}

/** With `false`, a rule is off. The names of errors about [correctness](./correctness.ts) are rules too, and are on, apart from `strict-boolean-expressions`. */
export interface Rules extends Partial<Record<CorrectnessError, boolean>> {
  /** Which functions may have which effects. An empty list only checks what is passed to functions of libraries. */
  "allowed-effects"?: readonly Allowed[] | boolean;
  /**
   * What no code of the project may change, such as `mutates(global("fetch"))` for `window.fetch`. In a
   * name, `*` stands for one name. If not set, that is all of `window` and the prototypes of built-in classes.
   */
  "forbidden-effects"?: readonly Mutates<Extract<Outside, { kind: "global" }>>[] | boolean;
  /** Importing a module must not do anything, besides what this accepts. Off if not set, because the module that starts an app has to. */
  "pure-modules"?: PureModules | boolean;
  /** Functions with a tag such as `@pure` must be what that says. */
  "require-pure"?: boolean;
  /** Code that TypeScript accepts, but that is probably a mistake, such as `value as Type`. This stands for all errors about that, apart from `strict-boolean-expressions`, which only runs if it has an entry of its own. One with an entry of its own goes by that. */
  correctness?: boolean;
  /** The project must have the options of TypeScript without which it accepts code that can fail. `files` is about its `tsconfig.json`. */
  "typescript-options"?: boolean;
}

export interface CheckEntry {
  /** Patterns such as `src/**`, from the folder of the config. Without it, all files. */
  files?: string | readonly string[];
  /** Files that this entry is not about. */
  ignores?: string | readonly string[];
  rules: Rules;
}
