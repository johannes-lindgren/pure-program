import type { Pure } from "@pure-program/types";

/** A minimal stand-in for Vue's `computed`: the getter has to be pure. */
export const computed = <T>(getter: Pure<() => T>): { readonly value: T } => ({
  get value() {
    return getter();
  },
});
