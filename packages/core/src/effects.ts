/** The names of effects. This is apart from the engine, so that nobody has to load WebAssembly for it. */

/** Something that a function does besides returning a value. */
export type Effect = KnownEffect | NamedEffect;

/** An effect that the settings or the built-ins give a name of its own, such as `react:hook` or `random`. */
export type NamedEffect = string & {};

/** The effects that the analysis finds by itself. */
export type KnownEffect =
  /** It changes something outside the function, or calls something like `Math.random`. */
  | "sideEffect"
  /** It does something that the analyzer cannot follow. */
  | "unknown"
  /** It reads a value of which changes are tracked, such as a `Ref` in Vue. */
  | "readsReactive"
  /** It reads something else outside the function that can change. */
  | "readsMutable"
  /** It can end with an error, or return a promise that does. */
  | "throws";

/** All of those, with what says most about a function first. */
export const EFFECTS: readonly KnownEffect[] = ["sideEffect", "throws", "readsMutable", "readsReactive", "unknown"];

export const isKnown = (effect: Effect): effect is KnownEffect => EFFECTS.includes(effect as KnownEffect);

export const isNamed = (effect: Effect): boolean => !isKnown(effect);

/**
 * Whether this is more than reading something or throwing an error. Those two do
 * not matter for importing a module, and every effect that has a name does.
 */
export const isAction = (effect: Effect): boolean => effect === "sideEffect" || effect === "unknown" || isNamed(effect);

/** A summary of the effects. A pure function has none, and `"unknown"` means that this is the only one. */
export type Purity = "pure" | "impure" | "unknown";
