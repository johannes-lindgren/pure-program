/**
 * Says of each function that an entry returns or passes on that it does not keep anything, unless the entry says that it does.
 * What a function takes has `effects` too, but only the library gives functions that can keep something. Each level of `params` goes to the other side.
 */
export const full = <T>(value: T, isInside = false, isTaken = false): T => {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return value;
  const isGivenFunction = "effects" in value && isInside && !isTaken;
  const parts = Object.entries(value).map(([key, item]) => [key, key === "params" ? fullAll(item as object, !isTaken) : key === "inside" ? fullAll(item as object, isTaken) : full(item as unknown, true, isTaken)]);
  return { ...(isGivenFunction && { keeps: [], keepsInside: [] }), ...Object.fromEntries(parts) } as T;
};

const fullAll = (items: object, isTaken: boolean): unknown =>
  Array.isArray(items) || typeof items !== "object" ? items : Object.fromEntries(Object.entries(items).map(([key, item]) => [key, full(item as unknown, true, isTaken)]));

/** The same for each function of a library. */
export const fullFunctions = <T extends object>(functions: T): T => Object.fromEntries(Object.entries(functions).map(([name, entry]) => [name, full(entry as unknown)])) as T;
