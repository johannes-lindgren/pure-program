import type { Item } from "./pricing.js";

/** @pure */
export const vat = (price: number): number => price * 0.25;

// Cannot be `@pure`, because it logs. The other tags keep the rest: it leaves its argument alone and never throws.
/** @noThrow @noMutation */
export const logged = (items: readonly Item[]): number => {
  console.log(items);
  return items.length;
};

/** @pure */ // Reported by the linter: the text may not be JSON.
export const parse = (text: string): unknown => JSON.parse(text);

/** @pure */ // Reported by the linter: this sorts the list of the caller.
export const cheapest = (items: Item[]): Item | undefined => items.sort((a, b) => a.price - b.price)[0];

/** @prue */ // Reported by the linter: there is no such tag.
export const discount = (price: number): number => price * 0.9;

/** The tag on the parameter asks for a pure function from everyone who calls this. */
export const once = <T>(/** @pure */ compute: () => T): T => compute();

export const price = once(() => vat(100));
export const now = once(() => Date.now()); // Reported by the linter: the time changes.
