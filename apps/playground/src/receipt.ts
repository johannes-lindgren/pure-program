import { total, type Item } from "./pricing.js";

let printed = 0;

// Reported by example/pure-by-name: a function called `format...` should not count.
const formatHeader = (): string => `Receipt ${++printed}`;

export const receipt = (items: readonly Item[]): string => {
  // Reported by example/no-unused-pure-call: the result is not used.
  total(items);

  // Reported by example/pure-array-callbacks: `map` should not log.
  const lines = items.map((item) => {
    console.log("Adding", item.name);
    return `${item.name}: ${item.price}`;
  });
  return [formatHeader(), ...lines].join("\n");
};
