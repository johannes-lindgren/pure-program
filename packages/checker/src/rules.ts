/** What `check` in `pure-program.config.ts` can have. The checker itself is written in Rust, and also looks for mistakes in it. */
import type { DeclaredEffect } from "@pure-program/analysis";

/** Which functions this is about, and the only effects that those may have. */
export interface Allowed {
  /** Functions with these names. Without it, all of them. */
  functions?: RegExp;
  /**
   * Functions that give the function that they get, or one like it. In
   * `const Todo = memo(() => ...)`, the inner function has the name `Todo` if `memo` is listed.
   */
  wrappers?: readonly string[];
  /** The names of effects, and `{ mutates: 0 }` or `{ escapes: 0 }` for an argument that may be changed or kept. */
  allow: readonly DeclaredEffect[];
  /** Why, for the error. Without this, it lists what is allowed. */
  message?: string;
}

/** With `false`, a rule is off. */
export interface Rules {
  /** Which functions may have which effects. An empty list only checks what is passed to functions of libraries. */
  "allowed-effects"?: readonly Allowed[] | boolean;
  /** Importing a module must not do anything. Off if not set, because the module that starts an app has to. */
  "pure-modules"?: boolean;
  /** Functions with a tag such as `@pure` must be what that says. */
  "require-pure"?: boolean;
  /** No `any` in types. */
  "no-any"?: boolean;
  /** No `value as Type`, unless TypeScript would accept the value without it. */
  "no-assertion"?: boolean;
  /** No `value!`. */
  "no-non-null"?: boolean;
  /** No `@ts-ignore`, `@ts-expect-error` or `@ts-nocheck`. */
  "no-ts-comment"?: boolean;
  /** No use of a value that has the type `any`, such as what `JSON.parse` returns. */
  "no-unsafe-any"?: boolean;
}

export interface CheckEntry {
  /** Patterns such as `src/**`, from the folder of the config. Without it, all files. */
  files?: string | readonly string[];
  /** Files that this entry is not about. */
  ignores?: string | readonly string[];
  rules: Rules;
}
