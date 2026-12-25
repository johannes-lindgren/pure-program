/** Keeps code that is too hard to follow from holding up the linter. */
import type ts from "@pure-program/typescript";

const DEFAULT_LIMIT = 10_000;

/** Milliseconds that were spent on each file that is linted, including what it imports and calls. */
const spent = new WeakMap<ts.SourceFile, number>();

let deadline = Infinity;

/** Runs the analysis for a file, for as long as the limit allows for all of these together. */
export const withTimeLimit = <T>(file: ts.SourceFile, limit: number = DEFAULT_LIMIT, run: () => T): T => {
  if (deadline !== Infinity) return run();
  const start = performance.now();
  const before = spent.get(file) ?? 0;
  deadline = start + limit - before;
  try {
    return run();
  } finally {
    deadline = Infinity;
    spent.set(file, before + performance.now() - start);
  }
};

/** From then on, whatever is not known yet counts as unknown. */
export const isOutOfTime = (): boolean => performance.now() > deadline;
