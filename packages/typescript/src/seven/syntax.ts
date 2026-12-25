/** Helpers for syntax that TypeScript 6 has and version 7 has not, or under another name. */
import type ts from "typescript";
import * as ast from "typescript7/ast";
import { correctNodes } from "./corrections.js";
import { session } from "./session.js";
import { withShortNumbers } from "./short-numbers.js";

/** Types in comments of JavaScript are a part of the syntax in version 7, as if they were code. */
const isFromComment = (node: ast.Node): boolean => (node.flags & ast.NodeFlags.Reparsed) !== 0;

export const forEachChild = <T>(node: ast.Node, visit: (node: ast.Node) => T | undefined, visitList?: (nodes: ast.NodeArray<ast.Node>) => T | undefined): T | undefined =>
  node.forEachChild<T | undefined>((child) => (isFromComment(child) ? undefined : visit(child)), visitList);

/** Version 6 also takes no node at all for these four. */
export const isAccessor = (node: ast.Node | undefined): boolean => node !== undefined && (ast.isGetAccessorDeclaration(node) || ast.isSetAccessorDeclaration(node));
export const isBindingPattern = (node: ast.Node | undefined): boolean => node !== undefined && ast.isBindingPattern(node);
export const isFunctionLikeDeclaration = (node: ast.Node | undefined): boolean => node !== undefined && ast.isFunctionLikeDeclaration(node);
export const isClassLike = (node: ast.Node | undefined): boolean => node !== undefined && (ast.isClassDeclaration(node) || ast.isClassExpression(node));
/** `[, name]` starts with an element without a name, which version 6 gives as an omitted expression. */
const isHole = (node: ast.Node): boolean => ast.isBindingElement(node) && (node as { name?: ast.Node }).name === undefined;
export const isBindingElement = (node: ast.Node): boolean => ast.isBindingElement(node) && !isHole(node);
export const isOmittedExpression = (node: ast.Node): boolean => ast.isOmittedExpression(node) || isHole(node);
export const isStringLiteralLike = (node: ast.Node): boolean => ast.isStringLiteral(node) || ast.isNoSubstitutionTemplateLiteral(node);

export const getModifiers = (node: ast.Node): readonly ast.Node[] | undefined => node.getModifiers();
export const getDecorators = (node: ast.Node): readonly ast.Decorator[] | undefined => {
  const found = (node as { modifiers?: readonly ast.Node[] }).modifiers?.filter(ast.isDecorator);
  return found?.length ? found : undefined;
};

/** The type in a comment, such as `@type {string}`. */
export const getJSDocType = (node: ast.Node): ast.Node | undefined => {
  if (ast.isParameterDeclaration(node)) {
    for (const { typeExpression } of ast.getJSDocParameterTags(node)) if (typeExpression) return (typeExpression as { type?: ast.Node }).type ?? typeExpression;
  }
  for (const tag of ast.getJSDocTags(node)) if (ast.isJSDocTypeTag(tag)) return (tag.typeExpression as { type?: ast.Node }).type;
  return undefined;
};

export const walkUpBindingElementsAndPatterns = (binding: ast.Node): ast.Node => {
  let node = binding.parent;
  while (ast.isBindingElement(node.parent)) node = node.parent.parent;
  return node.parent;
};

/** Reads code that is not part of a program. */
export const createSourceFile = (fileName: string, text: string, _options?: unknown, _setParents?: boolean, scriptKind?: ts.ScriptKind): ast.SourceFile => {
  const retained = session().createSourceFile(fileName, withShortNumbers(text), scriptKind === undefined ? {} : { scriptKind: scriptKind as number });
  const file = correctNodes(retained.sourceFile);
  // All of it is here now.
  retained.dispose();
  // The same text gives the same file again.
  Object.defineProperty(file, "parseDiagnostics", { get: () => mistakesIn(text, scriptKind), configurable: true });
  return file;
};

/** Only a program tells what is wrong with the syntax. */
const mistakesIn = (text: string, scriptKind?: ts.ScriptKind): ts.Diagnostic[] => {
  const fileName = `/mistakes${scriptKind === (ast.ScriptKind.TSX as number) ? ".tsx" : ".ts"}`;
  const program = session().createSnapshot({
    fileSystem: { kind: "full", files: { [fileName]: text } },
    createPrograms: [{ rootFiles: [fileName], compilerOptions: { noLib: true, types: [], noResolve: true, target: ast.ScriptTarget.ESNext } }],
  });
  try {
    const found = program.operation.createdPrograms[0]!.getSyntacticDiagnostics(fileName);
    return found.map(({ pos, end, text, code }) => ({ start: pos, length: end - pos, messageText: text, code, category: 1, file: undefined }));
  } finally {
    program.dispose();
  }
};

/** Version 7 takes no version of the language, and does not tell what is wrong with a token. */
export const createScanner = (
  _version: unknown,
  skipTrivia: boolean,
  variant: ts.LanguageVariant | undefined,
  text: string,
  onError?: (message: { message: string }, length: number, argument?: string) => void,
  start?: number,
): ast.Scanner => {
  const scanner = ast.createScanner(skipTrivia, variant as number | undefined, text, start);
  const scan = scanner.scan.bind(scanner);
  scanner.scan = () => {
    const kind = scan();
    const mistake = scanner.isUnterminated() ? (kind === ast.SyntaxKind.EndOfFile ? "'*/' expected." : "Unterminated string literal.") : /^0\d/.test(scanner.getTokenText()) ? "Octal literals are not allowed." : undefined;
    if (mistake !== undefined) onError?.({ message: mistake }, 0);
    return kind;
  };
  return scanner;
};

/** Positions in code that was read apart are the same as in the program. */
export const indexOf = (node: ast.Node): number => (node as unknown as { index: number }).index;
