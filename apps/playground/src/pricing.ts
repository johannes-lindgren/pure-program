export interface Item {
  readonly name: string;
  readonly price: number;
}

const add = (a: number, b: number): number => a + b;

// Pure, and so is everything it calls.
export const total = (items: readonly Item[]): number =>
  items.map((item) => item.price).reduce(add, 0);

// Looks pure, but there is a side effect one call down.
export const discountedTotal = (items: readonly Item[]): number =>
  total(items) * discountFactor();

const discountFactor = (): number => {
  console.log("Calculating the discount");
  return Math.random() < 0.5 ? 0.9 : 1;
};
