/** Runs rules on files. Each file is walked once, for all rules together. */
import ts from "@pure-program/typescript";
import { commentsIn } from "./comments.js";
import { mayIgnore, withoutIgnored } from "./ignores.js";
import type { Purity } from "./purity.js";
import type { ActiveRule, Comment, FileContext, Problem, Range } from "./rule.js";

export interface NamedRule {
  name: string;
  create: ActiveRule;
}

/** `allRules` are the names that a comment may use. */
export const checkFile = (program: ts.Program, file: ts.SourceFile, purity: Purity, rules: readonly NamedRule[], allRules: ReadonlySet<string> = new Set(rules.map(({ name }) => name))): Problem[] => {
  const problems: Problem[] = [];
  let known: Comment[] | undefined;
  const comments = (): Comment[] => (known ??= commentsIn(file));

  const visitors = rules.map(({ name, create }) => {
    const report = (place: ts.Node | Range, message: string, reason?: string): void => {
      const { start, end } = "kind" in place ? { start: place.getStart(file), end: place.end } : place;
      const missing = reason === undefined ? undefined : purity.missingFor(reason);
      problems.push({ rule: name, message: missing?.message ?? message, fileName: file.fileName, start, end, ...(missing && { library: missing.library }) });
    };
    const context: FileContext = { program, file, purity, comments, report };
    return create(context);
  });

  const byKind = new Map<ts.SyntaxKind, ((node: ts.Node) => void)[]>();
  for (const { nodes = [] } of visitors) for (const [kind, visit] of nodes) byKind.set(kind, [...(byKind.get(kind) ?? []), visit]);
  for (const visitor of visitors) visitor.file?.();
  const visit = (node: ts.Node): void => {
    for (const run of byKind.get(node.kind) ?? []) run(node);
    ts.forEachChild(node, visit);
  };
  if (byKind.size > 0) visit(file);
  const left = mayIgnore(file) ? withoutIgnored(file, problems, comments(), allRules, new Set(rules.map(({ name }) => name))) : problems;
  return left.sort((a, b) => a.start - b.start || a.end - b.end);
};
