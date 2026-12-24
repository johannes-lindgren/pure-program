// Fine: this only defines things. The app decides when a visit starts.

export const UNITS = new Map([
  ["s", 1000],
  ["min", 60_000],
]);

export const startVisit = (): (() => number) => {
  const startedAt = Date.now();
  return () => Date.now() - startedAt;
};
