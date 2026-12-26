/** Patterns for files, such as `*.test.ts` in any folder. They mean the same as in `crates/checker/src/glob.rs`. */
const PARTS = /\*\*\/|\*\*|\*|\?|\{[^{}]*\}|[^]/gu;

const toExpression = (pattern: string): string =>
  (pattern.match(PARTS) ?? [])
    .map((part) => {
      if (part === "**/") return "(?:[^/]+/)*";
      if (part === "**") return ".*";
      if (part === "*") return "[^/]*";
      if (part === "?") return "[^/]";
      if (part.length > 1 && part.startsWith("{")) return `(?:${part.slice(1, -1).split(",").map(toExpression).join("|")})`;
      return part.replace(/[\\^$.|?*+()[\]{}/]/, "\\$&");
    })
    .join("");

/** The path has forward slashes. A folder stands for all files in it. */
export const isFileIn = (pattern: string, path: string): boolean => new RegExp(`^${toExpression(pattern.replace(/^\.\//, "").replace(/\/$/, ""))}(?:/.*)?$`, "su").test(path);
