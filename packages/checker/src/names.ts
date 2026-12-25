/** The name that a function goes by, also for `const Todo = memo(() => ...)`. */
import ts from "@pure-program/typescript";

export type FunctionWithName = ts.FunctionDeclaration | ts.FunctionExpression | ts.ArrowFunction | ts.MethodDeclaration | ts.AccessorDeclaration | ts.ConstructorDeclaration;

export const isFunctionNode = (node: ts.Node): node is FunctionWithName =>
  ts.isFunctionDeclaration(node) || ts.isFunctionExpression(node) || ts.isArrowFunction(node) || ts.isMethodDeclaration(node) || ts.isAccessor(node) || ts.isConstructorDeclaration(node);

const isAround = (node: ts.Node): boolean => ts.isParenthesizedExpression(node) || ts.isAsExpression(node) || ts.isNonNullExpression(node) || ts.isSatisfiesExpression(node);

export const nameOf = (node: ts.Node): ts.Node | undefined => {
  if (isFunctionNode(node) && node.name) return node.name;
  const { parent } = node;
  if (ts.isVariableDeclaration(parent)) return parent.initializer === node && ts.isIdentifier(parent.name) ? parent.name : undefined;
  if (ts.isPropertyAssignment(parent) || ts.isPropertyDeclaration(parent)) return parent.initializer === node ? parent.name : undefined;
  // The callback in `const total = list.reduce(...)` is not called `total`, but nothing else has that name either.
  if (ts.isCallExpression(parent)) return parent.arguments[0] === node ? nameOf(parent) : undefined;
  return isAround(parent) ? nameOf(parent) : undefined;
};
