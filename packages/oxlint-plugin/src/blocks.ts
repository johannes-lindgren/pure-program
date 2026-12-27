/** Oxlint gives plugins only the scripts of a file such as `.vue`, one after the other, and not where they are. */

/** A script, and where it is in the file that it belongs to. */
export interface Block {
  /** The text of the whole file. */
  text: string;
  start: number;
  /** Whether this is the first script, which also gets what is wrong outside of all scripts. */
  isFirst: boolean;
  /** Whether a place is in any of the scripts. */
  isInScript: (place: number) => boolean;
}

interface Range {
  start: number;
  end: number;
}

const SCRIPT = /<script(?=[\s>])(?:"[^"]*"|'[^']*'|[^"'>])*>([^]*?)<\/script\s*>/gi;
/** What Astro files start with. */
const FRONT_MATTER = /^\s*---([^]*?)^---/m;

const scriptsIn = (file: string): Range[] => {
  const front = file.trimStart().startsWith("---") ? FRONT_MATTER.exec(file) : null;
  const found = [...(front ? [front] : []), ...file.matchAll(SCRIPT)];
  const ranges = found.map(({ 0: all, 1: content = "", index }) => {
    const start = index + all.indexOf(content, all.startsWith("<") ? all.length - content.length - /<\/script\s*>$/i.exec(all)![0].length : 0);
    return { start, end: start + content.length };
  });
  // Oxlint skips those without code.
  return ranges.filter(({ start, end }) => file.slice(start, end).trim() !== "");
};

/** How much of the beginning and the end two texts share. */
const inCommon = (one: string, other: string): number => {
  const most = Math.min(one.length, other.length);
  let before = 0;
  while (before < most && one[before] === other[before]) before++;
  let after = 0;
  while (after < most - before && one.at(-1 - after) === other.at(-1 - after)) after++;
  return before + after;
};

/** Finds a script in a file that is saved. If the script is not saved yet, it takes the place of the one that is most like it. */
export const blockIn = (file: string, script: string): Block | undefined => {
  const ranges = scriptsIn(file);
  const saved = ranges.find(({ start, end }) => file.slice(start, end).includes(script));
  if (saved) {
    const start = file.indexOf(script, saved.start);
    return { text: file, start, isFirst: saved === ranges[0], isInScript: (place) => ranges.some((range) => range.start <= place && place < range.end) };
  }
  const alike = ranges.map((range) => ({ range, shared: inCommon(file.slice(range.start, range.end).trim(), script.trim()) }));
  const closest = alike.toSorted((a, b) => b.shared - a.shared)[0]?.range;
  if (!closest) return undefined;
  // Oxlint leaves out the line break after the tag.
  const [lineBreak] = /^\r?\n/.exec(file.slice(closest.start)) ?? [""];
  return blockIn(file.slice(0, closest.start) + lineBreak + script + file.slice(closest.end), script);
};
