/** Functions that say what they need, for the rules about effects. */

export const each = (list: readonly string[], /** @pure */ change: (item: string) => string): string[] => list.map(change);

export const attempt = (/** @effects sideEffect, log */ run: () => unknown): unknown => run();

export const read = (/** @effects log, throws */ get: (list: string[]) => unknown, list: string[]): unknown => get(list);

export const allowLog = (/** @effects log */ run: () => unknown): unknown => run();

/** The config says that this may only get a function that reads reactive values. */
export const onIdle = (callback: () => unknown): void => {
  setTimeout(callback);
};
