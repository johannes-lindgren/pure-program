/** Names of functions that JavaScript calls by itself, such as `toString`, and of getters and setters. */
import ts from "@pure-program/typescript";
import { constantName } from "./syntax.js";

/** Stands for all hidden functions, where it is not known what runs. */
export const ANY = "*";

/** What a getter and a setter are called, to tell them from a method. Reading a method does not run it, and a call is checked where it is. */
export const getterOf = (name: string): string => `get ${name}`;
export const setterOf = (name: string): string => `set ${name}`;

/** The name of a property. For `[Symbol.iterator]`, that is `@iterator`. Undefined if it is not known. */
export const hiddenNameOf = (checker: ts.TypeChecker, name: ts.Node): string | undefined => {
  const node = ts.isComputedPropertyName(name) ? name.expression : name;
  if (ts.isPrivateIdentifier(node)) return undefined;
  const isKey = ts.isComputedPropertyName(name) || (ts.isElementAccessExpression(node.parent) && node.parent.argumentExpression === node) || ts.isCallExpression(node.parent);
  if (ts.isIdentifier(node) && !isKey) return node.text;
  if (!ts.isExpression(node)) return undefined;
  const constant = constantName(checker, node);
  if (constant !== undefined) return constant;
  return symbolNameOf(checker, node);
};

export const symbolNameOf = (checker: ts.TypeChecker, node: ts.Expression): string | undefined => {
  const type = checker.getTypeAtLocation(node);
  return type.flags & ts.TypeFlags.UniqueESSymbol ? /^__@(\w+)@/.exec(String((type as ts.UniqueESSymbolType).escapedName))?.[1]?.replace(/^/, "@") : undefined;
};
