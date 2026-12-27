export interface Line {
  readonly sku: string;
  price: number;
  count: number;
}

/** @pure */
export const subtotal = ({ price, count }: Line): number => price * count;

/** @pure */
export const total = (lines: readonly Line[]): number => lines.reduce((sum, line) => sum + subtotal(line), 0);

/** @pure */
export const formatted = (cents: number): string => `${(cents / 100).toFixed(2)} kr`;

/** @effects throws */
export const parsePrice = (text: string): number => {
  const price = Number.parseFloat(text);
  if (!Number.isFinite(price) || price < 0) throw new Error(`"${text}" is not a price`);
  return price;
};
