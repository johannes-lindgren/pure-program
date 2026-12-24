/** Finds functions that run without a call in the code: getters, setters and conversions such as `toString`. */
import ts from "typescript";
import { builtinIn, objectsAt } from "./builtins.js";
import { calleeOf, functionOfSymbol, isCallable, mayBeFunction, objectLiteralOf } from "./callees.js";
import type { Context } from "./context.js";
import { ANY, getterOf, hiddenNameOf, setterOf } from "./triggers.js";
import { argumentsOf, assignmentTargets, bodyOf, constantName, isEmpty, isJavaScript, isPropertyOrElement, isStandardLibrary, symbolOf, unwrap } from "./syntax.js";

export interface ImplicitCall {
  /** Undefined if it is not known which function runs. */
  declaration: ts.SignatureDeclaration | undefined;
  /** What it is called on. */
  object: ts.Expression | undefined;
}

export const implicitCallsIn = (context: Context, node: ts.Node): ImplicitCall[] => {
  if (isPropertyOrElement(node)) return accessorsOf(context, node);
  if (ts.isBindingElement(node)) return gettersIn(context, node);
  if (ts.isShorthandPropertyAssignment(node) || ts.isPropertyAssignment(node)) return [];

  if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.InstanceOfKeyword) return conversionsOf(context, node.right, ["__@hasInstance"]);
  const converted = convertedIn(node);
  if (converted) return converted.flatMap((object) => conversionsOf(context, object, ["toString", "valueOf", "__@toPrimitive"]));
  if (ts.isCallExpression(node) || ts.isNewExpression(node)) return conversionsByBuiltin(context, node);
  if (ts.isAwaitExpression(node)) return conversionsOf(context, node.expression, ["then"]);
  if (ts.isVariableDeclaration(node) && node.initializer && isUsing(node)) return conversionsOf(context, node.initializer, ["__@dispose", "__@asyncDispose"]);
  const iterated = iteratedIn(node);
  return iterated ? conversionsOf(context, iterated, ["__@iterator", "__@asyncIterator"]) : [];
};

/** Names of methods that the language calls by itself. The ones with a symbol are found by that. */
const HIDDEN_METHODS = /^(next|return|then|throw|toJSON|toLocaleString|toString|valueOf)$/;

/**
 * The functions of a new object that code can run without calling them. Code that
 * creates such an object counts as code that runs them, because after that,
 * there are too many ways to do so to find them all: `{ ...object }` reads each
 * getter, and `[object].join()` calls `toString`.
 */
export const hiddenFunctionsIn = (context: Context, node: ts.Node): HiddenFunction[] =>
  hiddenIn(context, node).filter(({ value }) => !value || ts.isFunctionLike(value) || mayBeCalled(context, value));

/** Most values that are put in an object under a computed name are not functions. JavaScript does not tell for all of them. */
const mayBeCalled = ({ checker }: Context, value: ts.Expression): boolean =>
  isJavaScript(value.getSourceFile()) ? isCallable(checker, value) : mayBeFunction(checker, value);

const hiddenIn = (context: Context, node: ts.Node): HiddenFunction[] => {
  if (ts.isObjectLiteralExpression(node)) return node.properties.flatMap((property) => hiddenFunctionOf(context, property));
  if (ts.isClassLike(node)) return node.members.filter((member) => isStatic(member)).flatMap((member) => hiddenFunctionOf(context, member));
  if (ts.isNewExpression(node)) {
    const proxied = trapsIn(context, node);
    if (proxied) return proxied;
    return context.checker
      .getPropertiesOfType(context.checker.getTypeAtLocation(node))
      .flatMap(({ declarations = [] }) => declarations)
      .filter((member) => ts.isClassElement(member) && !isStandardLibrary(context.program, member))
      .flatMap((member) => hiddenFunctionOf(context, member as ts.ClassElement));
  }
  // `box.toString = f`
  if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
    const target = unwrap(node.left);
    const name = isPropertyOrElement(target) ? (ts.isPropertyAccessExpression(target) ? target.name : target.argumentExpression) : undefined;
    return name && isHiddenName(context, name) ? [{ site: node.right, value: node.right, name: hiddenNameOf(context.checker, name) ?? ANY }] : [];
  }
  return descriptorsIn(context, node);
};

/** The functions in the handler of a proxy, which any use of the proxy can run. */
const trapsIn = (context: Context, node: ts.NewExpression): HiddenFunction[] | undefined => {
  const { checker } = context;
  const declaration = checker.getResolvedSignature(node)?.declaration;
  const places = declaration && !ts.isJSDocSignature(declaration) ? builtinIn(context, node, declaration)?.implicit?.traps : undefined;
  const [handler] = places ? objectsAt(node, places) : [];
  if (!places) return undefined;
  const object = handler && objectLiteralOf(context, handler);
  const unknown = [{ site: node.expression, value: undefined }];
  if (!object) return unknown;
  const found: HiddenFunction[] = [];
  for (const property of object.properties) {
    const value = ts.isPropertyAssignment(property) ? property.initializer : ts.isShorthandPropertyAssignment(property) ? property.name : ts.isMethodDeclaration(property) ? property : undefined;
    if (!value || !property.name) return unknown;
    // What it gives for a property can be another function than the type says.
    if (!/^(apply|construct|defineProperty|deleteProperty|has|isExtensible|ownKeys|preventExtensions|set|setPrototypeOf)$/.test(property.name.getText()) && !givesNoFunctions(checker, value)) return unknown;
    found.push({ site: property.name, value });
  }
  return found;
};

const givesNoFunctions = (checker: ts.TypeChecker, trap: ts.Node): boolean =>
  checker
    .getTypeAtLocation(trap)
    .getCallSignatures()
    .every((signature) => {
      const { Any, Unknown, Object: IsObject, NonPrimitive, Instantiable } = ts.TypeFlags;
      const isSafe = (type: ts.Type): boolean => (type.isUnionOrIntersection() ? type.types.every(isSafe) : (type.flags & (Any | Unknown | IsObject | NonPrimitive | Instantiable)) === 0);
      return isSafe(checker.getReturnTypeOfSignature(signature));
    });

export interface HiddenFunction {
  site: ts.Node;
  /** The function, or an expression that stands for it. Undefined if that is not known. */
  value: ts.SignatureDeclaration | ts.Expression | undefined;
  /** What it is called, as in `triggers.ts`. Undefined if that is not known, or if any use of the object can run it. */
  name?: string | undefined;
}

const hiddenFunctionOf = (context: Context, member: ts.ClassElement | ts.ObjectLiteralElementLike): HiddenFunction[] => {
  const site = member.name;
  if (!site) return [];
  const name = hiddenNameOf(context.checker, site) ?? (ts.isAccessor(member) ? undefined : ANY);
  const found = (value: HiddenFunction["value"]): HiddenFunction[] => [{ site, value, name: name !== undefined && ts.isAccessor(member) ? accessorName(name, ts.isSetAccessor(member)) : name }];
  if (ts.isAccessor(member)) return bodyOf(member) ? found(member) : [];
  if (!isHiddenName(context, ts.isComputedPropertyName(site) ? site.expression : site)) return [];
  if (ts.isMethodDeclaration(member)) return bodyOf(member) ? found(member) : [];
  if (ts.isPropertyAssignment(member) || ts.isPropertyDeclaration(member)) return member.initializer ? found(member.initializer) : [];
  return ts.isShorthandPropertyAssignment(member) ? found(member.name) : [];
};

const isHiddenName = ({ checker }: Context, name: ts.Node): boolean => {
  if (ts.isPrivateIdentifier(name)) return false;
  if (ts.isMemberName(name) && !isComputed(name)) return HIDDEN_METHODS.test(name.text);
  if (ts.isStringLiteralLike(name) || ts.isNumericLiteral(name)) return HIDDEN_METHODS.test(name.text);
  const constant = ts.isExpression(name) ? constantName(checker, name) : undefined;
  if (constant !== undefined) return HIDDEN_METHODS.test(constant);
  if (ts.isExpression(name) && isOtherName(checker, name)) return false;
  // A name that is not known can be one of those.
  const type = checker.getTypeAtLocation(name);
  const isKnown = (part: ts.Type): boolean =>
    part.isUnion() ? part.types.every(isKnown) : part.isStringLiteral() ? !HIDDEN_METHODS.test(part.value) : (part.flags & ts.TypeFlags.NumberLike) !== 0;
  return !isKnown(type);
};

/** The names in `HIDDEN_METHODS`. */
const HIDDEN_NAMES = /\w+/g;

/**
 * Whether a name that is put together or that comes from a list can only be
 * another one: `${name}At`, or `name` in `for (const name of ["is", "equals"])`.
 */
const isOtherName = (checker: ts.TypeChecker, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (ts.isTemplateExpression(node)) {
    const [start, end] = [node.head.text, node.templateSpans.at(-1)!.literal.text];
    const isPossible = (name: string): boolean => name.startsWith(start) && name.endsWith(end) && name.length >= start.length + end.length;
    return !(HIDDEN_METHODS.source.match(HIDDEN_NAMES) ?? []).some(isPossible);
  }
  const variable = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  const isConst = variable !== undefined && ts.isVariableDeclaration(variable) && (ts.getCombinedNodeFlags(variable) & ts.NodeFlags.Const) !== 0;
  const loop = isConst ? variable.parent.parent : undefined;
  const list = loop && ts.isForOfStatement(loop) ? unwrap(loop.expression) : undefined;
  return list !== undefined && ts.isArrayLiteralExpression(list) && list.elements.every((element) => ts.isStringLiteralLike(element) && !HIDDEN_METHODS.test(element.text));
};

const isComputed = (name: ts.Node): boolean =>
  ts.isComputedPropertyName(name.parent) || (ts.isElementAccessExpression(name.parent) && name.parent.argumentExpression === name);

const accessorName = (name: string, isSetter: boolean): string => (isSetter ? setterOf : getterOf)(name);

const isStatic = (member: ts.ClassElement): boolean =>
  ts.canHaveModifiers(member) && ts.getModifiers(member)?.some(({ kind }) => kind === ts.SyntaxKind.StaticKeyword) === true;

/** The getters and setters in `Object.defineProperty(box, "size", { get })`. */
const descriptorsIn = ({ checker }: Context, node: ts.Node): HiddenFunction[] => {
  if (!ts.isCallExpression(node) || !/\b(create|defineProperty|defineProperties)$/.test(node.expression.getText())) return [];
  const isOne = /defineProperty$/.test(node.expression.getText());
  const find = (value: ts.Expression, isNested: boolean, name: string | undefined): HiddenFunction[] => {
    const object = unwrap(value);
    if (!ts.isObjectLiteralExpression(object)) return [];
    return object.properties.flatMap((property): HiddenFunction[] => {
      const site = property.name;
      if (!site) return [];
      const isAccessor = /^["']?(get|set)["']?$/.test(site.getText());
      const accessed = name === undefined ? undefined : accessorName(name, /set/.test(site.getText()));
      if (ts.isMethodDeclaration(property)) return isAccessor ? [{ site, value: property, name: accessed }] : [];
      if (ts.isShorthandPropertyAssignment(property)) return isAccessor ? [{ site, value: property.name, name: accessed }] : [];
      if (!ts.isPropertyAssignment(property)) return [];
      if (isAccessor) return [{ site, value: property.initializer, name: accessed }];
      return isNested ? [] : find(property.initializer, true, isOne ? undefined : hiddenNameOf(checker, site));
    });
  };
  const key = isOne ? node.arguments[1] : undefined;
  const name = key && hiddenNameOf(checker, key);
  return node.arguments.slice(1).flatMap((argument) => find(argument, false, name));
};

const accessorsOf = ({ checker }: Context, node: ts.PropertyAccessExpression | ts.ElementAccessExpression): ImplicitCall[] => {
  const symbols = ts.isPropertyAccessExpression(node) ? [checker.getSymbolAtLocation(node.name)] : propertiesAt(checker, node.expression, node.argumentExpression);
  const accessors = symbols.flatMap((symbol) => symbol?.declarations?.filter(ts.isAccessor) ?? []);
  if (accessors.length === 0) return [];
  let access: ts.Expression = node;
  while (ts.isExpression(access.parent) && unwrap(access.parent) === node) access = access.parent;
  const { parent } = access;
  const isTarget = assignmentTargets(parent).some((target) => unwrap(target) === node);
  const isReplaced = isTarget && ts.isBinaryExpression(parent) && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken;
  return accessors
    .filter((accessor) => bodyOf(accessor) && (ts.isSetAccessor(accessor) ? isTarget : !isReplaced))
    .map((declaration) => ({ declaration, object: node.expression }));
};

/** The properties that `object[key]` can be. Without a clear key, that is any of them. */
const propertiesAt = (checker: ts.TypeChecker, object: ts.Node, key: ts.Expression): readonly (ts.Symbol | undefined)[] => {
  const type = checker.getNonNullableType(checker.getTypeAtLocation(object));
  const name = constantName(checker, key);
  return name === undefined ? checker.getPropertiesOfType(type) : [checker.getPropertyOfType(type, name)];
};

/** The getters that `const { size } = box` reads. */
const gettersIn = ({ checker }: Context, node: ts.BindingElement): ImplicitCall[] => {
  if (!ts.isObjectBindingPattern(node.parent)) return [];
  const type = checker.getTypeAtLocation(node.parent);
  const name = node.propertyName ?? node.name;
  const properties = node.dotDotDotToken
    ? checker.getPropertiesOfType(type)
    : ts.isIdentifier(name) || ts.isStringLiteralLike(name)
      ? [checker.getPropertyOfType(type, name.text)]
      : ts.isComputedPropertyName(name)
        ? propertiesAt(checker, node.parent, name.expression)
        : [];
  return properties
    .flatMap((property) => property?.declarations ?? [])
    .filter((declaration): declaration is ts.GetAccessorDeclaration => ts.isGetAccessor(declaration) && bodyOf(declaration) !== undefined)
    .map((declaration) => ({ declaration, object: undefined }));
};

const isUsing = ({ parent }: ts.VariableDeclaration): boolean =>
  ts.isVariableDeclarationList(parent) && [ts.NodeFlags.Using, ts.NodeFlags.AwaitUsing].includes(parent.flags & ts.NodeFlags.BlockScoped);

/** `===` compares without a conversion. */
const ARITHMETIC = /^(([-+*/%&|^]|\*\*|<<|>>>?)=?|[<>]=?|[=!]=)$/;

/** The operands that become text or a number. */
const convertedIn = (node: ts.Node): readonly ts.Expression[] | undefined => {
  if (ts.isTemplateExpression(node) && !ts.isTaggedTemplateExpression(node.parent)) return node.templateSpans.map(({ expression }) => expression);
  // The same goes for `box == null`.
  if (ts.isBinaryExpression(node) && /^[=!]=$/.test(node.operatorToken.getText()) && [node.left, node.right].some(isEmpty)) return undefined;
  if (ts.isBinaryExpression(node)) return ARITHMETIC.test(ts.tokenToString(node.operatorToken.kind) ?? "") ? [node.left, node.right] : undefined;
  if (ts.isPrefixUnaryExpression(node)) return node.operator === ts.SyntaxKind.ExclamationToken ? undefined : [node.operand];
  if (ts.isElementAccessExpression(node)) return [node.argumentExpression];
  return undefined;
};

const CONVERSIONS = {
  convert: ["toString", "valueOf", "__@toPrimitive"],
  iterate: ["__@iterator", "__@asyncIterator"],
  then: ["then"],
  toJSON: ["toJSON"],
  asSet: ["has", "keys"],
} as const;

/** What `String(box)` or `new Set(box)` calls. */
const conversionsByBuiltin = (context: Context, call: ts.CallExpression | ts.NewExpression): ImplicitCall[] => {
  const [target] = calleeOf(context, call).targets;
  const builtin = target?.kind === "function" && !bodyOf(target.declaration) ? builtinIn(context, call, target.declaration) : undefined;
  const { implicit = {}, rest } = builtin ?? {};
  return Object.entries(CONVERSIONS).flatMap(([kind, names]) => {
    // `set.union(other)` calls methods of `other`, which can be any object that has these.
    const places = kind === "asSet" ? (/^(Readonly)?Set\./.test(builtin?.name ?? "") ? implicit.getters : undefined) : implicit[kind as "convert"];
    if (!places) return [];
    const others = rest !== undefined && places.includes(rest) ? argumentsOf(call).slice(rest + 1) : [];
    return [...objectsAt(call, places), ...others].flatMap((object) => (object && !ts.isSpreadElement(object) ? conversionsOf(context, object, names) : []));
  });
};

const iteratedIn = (node: ts.Node): ts.Expression | undefined => {
  if (ts.isForOfStatement(node) || ts.isSpreadElement(node)) return node.expression;
  if (ts.isYieldExpression(node) && node.asteriskToken) return node.expression;
  if (ts.isVariableDeclaration(node) && ts.isArrayBindingPattern(node.name)) return node.initializer;
  return undefined;
};

const conversionsOf = ({ checker, program }: Context, expression: ts.Expression, names: readonly string[]): ImplicitCall[] => {
  // `box as unknown` is still a box.
  const object = unwrap(expression);
  const find = (type: ts.Type): ImplicitCall[] => {
    if (type.isUnionOrIntersection()) return type.types.flatMap(find);
    if (!(type.flags & ts.TypeFlags.Object)) return [];
    return checker.getPropertiesOfType(type).flatMap((property) => {
      // Names from `Symbol` have a number at the end.
      const isMeant = names.some((name) => (name.startsWith("__@") ? String(property.escapedName).startsWith(`${name}@`) : property.name === name));
      const declared = isMeant ? property.valueDeclaration : undefined;
      if (!declared || isStandardLibrary(program, declared)) return [];
      const value = ts.isPropertyAssignment(declared) ? unwrap(declared.initializer) : undefined;
      return [{ declaration: value && ts.isFunctionLike(value) ? value : functionOfSymbol(checker, property), object }];
    });
  };
  return find(checker.getTypeAtLocation(object));
};
