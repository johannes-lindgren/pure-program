/** Says of each function that an entry returns or passes on that it does not keep anything, unless the entry says that it does. */
export const full = <T>(value: T, isGiven = false): T => {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return value;
  const isFunction = "effects" in value;
  const parts = Object.entries(value).map(([key, item]) => [key, full(item as unknown, true)]);
  return { ...(isFunction && isGiven && { keeps: [], keepsInside: [] }), ...Object.fromEntries(parts) } as T;
};

/** The same for each function of a library. */
export const fullFunctions = <T extends object>(functions: T): T => Object.fromEntries(Object.entries(functions).map(([name, entry]) => [name, full(entry as unknown)])) as T;
