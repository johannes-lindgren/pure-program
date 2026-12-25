/** For a request that can fail: what is passed may use the network and throw, and nothing else. */
export const withRetry = async <T>(/** @effects network, throws */ request: () => Promise<T>, times = 3): Promise<T> => {
  for (let left = times; ; left--) {
    try {
      return await request();
    } catch (error) {
      if (left <= 1) throw error;
    }
  }
};

/** @effects network, throws */
export const loadPrice = async (sku: string): Promise<string> => {
  const response = await fetch(`/api/prices/${encodeURIComponent(sku)}`);
  if (!response.ok) throw new Error(`No price for ${sku}`);
  return response.text();
};

/**
 * Whoever calls this has to say what the text is without a price, because the promise must never be rejected.
 * @pure
 */
export const priceLabel = async (/** @pure */ price: Promise<string>): Promise<string> => `Price: ${await price}`;

/** @effects network */ // This handles the error, so it does not have `throws`.
export const labelOf = (sku: string): Promise<string> => {
  const price = loadPrice(sku);
  return priceLabel(price.catch(() => "not known"));
};

/** @effects network, throws */
export const loadPrices = (skus: readonly string[]): Promise<string[]> => Promise.all(skus.map((sku) => withRetry(() => loadPrice(sku))));
