/** A minimal stand-in for Vue's `computed`: the getter has to be pure. */
export const computed = <T>(/** @pure */ getter: () => T): { readonly value: T } => ({
  get value() {
    return getter();
  },
});
