/** The conventions of React that code follows without saying so in its types. */
import ts from "typescript";
import { isFunctionLiteral, unwrap } from "./syntax.js";

const WRAPPERS = new Set(["forwardRef", "memo", "observer"]);

/**
 * The name of a function, if it is a component. As for React itself, that is a
 * function with a capital letter that contains JSX or calls a hook.
 */
export const isComponent = (declaration: ts.SignatureDeclaration): string | undefined => {
  const name = nameNodeOf(declaration)?.text;
  return name !== undefined && /^[A-Z]/.test(name) && usesReact(declaration) ? name : undefined;
};

export const isHook = (declaration: ts.SignatureDeclaration): string | undefined => {
  const name = nameNodeOf(declaration)?.text;
  return name !== undefined && isHookName(name) ? name : undefined;
};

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

const usesReact = (declaration: ts.SignatureDeclaration): boolean => {
  const visit = (node: ts.Node): boolean | undefined => {
    if (ts.isJsxElement(node) || ts.isJsxSelfClosingElement(node) || ts.isJsxFragment(node)) return true;
    if (ts.isFunctionLike(node)) return undefined;
    if (ts.isCallExpression(node)) {
      const callee = unwrap(node.expression);
      const name = ts.isPropertyAccessExpression(callee) ? callee.name : callee;
      if (ts.isIdentifier(name) && isHookName(name.text)) return true;
    }
    return ts.forEachChild(node, visit);
  };
  return ts.forEachChild(declaration, visit) === true;
};
