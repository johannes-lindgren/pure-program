import { total, type Line } from "./money.js";

/** Keeps the lines that it gets, so whoever adds one should not change it after that. */
export class Cart {
  lines: readonly Line[] = [];
  discount = 0;

  /** @effects mutates(this), escapes(line) */
  add(line: Line): void {
    this.lines = [...this.lines, line];
  }

  /** @effects mutates(this) */
  clear(): void {
    this.lines = [];
    this.discount = 0;
  }
}

/** @pure */
export const totalOf = (cart: Cart): number => total(cart.lines) - cart.discount;

/** @effects mutates(line) */
export const roundPrice = (line: Line): void => {
  line.price = Math.round(line.price);
};

/**
 * The cart is its own, so filling it is not an effect.
 * @pure
 */
export const cartOf = (skus: readonly string[], price: number): Cart => {
  const cart = new Cart();
  for (const sku of skus) cart.add({ sku, price, count: 1 });
  return cart;
};
