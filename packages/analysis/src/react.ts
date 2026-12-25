/** The conventions of React that code follows without saying so in its types. */
import ts from "@pure-program/typescript";
import { isFunctionLiteral, unwrap } from "./syntax.js";

const WRAPPERS = new Set(["forwardRef", "memo", "observer"]);

/** The name of a function, also for `const Todo = memo(() => ...)`. */
export const nameNodeOf = (declaration: ts.SignatureDeclaration): ts.Identifier | undefined => {
  if (ts.isFunctionDeclaration(declaration)) return declaration.name;
  if (!isFunctionLiteral(declaration)) return undefined;
  let node: ts.Node = declaration;
  while (ts.isExpression(node.parent) && (unwrap(node.parent) !== node.parent || isWrapper(node.parent, node))) node = node.parent;
  const { parent } = node;
  return ts.isVariableDeclaration(parent) && ts.isIdentifier(parent.name) ? parent.name : undefined;
};

const isWrapper = (call: ts.Node, argument: ts.Node): boolean => {
  if (!ts.isCallExpression(call) || call.arguments[0] !== argument) return false;
  const callee = unwrap(call.expression);
  const name = ts.isPropertyAccessExpression(callee) ? callee.name : callee;
  return ts.isIdentifier(name) && WRAPPERS.has(name.text);
};

export const isHookName = (name: string): boolean => /^use(?:[A-Z0-9]|$)/.test(name);
