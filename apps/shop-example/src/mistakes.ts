/** Each of these is reported by the linter. The test has the whole list. */
import { loadPrice, priceLabel, withRetry } from "./api.js";
import { roundPrice, type Cart } from "./cart.js";
import { total, type Line } from "./money.js";
import { enqueue } from "./outbox.js";

/** @pure */ // It changes the line of the caller.
export const roundedTotal = (line: Line): number => {
  roundPrice(line);
  return total([line]);
};

/** @effects network */ // It throws as well.
export const priceOf = async (sku: string): Promise<string> => loadPrice(sku);

/** @effects mutates(target) */ // It changes the other one too.
export const move = (target: Line, source: Line): void => {
  target.count += source.count;
  source.count = 0;
};

/** @effects mutates(cart) */ // The cart keeps the line.
export const addTo = (cart: Cart, line: Line): void => {
  cart.add(line);
};

/** @effects network */ // The outbox keeps the note.
export const send = (note: { text: string }): void => {
  enqueue({ sent: false, note });
};

/** @effects network */ // The outbox still has the message when it changes.
export const sendTwice = (): void => {
  const message = { attempt: 1 };
  enqueue(message);
  message.attempt = 2;
  enqueue(message);
};

// The callback may use the network, but not the clock.
export const timed = (sku: string): Promise<string> => withRetry(async () => `${await loadPrice(sku)} at ${Date.now()}`);

/** @effects */ // Without effects, it is `@pure`.
export const nothing = (): number => 1;

/** @effects netwrok */
export const misspelled = (): Promise<Response> => fetch("/");

/** @effects mutates(line) */ // The parameter has another name.
export const reset = (item: Line): void => {
  item.count = 0;
};

// Nothing handles it if the price cannot be loaded.
export const label = (sku: string): Promise<string> => priceLabel(loadPrice(sku));

/** @effects network */ // `try` does not wait for the promise.
export const safePrice = (sku: string): Promise<string> | string => {
  try {
    return loadPrice(sku);
  } catch {
    return "";
  }
};
