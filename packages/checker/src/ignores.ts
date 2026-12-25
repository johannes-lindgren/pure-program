/**
 * Comments that turn off rules for one place:
 *
 *     // pure-program-ignore no-assertion: the server has checked this
 *     // pure-program-ignore-file no-any, no-assertion: generated code
 *
 * They name the rules, so that an ignored error does not hide others, and one
 * that is not needed is an error too.
 */
import type ts from "@pure-program/typescript";
import type { Comment, Problem } from "./rule.js";

export const IGNORES = "ignores";

const IGNORE = /^(?:\/\/|\/\*)[\s*]*pure-program-ignore(-file)?(?![\w-])\s*([^:*\n]*)/;

interface Ignore {
  comment: Comment;
  rules: readonly string[];
  /** The lines that it is about. Undefined for the whole file. */
  line: number | undefined;
}

export const mayIgnore = (file: ts.SourceFile): boolean => file.text.includes("pure-program-ignore");

const readIgnore = (file: ts.SourceFile, comment: Comment): Ignore | undefined => {
  const [, forFile, names = ""] = IGNORE.exec(comment.text) ?? [];
  if (!IGNORE.test(comment.text)) return undefined;
  const { text } = file;
  const lineStart = text.lastIndexOf("\n", comment.start - 1) + 1;
  // In JSX, a comment is inside of braces.
  const isAlone = /^\s*\{?\s*$/.test(text.slice(lineStart, comment.start));
  const line = file.getLineAndCharacterOfPosition(isAlone ? comment.end : comment.start).line + (isAlone ? 1 : 0);
  return { comment, rules: names.split(/[\s,]+/).filter((name) => name !== ""), line: forFile ? undefined : line };
};

/** Leaves out what comments ignore, and adds what is wrong with those comments. */
export const withoutIgnored = (file: ts.SourceFile, problems: readonly Problem[], comments: readonly Comment[], known: ReadonlySet<string>, active: ReadonlySet<string>): Problem[] => {
  const used = new Set<string>();
  const ignores = comments.flatMap((comment) => readIgnore(file, comment) ?? []);
  const left = problems.filter(({ rule, start }) => {
    const { line } = file.getLineAndCharacterOfPosition(start);
    const found = ignores.filter((ignore) => ignore.rules.includes(rule) && (ignore.line === undefined || ignore.line === line));
    for (const { comment } of found) used.add(`${comment.start} ${rule}`);
    return found.length === 0;
  });
  const mistakes = ignores.flatMap(({ comment, rules }) => {
    const messages = rules.length === 0 ? ["Name the rules to ignore, such as `pure-program-ignore no-assertion: why this is safe`."] : rules.flatMap((rule) => {
      if (!known.has(rule)) return [`There is no rule \`${rule}\`. These exist: ${[...known].join(", ")}.`];
      return active.has(rule) && !used.has(`${comment.start} ${rule}`) ? [`\`${rule}\` finds nothing here, so this comment can go.`] : [];
    });
    return messages.map((message): Problem => ({ rule: IGNORES, message, fileName: file.fileName, start: comment.start, end: comment.end }));
  });
  return [...left, ...mistakes];
};
