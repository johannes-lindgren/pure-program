import type { Rule } from "../rule.js";

const DIRECTIVE = /^[\s*/]*@ts-(ignore|expect-error|nocheck)\b/m;

/** Comments that hide errors of TypeScript. */
export const noTsComment: Rule = {
  name: "no-ts-comment",
  create: ({ file, comments, report }) => ({
    file: () => {
      if (!file.text.includes("@ts-")) return;
      for (const comment of comments()) {
        const [, name] = DIRECTIVE.exec(comment.text) ?? [];
        if (name) report(comment, `\`@ts-${name}\` hides type errors. Fix the error instead.`);
      }
    },
  }),
};
