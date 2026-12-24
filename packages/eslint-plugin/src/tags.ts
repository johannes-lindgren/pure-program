/** Recognizes tags such as `@pure`, also if they are misspelled. */
import { TAGS, type Tag } from "@pure-program/eslint-utils";

/** Tags of other tools that look like ours. */
const OTHERS = new Set(["pre"]);

/** The tag that was meant. Undefined if this is about something else, such as `@param`. */
export const similarTag = (name: string): Tag | undefined => {
  if (OTHERS.has(name)) return undefined;
  const simple = name.toLowerCase().replace(/[-_]/g, "");
  return TAGS.find((tag) => tag === name) ?? TAGS.find((tag) => distance(simple, tag.toLowerCase()) <= Math.floor(tag.length / 3));
};

/** How many letters to add, remove, change or swap to get from one word to the other. */
const distance = (a: string, b: string): number => {
  const rows: number[][] = [Array.from({ length: b.length + 1 }, (_, index) => index)];
  for (let i = 1; i <= a.length; i++) {
    const row = [i];
    for (let j = 1; j <= b.length; j++) {
      const isSwapped = i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1];
      row.push(Math.min(rows[i - 1]![j]! + 1, row[j - 1]! + 1, rows[i - 1]![j - 1]! + (a[i - 1] === b[j - 1] ? 0 : 1), isSwapped ? rows[i - 2]![j - 2]! + 1 : Infinity));
    }
    rows.push(row);
  }
  return rows[a.length]![b.length]!;
};
