/** Finds out what code reads that can change over time. */
import ts from "typescript";
import { builtinIn, isAt } from "./builtins.js";
import { calleeOf, changedIn, changedLater, changes, ownFiles } from "./callees.js";
import type { Context } from "./context.js";
import { importedIn, isPrimitive, referencesTo, type Run } from "./ownership.js";
import { argumentsOf, assignmentTargets, bodyOf, isFromBrowser, isPropertyOrElement, isWithin, symbolOf, unwrap } from "./syntax.js";
import { isListed } from "./trust.js";

/**
 * Whether changes of this value are tracked. This goes by its type. Vue has no
 * type for the result of `reactive`, but the plain object type that it gives is
 * declared in Vue. If a variable was given another type, its value decides.
 */
export const isReactive = (context: Context, expression: ts.Expression): boolean => {
  const { checker } = context;
  const types = context.settings.reactive?.types;
  if (!types) return false;

  const isReactiveType = (type: ts.Type): boolean =>
    [type.aliasSymbol, type.symbol].some((symbol) => symbol && isListed(checker, symbol, types)) ||
    (type.isUnionOrIntersection() && type.types.some(isReactiveType));
  if (isReactiveType(checker.getTypeAtLocation(expression))) return true;

  const node = unwrap(expression);
  const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (!declaration || !ts.isVariableDeclaration(declaration) || !declaration.initializer) return false;
  const value = unwrap(declaration.initializer);
  return ts.isCallExpression(value) && context.refersTo(value.expression, types);
};

/**
 * Whether this reads something from outside the run that can change over time, so
 * that reading it again can give something else.
 */
export const readsMutable = (context: Context, node: ts.Identifier, run: Run): boolean => {
  const { checker } = context;
  if (isGlobalObject(node)) return isBrowserState(context, node);
  const declaration = symbolOf(checker, node)?.valueDeclaration;
  if (!declaration || isAssigned(node) || isWithin(declaration, run)) return false;
  // `Counter.count` reads something that can change, but `new Counter()` does not have to.
  if (ts.isClassLike(declaration) || ts.isFunctionDeclaration(declaration)) {
    return isPropertyOrElement(node.parent) && node.parent.expression === node && !isCalled(node.parent) && !isReadonly(checker, node.parent) && isChangedOutside(context, declaration);
  }
  if (!isVariable(declaration)) return false;
  if (isBrowserVariable(context, node)) return isBrowserState(context, node);
  return !isReactive(context, node) && (isLetOfLibrary(declaration) || isChangedOutside(context, declaration));
};

/** Whether a property always has the same value: `static readonly limit = 9`. */
const isReadonly = (checker: ts.TypeChecker, node: ts.PropertyAccessExpression | ts.ElementAccessExpression): boolean => {
  const property = ts.isPropertyAccessExpression(node) ? checker.getSymbolAtLocation(node.name)?.valueDeclaration : undefined;
  return property !== undefined && (ts.getCombinedModifierFlags(property) & ts.ModifierFlags.Readonly) !== 0 && isPrimitive(checker, node);
};

/** For a variable that a package exports, only its declaration tells that it can change. */
const isLetOfLibrary = (declaration: ts.Declaration): boolean =>
  declaration.getSourceFile().isDeclarationFile && ts.isVariableDeclaration(declaration) && (ts.getCombinedNodeFlags(declaration) & ts.NodeFlags.Let) !== 0;

interface OtherFiles {
  /** The variables that they assign to, or to something in them. */
  changed: ReadonlySet<ts.Node>;
  /** Where they use a variable. */
  references: ReadonlyMap<ts.Declaration, readonly ts.Identifier[]>;
}

const others = new WeakMap<ts.Program, OtherFiles>();
const changed = new WeakMap<ts.Declaration, boolean>();

/** What files do with the variables of other files. */
const usesInOtherFiles = (context: Context): OtherFiles => {
  const { program } = context;
  let known = others.get(program);
  if (!known) {
    const changed = new Set<ts.Node>();
    const references = new Map<ts.Declaration, ts.Identifier[]>();
    for (const file of ownFiles(program)) {
      for (const declaration of changedIn(context, file)) if (declaration.getSourceFile() !== file) changed.add(declaration);
      for (const [declaration, nodes] of importedIn(context, file)) references.set(declaration, [...(references.get(declaration) ?? []), ...nodes]);
    }
    known = { changed, references };
    others.set(program, known);
  }
  return known;
};

/** Whether code that runs later than the declaration changes a variable, or the object in it. */
const isChangedOutside = (context: Context, declaration: ts.Declaration): boolean => {
  let result = changed.get(declaration);
  if (result === undefined) {
    // The answer can lead to itself, through a function that uses this variable. Then the rest of its uses decide.
    changed.set(declaration, false);
    result = findChange(context, declaration);
    changed.set(declaration, result);
  }
  return result;
};

const findChange = (context: Context, declaration: ts.Declaration): boolean => {
  if (changedLater(context, declaration.getSourceFile()).has(declaration)) return true;
  const { changed, references } = usesInOtherFiles(context);
  if (changed.has(declaration)) return true;
  const container = ts.findAncestor(declaration, ts.isFunctionLike);
  // Code next to the declaration is a part of setting it up.
  const later = referencesTo(context, declaration).filter((reference) => ts.findAncestor(reference, ts.isFunctionLike) !== container);
  return [...later, ...(references.get(declaration) ?? [])].some((reference) => isChangedByCall(context, reference));
};

/** Whether the object in a variable is changed by the function that it is passed to, or by the method that is called on it. */
const isChangedByCall = (context: Context, reference: ts.Identifier): boolean => {
  // `counter.count`, for `import * as counter`.
  const start: ts.Expression = ts.isPropertyAccessExpression(reference.parent) && reference.parent.name === reference ? reference.parent : reference;
  let node = start;
  while (ts.isExpression(node.parent) && (unwrap(node.parent) === unwrap(node) || (isPropertyOrElement(node.parent) && node.parent.expression === node))) node = node.parent;
  const { parent } = node;
  if (!ts.isCallExpression(parent) && !ts.isNewExpression(parent)) return false;
  const isReceiver = parent.expression === node;
  if (isReceiver && (node === start || ts.isNewExpression(parent))) return false;
  const index = argumentsOf(parent).indexOf(node);
  return calleeOf(context, parent).targets.some((target) => {
    if (target.kind === "trusted") return target.changes?.includes(isReceiver ? "this" : index) ?? false;
    if (target.kind !== "function") return false;
    const { declaration } = target;
    if (!bodyOf(declaration)) {
      const builtin = builtinIn(context, parent, declaration);
      return builtin?.mutates !== undefined && (isReceiver ? builtin.mutates.includes("this") : isAt(builtin, index, builtin.mutates));
    }
    const other = context.contextOf(declaration.getSourceFile());
    if (isReceiver) return changes(other, declaration, declaration);
    const parameter = declaration.parameters[index];
    return parameter !== undefined && changes(other, declaration, parameter);
  });
};

const isCalled = (node: ts.Node): boolean => ts.isCallExpression(node.parent) && node.parent.expression === node;

/** `globalThis` is not declared anywhere, but does have what others add to it. */
const isGlobalObject = (node: ts.Identifier): boolean => node.text === "globalThis" && accessOf(node) !== node;

/** The whole of `a.b.c`, for `a`. */
export const accessOf = (node: ts.Expression): ts.Expression =>
  (isPropertyOrElement(node.parent) && node.parent.expression === node) || (ts.isExpression(node.parent) && unwrap(node.parent) === unwrap(node))
    ? accessOf(node.parent)
    : node;

/** Whether this is changed here. That says enough, so `count++` does not count as reading. */
const isAssigned = (node: ts.Expression): boolean => {
  const access = accessOf(node);
  return assignmentTargets(access.parent).includes(access);
};

/** Whether this reads a property of an object that can change at any time, such as a ref of React. */
export const readsMutableObject = ({ checker, settings }: Context, node: ts.PropertyAccessExpression): boolean => {
  if (!settings.mutable || isAssigned(node)) return false;
  const isMutableType = (type: ts.Type): boolean =>
    type.isUnion() ? type.types.some(isMutableType) : type.symbol !== undefined && isListed(checker, type.symbol, settings.mutable ?? {});
  return isMutableType(checker.getTypeAtLocation(node.expression));
};

/** Whether this reads something like `window.innerWidth`. Classes such as `Node` do not change. */
const isBrowserState = (context: Context, node: ts.Identifier): boolean => {
  if (/^[A-Z]/.test(node.text) || ts.isTypeOfExpression(node.parent) || isAssigned(node)) return false;
  const access = accessOf(node);
  // A call has its own effects.
  if (isCalled(access) || ts.isTypeOfExpression(access.parent)) return false;
  // `document.body` stays the same object.
  const isDestructured = ts.isVariableDeclaration(access.parent) && ts.isObjectBindingPattern(access.parent.name);
  return isDestructured || !(context.checker.getTypeAtLocation(access).flags & ts.TypeFlags.Object);
};

export const isBrowserVariable = ({ program, checker }: Context, node: ts.Identifier): boolean => {
  const declaration = symbolOf(checker, node)?.valueDeclaration;
  return declaration !== undefined && ts.isVariableDeclaration(declaration) && isFromBrowser(program, declaration);
};

const isVariable = (node: ts.Node): boolean =>
  ts.isVariableDeclaration(node) || ts.isParameter(node) || ts.isBindingElement(node) || ts.isExportAssignment(node);
