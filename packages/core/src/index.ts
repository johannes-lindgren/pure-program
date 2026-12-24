import { WasmAnalyzer } from "../wasm/core.js";

/** Identifies a function. The host must always give one function the same number. */
export type FunctionId = number;

export interface FunctionFacts {
  /**
   * Functions called in the body, and named functions passed to those calls,
   * each listed once. A callback written in place is not listed, but treated as
   * a part of the body.
   */
  callees: FunctionId[];
  /**
   * The same for functions of which the function catches the errors. If it also
   * calls one without doing so, that one is in `callees` instead.
   */
  caught?: FunctionId[];
  /** Effects of the function itself, without those of the callees. */
  effects: Effect[];
}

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

/** Supplies facts about functions. Must not call back into the analyzer. */
export interface Host {
  facts(id: FunctionId): FunctionFacts;
}

export interface Analyzer {
  /** Analyzes the function and everything it calls, unless already done. */
  purityOf(id: FunctionId): Purity;
  /** Everything that the function does, directly or through other functions. */
  effectsOf(id: FunctionId): Effect[];
  /**
   * The shortest chain of calls that explains why the function has an effect. It
   * starts with the function and ends with the one that has the effect by
   * itself. It is empty if the function does not have the effect.
   */
  explain(id: FunctionId, effect: Effect): ArrayLike<FunctionId>;
  /** Number of functions analyzed so far. */
  readonly analyzedCount: number;
}

/**
 * WebAssembly keeps what it is given until the garbage collector gets time to
 * report that the analyzer is no longer used, and that does not happen in a
 * loop without pauses. A host can hold a whole TypeScript program, so
 * WebAssembly only gets to see it during a call.
 */
export const createAnalyzer = (host: Host): Analyzer => {
  const { current, analyzer } = withoutHost();

  const withHost = <T>(run: () => T): T => {
    current.host = host;
    try {
      return run();
    } finally {
      delete current.host;
    }
  };

  return {
    purityOf: (id) => withHost(() => analyzer.purityOf(id)),
    effectsOf: (id) => withHost(() => analyzer.effectsOf(id)),
    explain: (id, effect) => withHost(() => analyzer.explain(id, effect)),
    get analyzedCount() {
      return analyzer.analyzedCount;
    },
  };
};

/** A function of its own, because a function in `createAnalyzer` would keep the host in memory. */
const withoutHost = (): { current: { host?: Host }; analyzer: WasmAnalyzer } => {
  const current: { host?: Host } = {};
  return { current, analyzer: new WasmAnalyzer({ facts: (id: FunctionId) => current.host!.facts(id) }) };
};
