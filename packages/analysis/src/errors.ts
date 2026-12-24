/**
 * Finds out whether an error can leave a function. An error that a promise is
 * rejected with counts too: the type of a promise does not show that either.
 */
import ts from "typescript";
import { builtinOf } from "./builtins.js";
import { calleeOf, isFunctionType, nameOf } from "./callees.js";
import type { Context } from "./context.js";
import { argumentsOf, bodyOf, isFunctionLiteral, isPropertyOrElement, isStandardLibrary, symbolOf, unwrap, type Call } from "./syntax.js";

/** What runs as a whole. An error that leaves it is not caught here. */
type Unit = ts.Node;

/** Whether an error at this place is caught before it leaves the unit. */
export const isErrorCaught = (context: Context, node: ts.Node, unit: Unit): boolean => {
  let child = node;
  while (child !== unit && child.parent) {
    const { parent } = child;
    if (ts.isTryStatement(parent) && parent.tryBlock === child && parent.catchClause) return true;
    // A part of the unit can be a callback that is written in place.
    if (ts.isFunctionLike(parent) && parent !== unit) return isErrorOfFunctionCaught(context, parent, unit);
    child = parent;
  }
  return false;
};

/** Whether the errors of a function that is written in a call are caught, for that call. */
const isErrorOfFunctionCaught = (context: Context, declaration: ts.SignatureDeclaration, unit: Unit): boolean => {
  const user = isFunctionLiteral(declaration) ? userOf(declaration) : undefined;
  if (!user || !isCall(user.parent)) return false;
  return calleeExpressionOf(user.parent) === user.child
    ? isErrorOfCalleeCaught(context, user.parent, declaration, unit)
    : isErrorOfCallbackCaught(context, user.parent, declaration, unit);
};

/** Whether what the called function throws is caught. Without a declaration, the type of the call decides. */
export const isErrorOfCalleeCaught = (context: Context, call: Call, declaration: ts.SignatureDeclaration | undefined, unit: Unit): boolean => {
  const { checker, program } = context;
  if (declaration && isGenerator(declaration)) return isReadInPlace(call) && isErrorCaught(context, call, unit);
  if (declaration && isAsync(declaration)) return isRejectionCaught(context, call, unit);
  if (!mayBePromise(checker, checker.getTypeAtLocation(call))) return isErrorCaught(context, call, unit);
  // The functions of JavaScript itself that return a promise do not throw otherwise.
  const isRejectionOnly = declaration !== undefined && isStandardLibrary(program, declaration);
  return isRejectionCaught(context, call, unit) && (isRejectionOnly || isErrorCaught(context, call, unit));
};

/** The same for a function that is passed to a call, or is inside of something that is passed. */
export const isErrorOfCallbackCaught = (context: Context, call: Call, callback: ts.SignatureDeclaration | undefined, unit: Unit): boolean => {
  const { checker, program } = context;
  if (callback && isGenerator(callback)) return false;
  const isPromise = mayBePromise(checker, checker.getTypeAtLocation(call));
  const returnsPromise = callback !== undefined && (isAsync(callback) || mayReturnPromise(checker, callback));
  const [target, ...others] = calleeOf(context, call).targets;
  const called = target?.kind === "function" && others.length === 0 ? target.declaration : undefined;
  if (called && isStandardLibrary(program, called)) {
    // An error in the function that makes a promise rejects it, but a promise that this function returns is lost.
    if (ts.isNewExpression(call) && isPromise) return !returnsPromise && isRejectionCaught(context, call, unit);
    if (isPromise) return isRejectionCaught(context, call, unit);
    if (builtinOf(context, called)?.later) return false;
    // `list.map(async () => ...)` returns a list of promises.
    if (returnsPromise) return isRejectionCaught(context, call, unit, true) && isErrorCaught(context, call, unit);
    return isErrorCaught(context, call, unit);
  }
  if (returnsPromise && !isPromise) return false;
  return isErrorCaught(context, call, unit) && (!isPromise || isRejectionCaught(context, call, unit));
};

/**
 * Whether it is handled when a promise is rejected: by `catch`, or by waiting for
 * it where errors are caught. With `isInside`, the promises are in a list.
 */
const isRejectionCaught = (context: Context, promise: ts.Expression, unit: Unit, isInside = false): boolean => {
  const { child, parent } = userOf(promise);
  if (ts.isAwaitExpression(parent)) return !isInside && isErrorCaught(context, parent, unit);
  if (ts.isArrayLiteralExpression(parent)) return !isInside && isRejectionCaught(context, parent, unit, true);
  if (ts.isSpreadElement(parent) && isInside && ts.isArrayLiteralExpression(parent.parent)) return isRejectionCaught(context, parent.parent, unit, true);
  if (ts.isConditionalExpression(parent) && parent.condition !== child) return isRejectionCaught(context, parent, unit, isInside);

  // `() => load()` is rejected if `load()` is.
  const returning = ts.isReturnStatement(parent) ? ts.findAncestor(parent, ts.isFunctionLike) : ts.isArrowFunction(parent) && parent.body === child ? parent : undefined;
  if (returning) return !isInside && returning !== unit && isErrorOfFunctionCaught(context, returning, unit);

  if (ts.isPropertyAccessExpression(parent) && ts.isCallExpression(parent.parent) && parent.parent.expression === parent && !isInside) {
    const call = parent.parent;
    const name = standardNameOf(context, call);
    const isHandler = (argument: ts.Expression | undefined): boolean => argument !== undefined && isAlwaysFunction(context.checker, argument);
    if ((name === "Promise.catch" && isHandler(call.arguments[0])) || (name === "Promise.then" && isHandler(call.arguments[1]))) return true;
    return name !== undefined && /^Promise\.(catch|finally|then)$/.test(name) && isRejectionCaught(context, call, unit);
  }
  if (ts.isCallExpression(parent) && parent.arguments[0] === child) {
    const name = standardNameOf(context, parent);
    if (name === "PromiseConstructor.allSettled") return isInside;
    if (name !== undefined && /^PromiseConstructor\.(all|any|race)$/.test(name)) return isInside && isRejectionCaught(context, parent, unit);
    if (name === "PromiseConstructor.resolve") return !isInside && isRejectionCaught(context, parent, unit);
  }
  return false;
};

const standardNameOf = (context: Context, call: Call): string | undefined => {
  const [target, ...others] = calleeOf(context, call).targets;
  const isStandard = target?.kind === "function" && others.length === 0 && isStandardLibrary(context.program, target.declaration);
  return isStandard ? nameOf(context.checker, target.declaration) : undefined;
};

/** What an expression is used in, apart from syntax that does not change its value. */
const userOf = (expression: ts.Expression): { child: ts.Node; parent: ts.Node } => {
  let child: ts.Node = expression;
  while (ts.isExpression(child.parent) && unwrap(child.parent) === unwrap(expression)) child = child.parent;
  return { child, parent: child.parent };
};

const isCall = (node: ts.Node): node is Call => ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node);

const calleeExpressionOf = (call: Call): ts.Expression => (ts.isTaggedTemplateExpression(call) ? call.tag : call.expression);

const isAsync = (declaration: ts.SignatureDeclaration): boolean => (ts.getCombinedModifierFlags(declaration) & ts.ModifierFlags.Async) !== 0;

const isGenerator = (declaration: ts.SignatureDeclaration): boolean => "asteriskToken" in declaration && declaration.asteriskToken !== undefined;

/** A generator runs where it is read. That is only clear if it happens at the call. */
const isReadInPlace = (call: Call): boolean => {
  const { child, parent } = userOf(call);
  return (ts.isForOfStatement(parent) && parent.expression === child) || ts.isSpreadElement(parent);
};

const mayReturnPromise = (checker: ts.TypeChecker, declaration: ts.SignatureDeclaration): boolean => {
  const signature = bodyOf(declaration) ? checker.getSignatureFromDeclaration(declaration) : undefined;
  return signature !== undefined && mayBePromise(checker, checker.getReturnTypeOfSignature(signature));
};

const mayBePromise = (checker: ts.TypeChecker, type: ts.Type): boolean => {
  if (type.isUnion()) return type.types.some((part) => mayBePromise(checker, part));
  if (type.flags & ts.TypeFlags.Instantiable) {
    const constraint = checker.getBaseConstraintOfType(type);
    return constraint === undefined || (constraint.flags & ts.TypeFlags.Unknown) !== 0 || mayBePromise(checker, constraint);
  }
  const then = type.flags & (ts.TypeFlags.Object | ts.TypeFlags.Intersection) ? checker.getPropertyOfType(type, "then") : undefined;
  return then !== undefined;
};

/** `promise.catch(undefined)` handles nothing. */
const isAlwaysFunction = (checker: ts.TypeChecker, argument: ts.Expression): boolean => {
  if (ts.isSpreadElement(argument)) return false;
  const type = checker.getTypeAtLocation(argument);
  return type.isUnion() ? type.types.every((part) => isFunctionType(checker, part)) : isFunctionType(checker, type);
};

/**
 * Whether code cannot run, because it has a value that cannot exist. For
 * `assertNever(shape)`, that is so if every kind of shape was handled before.
 * A cast does not prove anything, and neither does a parameter: that is up to
 * the callers.
 */
export const cannotRun = (context: Context, node: ts.CallExpression | ts.NewExpression | ts.ThrowStatement): boolean => {
  if (!ts.isThrowStatement(node)) return argumentsOf(node).some((argument) => isProvenNever(context.checker, argument));
  if (hasProof(context, node)) return true;
  // `const missing: never = shape; throw new Error();`
  const { parent } = node;
  const statements = ts.isBlock(parent) || ts.isCaseOrDefaultClause(parent) ? parent.statements : undefined;
  return statements?.slice(0, statements.indexOf(node)).some((statement) => ts.isVariableStatement(statement) && hasProof(context, statement)) ?? false;
};

const hasProof = ({ checker }: Context, statement: ts.Node): boolean => {
  const visit = (node: ts.Node): boolean => {
    if (ts.isFunctionLike(node) || ts.isTypeNode(node)) return false;
    // Only one side of these runs.
    if (ts.isConditionalExpression(node)) return visit(node.condition);
    if (ts.isBinaryExpression(node) && /^(&&|\|\||\?\?)=?$/.test(ts.tokenToString(node.operatorToken.kind) ?? "")) return visit(node.left);
    if (ts.isExpression(node) && isProvenNever(checker, node)) return true;
    return ts.forEachChild(node, visit) ?? false;
  };
  return visit(statement);
};

const isProvenNever = (checker: ts.TypeChecker, expression: ts.Expression): boolean => {
  const node = ts.isParenthesizedExpression(expression) || ts.isSatisfiesExpression(expression) ? unwrap(expression) : expression;
  if (!ts.isIdentifier(node) && !ts.isPropertyAccessExpression(node)) return false;
  if (!(checker.getTypeAtLocation(node).flags & ts.TypeFlags.Never)) return false;
  // The root was narrowed, or its type already said that it cannot exist.
  let root: ts.Expression = node;
  while (isPropertyOrElement(root)) root = root.expression;
  const declaration = ts.isIdentifier(root) ? symbolOf(checker, root)?.valueDeclaration : undefined;
  if (!declaration || !(ts.isVariableDeclaration(declaration) || ts.isParameter(declaration) || ts.isBindingElement(declaration))) return false;
  const declared = checker.getTypeOfSymbol(checker.getSymbolAtLocation(declaration.name) ?? checker.getSymbolAtLocation(root)!);
  if (!(declared.flags & ts.TypeFlags.Never)) return true;
  return ts.isVariableDeclaration(declaration) && declaration.initializer !== undefined && isProvenNever(checker, declaration.initializer);
};
