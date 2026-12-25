/**
 * Finds which hidden functions a piece of code could run, by their names. That is
 * for the import of a library: a `toString` that is only defined there does
 * nothing as long as no code turns an object into text.
 */
import ts from "@pure-program/typescript";
import { objectsAt } from "./builtins.js";
import type { Builtin } from "./catalog.js";
import type { Context } from "./context.js";
import { isOutdated } from "./checker.js";
import { directCallee } from "./callees.js";
import { isDeferred, isPrimitive } from "./ownership.js";
import { accessedName, assignmentTargets, bodyOf, constantName, isEmpty, isPropertyOrElement, isStandardLibrary, unwrap, argumentsOf, type Call, numberSet, returnedBy } from "./syntax.js";

/** Stands for all hidden functions, where it is not known what runs. */
export const ANY = "*";

/** What a getter and a setter are called, to tell them from a method. Reading a method does not run it, and a call is checked where it is. */
export const getterOf = (name: string): string => `get ${name}`;
export const setterOf = (name: string): string => `set ${name}`;

const ANY_GETTER = getterOf(ANY);
const ANY_ACCESSOR = [ANY_GETTER, setterOf(ANY)];

const words = (text: string): readonly string[] => text.split(" ");

/** Without a `toString` of its own, the tag of an object is read. */
const CONVERT = [...words("toString valueOf @toPrimitive"), getterOf("@toStringTag")];
/** Of each step, `value` and `done` are read. */
const ITERATE = [...words("@iterator @asyncIterator next return throw"), getterOf("value"), getterOf("done")];
const AWAIT = ["then"];

/** Whether something can run a hidden function. */
export const isTriggered = (name: string, triggers: ReadonlySet<string>): boolean => {
  // A method of which the name is not known can be `toString`.
  if (name === ANY) return [...triggers].some((trigger) => !/^[gs]et /.test(trigger));
  const [, kind, property] = /^(get|set) (.*)$/s.exec(name) ?? [];
  // What calls `box.toString()` also reads it.
  return triggers.has(ANY) || triggers.has(name) || (kind !== undefined && triggers.has(`${kind} ${ANY}`)) || (kind === "get" && triggers.has(property!));
};

/** By the kind that the catalog of built-ins gives them. */
const BY_KIND: Record<string, readonly string[]> = {
  convert: [...CONVERT, "toLocaleString"],
  iterate: ITERATE,
  then: AWAIT,
  toJSON: ["toJSON", "toString", "valueOf", "@toPrimitive"],
  symbols: ["@toStringTag", "@dispose", "@asyncDispose"],
};

/**
 * The names of hidden functions that are only called by code that `triggersIn`
 * finds. JavaScript itself uses others in places that are easy to miss, such as
 * `constructor` in `list.map(f)`.
 */
export const isFollowed = (hidden: string): boolean => {
  const name = hidden.replace(/^[gs]et (?=.)/s, "");
  return (
    !/^(constructor|prototype|length|index|lastIndex|flags|global|unicode|source|exec|raw|message|cause|name|stack|proxy|revoke|\d.*)$/.test(name) &&
    (!name.startsWith("@") || ["@iterator", "@asyncIterator", "@toPrimitive", "@toStringTag", "@hasInstance", "@dispose", "@asyncDispose"].includes(name))
  );
};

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

/** Whether it cannot have hidden functions of its own: a text, or a list of those. */
const isPlain = (context: Context, expression: ts.Expression): boolean => {
  const { checker } = context;
  if (isOutdated(context, expression)) return false;
  if (isPrimitive(checker, expression) || isNewBytes(context, expression) || givesPrimitive(context, expression)) return true;
  const type = checker.getTypeAtLocation(unwrap(expression));
  const isPlainType = (type: ts.Type): boolean => {
    if (type.isUnion()) return type.types.every(isPlainType);
    const { StringLike, NumberLike, BooleanLike, BigIntLike, Null, Undefined, Void, ESSymbolLike } = ts.TypeFlags;
    if (type.flags & (StringLike | NumberLike | BooleanLike | BigIntLike | Null | Undefined | Void | ESSymbolLike)) return true;
    return (checker.isArrayType(type) || checker.isTupleType(type)) && checker.getTypeArguments(type as ts.TypeReference).every(isPlainType);
  };
  return isPlainType(type);
};

/** `new Uint8Array([1, 2])`, which only holds numbers. */
const isNewBytes = (context: Context, expression: ts.Expression): boolean => isNewOf(context, expression, /^(Big)?(Int|Uint|Float)\d+(Clamped)?Array$/);

/** Whether this is `new` with a class of the language that has such a name. */
export const isNewOf = ({ checker, program }: Context, expression: ts.Expression, names: RegExp): boolean => {
  const node = unwrap(expression);
  if (!ts.isNewExpression(node) || !ts.isIdentifier(node.expression) || !names.test(node.expression.text)) return false;
  const declarations = checker.getSymbolAtLocation(node.expression)?.declarations ?? [];
  return declarations.length > 0 && declarations.every((declaration) => isStandardLibrary(program, declaration));
};

/** Whether this is a sum, or a call of a function that returns one. `+` gives a text or a number, whatever it gets. */
const givesPrimitive = (context: Context, expression: ts.Expression, depth = 0): boolean => {
  const node = unwrap(expression);
  if (isPrimitive(context.checker, node)) return true;
  if (ts.isBinaryExpression(node)) return node.operatorToken.kind === ts.SyntaxKind.PlusToken;
  const callee = ts.isCallExpression(node) && depth < 3 ? directCallee(context, node) : undefined;
  if (!callee || !bodyOf(callee) || isDeferred(callee)) return false;
  const returned = returnedBy(callee);
  return returned.length > 0 && returned.every((value) => givesPrimitive(context.contextOf(callee.getSourceFile()), value, depth + 1));
};

/** An object without getters that is written in place, such as `{ get: f }` for `Object.defineProperty`. */
const isFlat = (expression: ts.Expression): boolean => {
  const object = unwrap(expression);
  if (!ts.isObjectLiteralExpression(object)) return false;
  return object.properties.every((property) => {
    if (ts.isAccessor(property) || ts.isSpreadAssignment(property)) return false;
    return !ts.isPropertyAssignment(property) || !ts.isObjectLiteralExpression(unwrap(property.initializer)) || isFlat(property.initializer);
  });
};

const isList = ({ checker }: Context, expression: ts.Expression): boolean => {
  const type = checker.getTypeAtLocation(unwrap(expression));
  return checker.isArrayType(type) || checker.isTupleType(type) || type.symbol?.name === "IArguments" || (type.flags & ts.TypeFlags.StringLike) !== 0;
};

/** What a node can run by itself, apart from the functions that it calls. */
export const triggersIn = (context: Context, node: ts.Node): readonly string[] => {
  const converts = (...values: readonly ts.Expression[]): readonly string[] => (values.every((value) => isPlain(context, value)) ? [] : CONVERT);
  if (isPropertyOrElement(node)) {
    const read = readIn(context, node);
    return ts.isElementAccessExpression(node) ? [...read, ...converts(node.argumentExpression)] : read;
  }
  if (ts.isComputedPropertyName(node)) return converts(node.expression);
  if (ts.isTemplateExpression(node)) return ts.isTaggedTemplateExpression(node.parent) ? [] : converts(...node.templateSpans.map(({ expression }) => expression));
  if (ts.isPrefixUnaryExpression(node) || ts.isPostfixUnaryExpression(node)) return node.operator === ts.SyntaxKind.ExclamationToken ? [] : converts(node.operand);
  const set = numberSet(node);
  if (set) return converts(set);
  if (ts.isBinaryExpression(node)) return operatorIn(context, node, converts);
  if (ts.isBindingElement(node)) return bindingIn(context, node);
  if (ts.isSpreadElement(node)) return isList(context, node.expression) ? [] : ITERATE;
  // `for ({ size } of boxes)`
  if (ts.isForInStatement(node)) return ts.isVariableDeclarationList(node.initializer) ? [] : patternIn(node.initializer);
  if (ts.isForOfStatement(node)) {
    const pattern = ts.isVariableDeclarationList(node.initializer) ? [] : patternIn(node.initializer);
    return [...pattern, ...(isList(context, node.expression) ? [] : ITERATE), ...(node.awaitModifier ? AWAIT : [])];
  }
  // `{ ...object }` reads each getter.
  if (ts.isSpreadAssignment(node) || ts.isJsxSpreadAttribute(node)) return isPlain(context, node.expression) ? [] : [ANY_GETTER];
  if (ts.isAwaitExpression(node)) return isPlain(context, node.expression) ? [] : AWAIT;
  if (ts.isYieldExpression(node)) return node.asteriskToken ? [...ITERATE, ...AWAIT] : AWAIT;
  if (ts.isVariableDeclarationList(node) && node.flags & ts.NodeFlags.Using) return ["@dispose", "@asyncDispose", "then"];
  if (ts.isArrayBindingPattern(node)) return ITERATE;
  // `class A extends B` reads `B.prototype`, which `isFollowed` leaves out.
  return [];
};

/** `({ size } = box)` and `[first] = list` */
const patternIn = (assigned: ts.Expression): readonly string[] => {
  const target = unwrap(assigned);
  return ts.isObjectLiteralExpression(target) || ts.isArrayLiteralExpression(target) ? [...ANY_ACCESSOR, ...ITERATE] : [];
};

/** An async function waits for what it returns. */
export const triggersOfFunction = (node: ts.SignatureDeclaration): readonly string[] =>
  ts.getCombinedModifierFlags(node as ts.Declaration) & ts.ModifierFlags.Async ? AWAIT : [];

const operatorIn = (context: Context, node: ts.BinaryExpression, converts: (...values: readonly ts.Expression[]) => readonly string[]): readonly string[] => {
  const { SyntaxKind } = ts;
  const { kind } = node.operatorToken;
  if (kind === SyntaxKind.InstanceOfKeyword) return ["@hasInstance"];
  if (kind === SyntaxKind.InKeyword) return ts.isPrivateIdentifier(node.left) ? [] : converts(node.left);
  if ([SyntaxKind.EqualsEqualsToken, SyntaxKind.ExclamationEqualsToken].includes(kind)) {
    return isEmpty(node.left) || isEmpty(node.right) ? [] : converts(node.left, node.right);
  }
  if (kind === SyntaxKind.EqualsToken) return patternIn(node.left);
  const isOther = [SyntaxKind.EqualsEqualsEqualsToken, SyntaxKind.ExclamationEqualsEqualsToken, SyntaxKind.AmpersandAmpersandToken, SyntaxKind.BarBarToken, SyntaxKind.QuestionQuestionToken, SyntaxKind.CommaToken, SyntaxKind.AmpersandAmpersandEqualsToken, SyntaxKind.BarBarEqualsToken, SyntaxKind.QuestionQuestionEqualsToken].includes(kind);
  return isOther ? [] : converts(node.left, node.right);
};

const bindingIn = (context: Context, node: ts.BindingElement): readonly string[] => {
  if (ts.isArrayBindingPattern(node.parent)) return ITERATE;
  return [getterOf(node.dotDotDotToken ? ANY : (hiddenNameOf(context.checker, node.propertyName ?? node.name) ?? ANY))];
};

/** A property that is read or set can have a getter or setter. */
const readIn = (context: Context, node: ts.PropertyAccessExpression | ts.ElementAccessExpression): readonly string[] => {
  const { checker, program } = context;
  if (ts.isPropertyAccessExpression(node) && ts.isPrivateIdentifier(node.name)) return [];
  const object = unwrap(node.expression);
  // `Object.prototype.toString`
  const owner = ts.isPropertyAccessExpression(object) && object.name.text === "prototype" ? unwrap(object.expression) : undefined;
  const isGlobal = owner && ts.isIdentifier(owner) && checker.getSymbolAtLocation(owner)?.declarations?.every((declaration) => isStandardLibrary(program, declaration));
  if (isGlobal) return [];
  const name = ts.isPropertyAccessExpression(node) ? node.name.text : (accessedName(checker, node) ?? symbolNameOf(checker, node.argumentExpression));
  // `box.toString = f` replaces it. A setter can only have a name of its own.
  let access: ts.Expression = node;
  while (ts.isExpression(access.parent) && unwrap(access.parent) === node) access = access.parent;
  const { parent } = access;
  const isReplaced = ts.isBinaryExpression(parent) && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken && assignmentTargets(parent).some((target) => unwrap(target) === node);
  if (name === undefined) return ts.isElementAccessExpression(node) && checker.getTypeAtLocation(node.argumentExpression).flags & ts.TypeFlags.NumberLike ? [] : isReplaced ? [setterOf(ANY)] : ANY_ACCESSOR;
  return isReplaced ? [setterOf(name)] : [getterOf(name), setterOf(name)];
};
/** What one of the functions of JavaScript itself runs in a call. */
export const triggersOfBuiltin = (context: Context, builtin: Builtin, call: Call): readonly string[] => {
  // The getter that it gives can get another name.
  if (/\.getOwnPropertyDescriptors?$/.test(builtin.name)) return ANY_ACCESSOR;
  // It also reads the getters of what is deeper inside.
  if (builtin.name === "structuredClone" && !argumentsOf(call).every((argument) => isPlain(context, argument))) return ANY_ACCESSOR;
  const found = Object.entries(builtin.implicit ?? {}).flatMap(([kind, places]): readonly string[] => {
    const objects = objectsAt(call, places, builtin.rest);
    // What it reads of a description of a property has fixed names.
    if (kind === "getters" && /^(Object|Reflect)(Constructor)?\.defineProperty$/.test(builtin.name) && !objects.every((object) => object && isFlat(object))) return ["get", "set", "value", "writable", "enumerable", "configurable"].map(getterOf);
    if (kind === "getters" || kind === "species") return objects.every((object) => object && (isPlain(context, object) || isList(context, object) || isFlat(object))) ? [] : ANY_ACCESSOR;
    if (kind === "iterate" && objects.every((object) => object && isList(context, object))) return [];
    return objects.every((object) => object && isPlain(context, object)) ? [] : (BY_KIND[kind] ?? [ANY]);
  });
  // A promise waits for what it gets, and for what its callbacks return.
  return /^(new )?Promise/.test(builtin.name) ? [...found, ...AWAIT] : found;
};

/** The same if it is not known what it gets. */
export const triggersOfAnyCall = (builtin: Builtin | undefined): readonly string[] => {
  if (!builtin || builtin.described) return [ANY];
  const kinds = Object.keys(builtin.implicit ?? {});
  return [...kinds.flatMap((kind) => (kind === "getters" || kind === "species" ? ANY_ACCESSOR : (BY_KIND[kind] ?? [ANY]))), ...(/^(new )?Promise/.test(builtin.name) ? AWAIT : [])];
};
