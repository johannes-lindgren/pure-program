import { loadPrices } from "./api.js";
import { Cart, roundPrice, totalOf } from "./cart.js";
import { formatted, parsePrice } from "./money.js";
import { enqueue } from "./outbox.js";

const KEY = "last-order";

/** @effects storage, throws */
export const remember = (order: { id: string; total: number }): void => {
  localStorage.setItem(KEY, JSON.stringify({ id: order.id, total: order.total }));
};

/** @effects random */
export const newId = (): string => Math.random().toString(36).slice(2);

/**
 * The effects of everything that it calls add up here.
 * @effects network, storage, random,
 *   throws
 */
export const checkout = async (skus: readonly string[]): Promise<string> => {
  const prices = await loadPrices(skus);
  const cart = new Cart();
  skus.forEach((sku, index) => {
    const line = { sku, price: parsePrice(prices[index] ?? ""), count: 1 };
    // The line was made here, so changing it is fine.
    roundPrice(line);
    cart.add(line);
  });
  const order = { id: newId(), total: totalOf(cart) };
  remember(order);
  enqueue({ id: order.id });
  return formatted(order.total);
};

/** @effects network, escapes(note) */
export const sendNote = (note: { text: string }): void => {
  enqueue(note);
};
