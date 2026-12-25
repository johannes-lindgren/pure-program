/** Finds comments. TypeScript does not keep them, only the text around the nodes. */
import ts from "@pure-program/typescript";
import type { Comment, Range } from "./rule.js";

/** Text in which `//` is no comment. */
const TEXTS = new Set<ts.SyntaxKind>([
  ts.SyntaxKind.StringLiteral,
  ts.SyntaxKind.NoSubstitutionTemplateLiteral,
  ts.SyntaxKind.TemplateHead,
  ts.SyntaxKind.TemplateMiddle,
  ts.SyntaxKind.TemplateTail,
  ts.SyntaxKind.RegularExpressionLiteral,
  ts.SyntaxKind.JsxText,
]);

const COMMENT = /\/\/[^\r\n\u2028\u2029]*|\/\*[^]*?\*\//g;

export const commentsIn = (file: ts.SourceFile): Comment[] => {
  const { text } = file;
  if (text.search(COMMENT) < 0) return [];
  const texts: Range[] = [];
  const visit = (node: ts.Node): void => {
    // White space belongs to the text of JSX, so there are no comments before it.
    if (TEXTS.has(node.kind)) texts.push({ start: node.kind === ts.SyntaxKind.JsxText ? node.getFullStart() : node.getStart(file), end: node.end });
    else ts.forEachChild(node, visit);
  };
  visit(file);
  texts.push({ start: text.length, end: text.length });

  const found: Comment[] = [];
  let position = 0;
  for (const { start, end } of texts) {
    // An address in a comment can look like a text, but not the other way around.
    while (position < start) {
      COMMENT.lastIndex = position;
      const match = COMMENT.exec(text);
      if (!match || match.index >= start) break;
      found.push({ start: match.index, end: match.index + match[0].length, text: match[0] });
      position = match.index + match[0].length;
    }
    position = Math.max(position, end);
  }
  COMMENT.lastIndex = 0;
  return found;
};
