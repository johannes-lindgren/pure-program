/**
 * Corrects what the syntax tree of TypeScript 7.1 says about some nodes. If the type of a function is in a
 * comment, as in `/** @type {() => void} *\/ () => { … }`, the syntax tree gives
 * that type or the arrow as the body of the function. Without this, the code in
 * such functions would not be looked at. It also has the `?` and `!` after the name of
 * a property under another name than version 6.
 */
import * as ast from "typescript7/ast";

const isTypeInComment = (node: ast.Node): boolean => ast.isFunctionTypeNode(node) && (node.flags & ast.NodeFlags.Reparsed) !== 0;

const childrenOf = (node: ast.Node): ast.Node[] => {
  const found: ast.Node[] = [];
  node.forEachChild((child) => void found.push(child));
  return found;
};

const isPossiblyWrong = (node: ast.Node): boolean => ast.isFunctionDeclaration(node) || ast.isFunctionExpression(node) || ast.isArrowFunction(node);

const HAS_POSTFIX: ReadonlySet<ast.SyntaxKind> = new Set([ast.SyntaxKind.MethodDeclaration, ast.SyntaxKind.MethodSignature, ast.SyntaxKind.PropertyDeclaration, ast.SyntaxKind.PropertySignature]);
const postfixOf = (node: ast.Node, kind: ast.SyntaxKind): ast.Node | undefined => {
  const token = HAS_POSTFIX.has(node.kind) ? (node as { postfixToken?: ast.Node }).postfixToken : undefined;
  return token?.kind === kind ? token : undefined;
};

type Correct = (node: ast.Node, found: ast.Node | undefined) => ast.Node | undefined;
const correct: Record<"body" | "equalsGreaterThanToken" | "exclamationToken" | "questionToken", Correct> = {
  body: (node, found) => {
    if (!found || !isPossiblyWrong(node)) return found;
    if (!isTypeInComment(found) && found.kind !== ast.SyntaxKind.EqualsGreaterThanToken) return found;
    const last = childrenOf(node).at(-1);
    // The body is always the last. An overload has none.
    return last && !isTypeInComment(last) ? last : undefined;
  },
  equalsGreaterThanToken: (node, found) =>
    found && isTypeInComment(found) ? childrenOf(node).find(({ kind }) => kind === ast.SyntaxKind.EqualsGreaterThanToken) : found,
  questionToken: (node, found) => found ?? postfixOf(node, ast.SyntaxKind.QuestionToken),
  exclamationToken: (node, found) => found ?? postfixOf(node, ast.SyntaxKind.ExclamationToken),
};

const corrected = new WeakSet<object>();

/** All nodes share the class in which this is corrected, so the first file is enough. */
export const correctNodes = <File extends ast.SourceFile | undefined>(file: File): File => {
  if (!file) return file;
  let prototype: object | null = Object.getPrototypeOf(file.endOfFileToken) as object;
  while (prototype && !Object.hasOwn(prototype, "body")) prototype = Object.getPrototypeOf(prototype) as object | null;
  if (!prototype) throw new Error("This version of TypeScript has another syntax tree than expected");
  if (corrected.has(prototype)) return file;
  corrected.add(prototype);
  for (const [name, correctOne] of Object.entries(correct)) {
    const { get } = Object.getOwnPropertyDescriptor(prototype, name)!;
    Object.defineProperty(prototype, name, {
      configurable: true,
      get(this: ast.Node) {
        return correctOne(this, get!.call(this) as ast.Node | undefined);
      },
    });
  }
  return file;
};
