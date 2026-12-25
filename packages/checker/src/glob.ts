/** Patterns for files, such as `*.test.ts` in any folder. */

const PART = /\*\*\/|\*\*|\*|\?|\{[^{}]*\}|[^*?{]+|\{/g;

const toExpression = (pattern: string): string =>
  (pattern.match(PART) ?? [])
    .map((part) => {
      if (part === "**/") return "(?:[^/]+/)*";
      if (part === "**") return ".*";
      if (part === "*") return "[^/]*";
      if (part === "?") return "[^/]";
      if (part.startsWith("{") && part.length > 1) return `(?:${part.slice(1, -1).split(",").map(toExpression).join("|")})`;
      return part.replace(/[\\^$.|+()[\]{}]/g, "\\$&");
    })
    .join("");

/** Paths have forward slashes, and start in the folder of the config. A folder stands for all files in it. */
export const createMatcher = (patterns: readonly string[]): ((path: string) => boolean) => {
  const expressions = patterns.map((pattern) => new RegExp(`^${toExpression(pattern.replace(/^\.\//, "").replace(/\/$/, ""))}(?:/.*)?$`, "s"));
  return (path) => expressions.some((expression) => expression.test(path));
};
