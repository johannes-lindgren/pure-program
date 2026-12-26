/** Finds functions that run without a call in the code: getters, setters and conversions such as `toString`. */
import ts from "@pure-program/typescript";
import { builtinIn, isInherits, objectsAt } from "./builtins.js";
import { accessorsInside, calleeOf, classGivenBy, declarationsCalled, functionOfSymbol, functionsInside, functionsOf, homeOf, isCallable, mayBeFunction, nameOf, objectLiteralOf, type AccessorKind, type Target } from "./callees.js";
import type { Context } from "./context.js";
import { isPatternTarget } from "./ownership.js";
import { ANY, getterOf, hiddenNameOf, setterOf, symbolNameOf } from "./hidden-names.js";
import { argumentsOf, assignmentTargets, bodyOf, constantName, isAsync, isEmpty, isIndirect, isJavaScript, isPropertyOrElement, isStandardLibrary, symbolOf, unwrap, numberSet } from "./syntax.js";

export interface ImplicitCall {
  /** Undefined if it is not known which function runs. */
  declaration: ts.SignatureDeclaration | undefined;
  /** What it is called on. */
  object: ts.Expression | undefined;
}

export const implicitCallsIn = (context: Context, node: ts.Node): ImplicitCall[] => {
  const result = resultIn(node);
  return result ? [...conversionsIn(context, node), ...conversionsOf(context, result, ["then"])] : conversionsIn(context, node);
};

/** What an `async` function returns here. It waits for that. */
const resultIn = (node: ts.Node): ts.Expression | undefined => {
  if (ts.isArrowFunction(node.parent) && node.parent.body === node) return ts.isBlock(node) || !isAsync(node.parent) ? undefined : (node as ts.Expression);
  if (!ts.isReturnStatement(node) || !node.expression) return undefined;
  const around = ts.findAncestor(node, ts.isFunctionLike);
  return around && isAsync(around) ? node.expression : undefined;
};

const conversionsIn = (context: Context, node: ts.Node): ImplicitCall[] => {
  if (isPropertyOrElement(node)) return accessorsOf(context, node);
  if (ts.isBindingElement(node)) return gettersIn(context, node);
  if ((ts.isShorthandPropertyAssignment(node) || ts.isPropertyAssignment(node)) && !numberSet(node)) return [];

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
  hiddenIn(context, node).filter(({ value, isAccessor }) => !value || isAccessor || ts.isFunctionLike(value) || mayBeCalled(context, value));

const membersOf = (context: Context, type: ts.Type): HiddenFunction[] =>
  context.checker
    .getPropertiesOfType(type)
    .flatMap(({ declarations = [] }) => declarations)
    .filter((member) => ts.isClassElement(member) && !isStandardLibrary(context.program, member))
    .flatMap((member) => hiddenFunctionOf(context, member as ts.ClassElement));

/** Most values that are put in an object under a computed name are not functions. JavaScript does not tell for all of them. */
const mayBeCalled = (context: Context, value: ts.Expression): boolean =>
  isJavaScript(value.getSourceFile()) ? isCallable(context.checker, value) : mayBeFunction(context, value);

const hiddenIn = (context: Context, node: ts.Node): HiddenFunction[] => {
  // `Object.create(Box.prototype)` gives such an object too.
  const given = classGivenBy(context.checker, node);
  if (given) return membersOf(context, context.checker.getTypeAtLocation(given));
  if (ts.isObjectLiteralExpression(node)) return [...node.properties.flatMap((property) => hiddenFunctionOf(context, property)), ...namedInList(context, node)];
  if (ts.isArrayLiteralExpression(node)) return namedInList(context, node);
  if (ts.isClassLike(node)) return node.members.filter((member) => isStatic(member)).flatMap((member) => hiddenFunctionOf(context, member));
  if (ts.isNewExpression(node)) {
    const proxied = trapsIn(context, node);
    if (proxied) return proxied;
    return membersOf(context, context.checker.getTypeAtLocation(node));
  }
  // `box.toString = f`
  if (ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
    const target = unwrap(node.left);
    const name = isPropertyOrElement(target) ? (ts.isPropertyAccessExpression(target) ? target.name : target.argumentExpression) : undefined;
    if (name && isPropertyOrElement(target) && replacesExec(context, target.expression, name)) return [{ site: node.right, value: node.right, isAccessor: true, name: "exec" }];
    return name && isHiddenName(context, name) ? [{ site: node.right, value: node.right, name: hiddenNameOf(context.checker, name) ?? ANY }] : [];
  }
  return [...descriptorsIn(context, node), ...namedInCall(context, node), ...inheritedIn(context, node)];
};

/** Those of the parent in `util.inherits(Child, Parent)`. */
const inheritedIn = (context: Context, node: ts.Node): HiddenFunction[] => {
  if (!ts.isCallExpression(node) || node.arguments.length < 2) return [];
  if (!calleeOf(context, node).targets.some((target) => target.kind === "function" && isInherits(context, target.declaration))) return [];
  const { checker } = context;
  const homes = node.arguments.map((argument) => homeOf(checker, ts.isSpreadElement(argument) ? argument.expression : argument));
  return homes.flatMap((home) => (home && ts.isClassLike(home) && !home.getSourceFile().isDeclarationFile ? membersOf(context, checker.getTypeAtLocation(home)) : []));
};

/** Methods such as `test` and `replace` call the `exec` of a regular expression, also if that was replaced. */
const replacesExec = ({ checker }: Context, object: ts.Expression, name: ts.Node): boolean =>
  hiddenNameOf(checker, name) === "exec" && isRegExp(checker, checker.getTypeAtLocation(object));

const isRegExp = (checker: ts.TypeChecker, type: ts.Type): boolean =>
  (type.flags & ts.TypeFlags.Any) !== 0 || (type.isUnionOrIntersection() ? type.types.some((part) => isRegExp(checker, part)) : type.symbol?.name === "RegExp" || (type.isClassOrInterface() && checker.getBaseTypes(type).some((base) => isRegExp(checker, base))));

/** The name if this stands for one that JavaScript calls by itself: `"toString"` or `Symbol.iterator`. */
const hiddenNameIn = ({ checker }: Context, expression: ts.Expression): string | undefined => {
  const node = unwrap(expression);
  if (isOwnSymbol(checker, node)) return undefined;
  const name = constantName(checker, node) ?? symbolNameOf(checker, node);
  return name !== undefined && (name.startsWith("@") || HIDDEN_METHODS.test(name)) ? name : undefined;
};

/** The function in `{ key: "toString", value: f }` or `["toString", f]`, which other code can make a method of. */
const namedInList = (context: Context, list: ts.ObjectLiteralExpression | ts.ArrayLiteralExpression): HiddenFunction[] => {
  const values = ts.isArrayLiteralExpression(list) ? list.elements : list.properties.flatMap((property) => (ts.isPropertyAssignment(property) ? [property.initializer] : ts.isShorthandPropertyAssignment(property) ? [property.name] : []));
  const isMeant = ts.isArrayLiteralExpression(list) ? values.length === 2 : list.properties.some(({ name }) => name && ts.isIdentifier(name) && name.text === "key");
  if (!isMeant) return [];
  const methods = ts.isArrayLiteralExpression(list) ? [] : list.properties.filter(ts.isMethodDeclaration);
  return values.flatMap((each) => hiddenNameIn(context, each) ?? []).flatMap((name) => [
    ...values.filter((value) => mayBeCalled(context, value)).map((value) => ({ site: value, value, name })),
    ...methods.map((value) => ({ site: value, value, name })),
  ]);
};

/** Whether an argument is a function, or describes a property that is one: `{ value: f }`. */
const hasFunction = ({ checker }: Context, argument: ts.Expression): boolean => {
  const node = unwrap(argument);
  return isCallable(checker, node) || (ts.isObjectLiteralExpression(node) && node.properties.some((property) => ts.isPropertyAssignment(property) && isCallable(checker, property.initializer)));
};

/** The function in `put(object, "toString", f)` or `Object.defineProperty(object, "toString", { value: f })`. */
const namedInCall = (context: Context, node: ts.Node): HiddenFunction[] => {
  if (!ts.isCallExpression(node) || node.arguments.length < 2) return [];
  const names = node.arguments.flatMap((argument) => hiddenNameIn(context, argument) ?? []);
  // `Object.assign(/a/, { exec })`
  if (/\bassign$/.test(node.expression.getText()) && context.checker.getTypeAtLocation(node.arguments[0]!).symbol?.name === "RegExp") names.push("exec");
  if (names.length === 0 || !calleeOf(context, node).targets.some((target) => target.kind === "function" && givesNames(context, target.declaration))) return [];
  return node.arguments.flatMap((argument) => {
    const targets = [...(mayBeFunction(context, argument) ? functionsOf(context, argument) : []), ...functionsInside(context, argument)].filter(({ kind }) => kind !== "unresolved" || hasFunction(context, argument));
    return targets.length === 0 ? [] : names.map((name) => ({ site: argument, value: undefined, targets, isAccessor: true, name }));
  });
};

const naming = new WeakMap<ts.SignatureDeclaration, boolean>();

/** Whether a function can give an object a property with a name that it gets. */
const givesNames = (context: Context, declaration: ts.SignatureDeclaration): boolean => {
  const known = naming.get(declaration);
  if (known !== undefined) return known;
  const body = bodyOf(declaration);
  if (!body) return /^(ObjectConstructor\.(assign|defineProperty)|Reflect\.(defineProperty|set))$/.test(nameOf(context.checker, declaration));
  // A function that calls itself is judged by what else it does.
  naming.set(declaration, false);
  const { checker } = context;
  const visit = (node: ts.Node): boolean => {
    const isNamed = assignmentTargets(node).map(unwrap).some((target) => ts.isElementAccessExpression(target) && constantName(checker, target.argumentExpression) === undefined);
    if (isNamed) return true;
    if (ts.isComputedPropertyName(node) && constantName(checker, node.expression) === undefined) return true;
    if (ts.isCallExpression(node) && node.arguments.length > 1 && calleeOf(context, node).targets.some((target) => target.kind === "function" && givesNames(context.contextOf(target.declaration.getSourceFile()), target.declaration))) return true;
    return ts.forEachChild(node, visit) ?? false;
  };
  const answer = visit(body);
  naming.set(declaration, answer);
  return answer;
};

/** The functions in the handler of a proxy, which any use of the proxy can run. */
const trapsIn = (context: Context, node: ts.NewExpression): HiddenFunction[] | undefined => {
  const { checker } = context;
  const places = declarationsCalled(checker, node).map((declaration) => declaration && builtinIn(context, node, declaration)?.implicit?.traps).find((traps) => traps !== undefined);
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
    // A value without a type can be any function.
    if (!ts.isFunctionLike(value) && !isCallable(checker, value)) return unknown;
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
  /** The functions that it can be, instead of a value. */
  targets?: readonly Target[];
  /** Whether it is used as a getter or setter, so that it has to be a function. */
  isAccessor?: boolean;
  /** What it is called, as in `triggers.ts`. Undefined if that is not known, or if any use of the object can run it. */
  name?: string | undefined;
}

const hiddenFunctionOf = (context: Context, member: ts.ClassElement | ts.ObjectLiteralElementLike): HiddenFunction[] => {
  const site = member.name;
  if (!site) return [];
  const name = hiddenNameOf(context.checker, site) ?? (ts.isAccessor(member) ? undefined : ANY);
  const found = (value: HiddenFunction["value"]): HiddenFunction[] => [{ site, value, name: name !== undefined && ts.isAccessor(member) ? accessorName(name, ts.isSetAccessor(member)) : name }];
  if (ts.isAccessor(member)) return bodyOf(member) ? found(member) : [];
  const isExec = ts.isClassLike(member.parent) && name === "exec" && replacesExec(context, member.parent as unknown as ts.Expression, site);
  if (!isExec && !isHiddenName(context, ts.isComputedPropertyName(site) ? site.expression : site)) return [];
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

/** Whether it is a symbol that was made with `Symbol("name")`, which JavaScript itself never looks for. */
const isOwnSymbol = (checker: ts.TypeChecker, expression: ts.Expression): boolean => {
  const type = checker.getTypeAtLocation(expression);
  const declaration = type.flags & ts.TypeFlags.UniqueESSymbol ? type.symbol?.valueDeclaration : undefined;
  if (!declaration || !ts.isVariableDeclaration(declaration) || !declaration.initializer) return false;
  const made = unwrap(declaration.initializer);
  if (!ts.isCallExpression(made)) return false;
  const signature = checker.getResolvedSignature(made)?.declaration;
  return signature !== undefined && !ts.isJSDocSignature(signature) && /^SymbolConstructor(\.for)?$/.test(nameOf(checker, signature));
};

/** The names in `HIDDEN_METHODS`. */
const HIDDEN_NAMES = /\w+/g;

/**
 * Whether a name that is put together or that comes from a list can only be
 * another one: `${name}At`, or `name` in `for (const name of ["is", "equals"])`.
 */
const isOtherName = (checker: ts.TypeChecker, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (isOwnSymbol(checker, node)) return true;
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
  ts.isComputedPropertyName(name.parent) ||
  ts.isCallExpression(name.parent) || (ts.isElementAccessExpression(name.parent) && name.parent.argumentExpression === name);

const accessorName = (name: string, isSetter: boolean): string => (isSetter ? setterOf : getterOf)(name);

const isStatic = (member: ts.ClassElement): boolean =>
  ts.canHaveModifiers(member) && ts.getModifiers(member)?.some(({ kind }) => kind === ts.SyntaxKind.StaticKeyword) === true;

/** Where the functions of JavaScript that describe properties get the description. */
const DESCRIPTIONS: ReadonlyMap<string, number> = new Map([["ObjectConstructor.defineProperty", 2], ["Reflect.defineProperty", 2], ["ObjectConstructor.defineProperties", 1], ["ObjectConstructor.create", 1]]);

/** The getters and setters in `Object.defineProperty(box, "size", { get })`. */
const descriptorsIn = (context: Context, node: ts.Node): HiddenFunction[] => {
  if (!ts.isCallExpression(node) || node.arguments.length < 2) return [];
  const { checker } = context;
  // The type tells which function it is, also under another name. Only without a type, there is more to find out.
  const typed = checker.getTypeAtLocation(node.expression).flags & ts.TypeFlags.Any ? undefined : declarationsCalled(checker, node).filter((declaration) => declaration !== undefined);
  const called = typed && typed.length > 0 ? typed : calleeOf(context, node).targets.flatMap((target) => (target.kind === "function" ? [target.declaration] : []));
  return called.flatMap((declaration) => {
    const index = bodyOf(declaration) ? undefined : DESCRIPTIONS.get(nameOf(checker, declaration));
    const description = index === undefined ? undefined : node.arguments[index];
    if (!description) return [];
    if (index === 2) {
      const key = node.arguments[1]!;
      const isExec = replacesExec(context, node.arguments[0]!, key);
      return [...(hasOnlyData(checker, description) ? [] : describedBy(context, description, hiddenNameOf(checker, key))), ...(isExec || (hiddenNameOf(checker, key) === undefined && isHiddenName(context, key)) ? valueIn(context, description, isExec ? "exec" : ANY) : [])];
    }
    const object = unwrap(description);
    // `Object.defineProperties(box, { size: { get } })`
    const isPlain = ts.isObjectLiteralExpression(object) && object.properties.every(ts.isPropertyAssignment);
    if (!isPlain) return describedBy(context, description, undefined);
    return object.properties.flatMap((property) => {
      const { name, initializer } = property as ts.PropertyAssignment;
      const key = ts.isComputedPropertyName(name) ? name.expression : name;
      return [...describedBy(context, initializer, hiddenNameOf(checker, name)), ...(isHiddenName(context, key) ? valueIn(context, initializer, hiddenNameOf(checker, name) ?? ANY) : [])];
    });
  });
};

/** Whether this describes one property that has a value, as in `{ value: { ... }, enumerable: false }`. */
const hasOnlyData = (checker: ts.TypeChecker, description: ts.Expression): boolean => {
  const object = unwrap(description);
  return ts.isObjectLiteralExpression(object) && object.properties.every((property) => !ts.isAccessor(property) && !ts.isSpreadAssignment(property) && /^(value|writable|enumerable|configurable)$/.test(hiddenNameOf(checker, property.name) ?? ""));
};

/** The method in `{ value: f }`. */
const valueIn = (context: Context, description: ts.Expression, name: string): HiddenFunction[] => {
  const object = objectLiteralOf(context, description);
  return (object?.properties ?? []).flatMap((property): HiddenFunction[] => {
    if (!property.name || hiddenNameOf(context.checker, property.name) !== "value") return [];
    if (ts.isMethodDeclaration(property)) return [{ site: property, value: property, name }];
    const value = ts.isPropertyAssignment(property) ? property.initializer : ts.isShorthandPropertyAssignment(property) ? property.name : undefined;
    return value ? [{ site: value, value, name }] : [];
  });
};

/** What runs for a property that has this name. */
const describedBy = (context: Context, description: ts.Expression, name: string | undefined): HiddenFunction[] => {
  const found = (kind: AccessorKind, name?: string): HiddenFunction[] => {
    const targets = accessorsInside(context, description, kind);
    return targets.length === 0 ? [] : [{ site: description, value: undefined, targets, isAccessor: true, name }];
  };
  return name === undefined ? found("get or set") : [...found("get", getterOf(name)), ...found("set", setterOf(name))];
};

/** In JavaScript, `this.size = 1` looks like a new property, but it runs a setter `size` of the class that this one extends. */
const inheritedAs = (checker: ts.TypeChecker, { name, declarations = [] }: ts.Symbol): ts.Symbol[] => {
  const seen = new Set<ts.Type>();
  const look = (type: ts.Type): ts.Symbol[] => {
    if (seen.has(type)) return [];
    seen.add(type);
    const found = checker.getPropertyOfType(type, name);
    return [...(found ? [found] : []), ...(type.isClassOrInterface() ? checker.getBaseTypes(type).flatMap(look) : [])];
  };
  return declarations
    .filter((declaration) => !ts.isClassElement(declaration) && isJavaScript(declaration.getSourceFile()))
    .flatMap((declaration) => {
      const around = ts.findAncestor(declaration, ts.isClassLike);
      return around?.heritageClauses ? look(checker.getTypeAtLocation(around)) : [];
    });
};

const accessorsOf = ({ checker }: Context, node: ts.PropertyAccessExpression | ts.ElementAccessExpression): ImplicitCall[] => {
  const symbols = ts.isPropertyAccessExpression(node) ? [checker.getSymbolAtLocation(node.name)] : propertiesAt(checker, node.expression, node.argumentExpression);
  const accessors = symbols.flatMap((symbol) => (symbol ? [symbol, ...inheritedAs(checker, symbol)] : [])).flatMap(({ declarations = [] }) => declarations.filter(ts.isAccessor));
  if (accessors.length === 0) return [];
  let access: ts.Expression = node;
  while (ts.isExpression(access.parent) && unwrap(access.parent) === node) access = access.parent;
  const { parent } = access;
  // `[box.size] = sizes`
  const isInPattern = isPatternTarget(access);
  const isTarget = isInPattern || assignmentTargets(parent).some((target) => unwrap(target) === node);
  const isReplaced = isInPattern || (isTarget && ts.isBinaryExpression(parent) && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken);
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
  const set = numberSet(node);
  if (set) return [set];
  // The same goes for `box == null`.
  if (ts.isBinaryExpression(node) && /^[=!]=$/.test(node.operatorToken.getText()) && [node.left, node.right].some(isEmpty)) return undefined;
  if (ts.isBinaryExpression(node)) return ARITHMETIC.test(ts.tokenToString(node.operatorToken.kind) ?? "") ? [node.left, node.right] : undefined;
  if (ts.isPrefixUnaryExpression(node)) return node.operator === ts.SyntaxKind.ExclamationToken ? undefined : [node.operand];
  if (ts.isElementAccessExpression(node)) return [node.argumentExpression];
  if (ts.isComputedPropertyName(node)) return [node.expression];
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
  // `RegExp.prototype.test.call(object, text)` calls `object.exec`.
  const [borrower] = isIndirect(call) && builtin?.name.startsWith("RegExp.") ? argumentsOf(call) : [];
  if (borrower && context.checker.getTypeAtLocation(borrower).symbol?.name !== "RegExp") return [{ declaration: undefined, object: borrower }];
  return [...settersRunBy(context, call, builtin?.name), ...Object.entries(CONVERSIONS).flatMap(([kind, names]) => {
    // `set.union(other)` calls methods of `other`, which can be any object that has these.
    const places = kind === "asSet" ? (/^(Readonly)?Set\./.test(builtin?.name ?? "") ? implicit.getters : undefined) : implicit[kind as "convert"];
    if (!places) return [];
    const others = rest !== undefined && places.includes(rest) ? argumentsOf(call).slice(rest + 1) : [];
    return [...objectsAt(call, places), ...others].flatMap((object) => (object && !ts.isSpreadElement(object) ? conversionsOf(context, object, names) : []));
  })];
};

/** The setters of `box` that `Object.assign(box, { size: 1 })` can run. */
const settersRunBy = ({ checker }: Context, call: ts.CallExpression | ts.NewExpression, name = ""): ImplicitCall[] => {
  if (!/^(ObjectConstructor\.assign|Reflect\.set)$/.test(name)) return [];
  const [object] = objectsAt(call, [0]);
  if (!object) return [];
  return checker
    .getPropertiesOfType(checker.getTypeAtLocation(object))
    .flatMap(({ declarations = [] }) => declarations)
    .filter((declaration): declaration is ts.SetAccessorDeclaration => ts.isSetAccessor(declaration) && bodyOf(declaration) !== undefined)
    .map((declaration) => ({ declaration, object }));
};

const iteratedIn = (node: ts.Node): ts.Expression | undefined => {
  if (ts.isForOfStatement(node) || ts.isSpreadElement(node)) return node.expression;
  if (ts.isYieldExpression(node) && node.asteriskToken) return node.expression;
  if (ts.isVariableDeclaration(node) && ts.isArrayBindingPattern(node.name)) return node.initializer;
  return undefined;
};

/**
 * The iterators that this uses up. `[...items]` leaves a list as it is, but after
 * `[...list.values()]` with an iterator that has a name, nothing is left in it.
 * That is a change like any other: the next one to read it gets something else.
 */
export const iteratorsUsedIn = (context: Context, node: ts.Node): readonly ts.Expression[] => {
  const { checker } = context;
  const isMeant = (object: ts.Expression | undefined): object is ts.Expression => {
    if (!object) return false;
    const node = unwrap(object);
    // `const { items = shared } = {}` has no type in JavaScript, and `const items: Iterable<number> = shared` does not tell all.
    const declaration = ts.isIdentifier(node) || ts.isPropertyAccessExpression(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
    const given = declaration && (ts.isBindingElement(declaration) || ts.isParameter(declaration) || ts.isVariableDeclaration(declaration) || ts.isPropertyDeclaration(declaration) || ts.isPropertyAssignment(declaration)) ? declaration.initializer : undefined;
    return [node, given].some((each) => each && isIterator(checker, checker.getTypeAtLocation(unwrap(each))));
  };
  const iterated = iteratedIn(node) ?? (ts.isBinaryExpression(node) && ts.isArrayLiteralExpression(unwrap(node.left)) ? node.right : undefined);
  if (iterated) return [iterated].filter(isMeant);
  if (!ts.isCallExpression(node) && !ts.isNewExpression(node)) return [];
  const passed = argumentsOf(node).filter(isMeant);
  const { targets } = calleeOf(context, node);
  return targets.flatMap((target) => {
    if (target.kind !== "function") return [];
    // In JavaScript, there may be no telling what a parameter is, so the function that gets the iterator counts.
    if (bodyOf(target.declaration)) return passed;
    const { implicit, rest } = builtinIn(context, node, target.declaration) ?? {};
    return objectsAt(node, implicit?.iterate ?? [], rest).filter(isMeant);
  });
};

/**
 * The same for a list pattern that has no expression for what it takes apart:
 * `[first]` in `const { items: [first] } = box`, or as a parameter.
 */
export const usesUpIterator = ({ checker }: Context, node: ts.Node): boolean => {
  if (ts.isArrayBindingPattern(node)) {
    const { parent } = node;
    if (parent.initializer && isIterator(checker, checker.getTypeAtLocation(parent.initializer))) return !ts.isVariableDeclaration(parent);
    return !(ts.isVariableDeclaration(parent) && parent.initializer) && isIterator(checker, checker.getTypeAtLocation(node));
  }
  if (!ts.isArrayLiteralExpression(node)) return false;
  const { parent } = node;
  // `[first] = items` has an expression, but not if that is a default inside another pattern.
  const isWhole = ts.isBinaryExpression(parent) && parent.left === node;
  return !(isWhole && !isInPattern(parent)) && (takenApartBy(checker, node)?.some((type) => isIterator(checker, type)) ?? false);
};

const isInPattern = (node: ts.Expression): boolean => {
  const { parent } = node;
  if (ts.isForOfStatement(parent)) return parent.initializer === node;
  if (ts.isBinaryExpression(parent)) return parent.left === node && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken;
  if (ts.isArrayLiteralExpression(parent)) return isInPattern(parent);
  return ts.isPropertyAssignment(parent) && parent.initializer === node && isInPattern(parent.parent);
};

/** The types of what a pattern in an assignment takes apart: that of `box.items` for `[first]` in `({ items: [first] } = box)`. Undefined if it is no pattern. */
const takenApartBy = (checker: ts.TypeChecker, node: ts.Expression): readonly ts.Type[] | undefined => {
  const { parent } = node;
  const inside = (types: readonly ts.Type[] | undefined, key: string | undefined): readonly ts.Type[] | undefined =>
    types?.flatMap((type) => {
      const property = key === undefined ? undefined : checker.getPropertyOfType(type, key);
      return (property ? checker.getTypeOfSymbol(property) : checker.getIndexTypeOfType(type, ts.IndexKind.Number)) ?? [];
    });
  if (ts.isForOfStatement(parent) && parent.initializer === node) return inside([checker.getTypeAtLocation(parent.expression)], undefined);
  if (ts.isBinaryExpression(parent) && parent.left === node && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
    return [checker.getTypeAtLocation(parent.right), ...((isInPattern(parent) && takenApartBy(checker, parent)) || [])];
  }
  if (ts.isArrayLiteralExpression(parent)) return inside(takenApartBy(checker, parent), `${parent.elements.indexOf(node)}`);
  if (ts.isPropertyAssignment(parent) && parent.initializer === node) return inside(takenApartBy(checker, parent.parent), ts.isComputedPropertyName(parent.name) ? undefined : parent.name.text);
  return undefined;
};

/** What JavaScript calls on an iterator. */
const ITERATOR_METHODS = /^(next|return|throw)$/;

/** Whether this is an iterator that gives itself to `for`, as those of JavaScript do, and not a list or another object that creates one each time. */
const isIterator = (checker: ts.TypeChecker, type: ts.Type): boolean => {
  if (type.isUnion()) return type.types.some((part) => isIterator(checker, part));
  if (!(type.flags & (ts.TypeFlags.Object | ts.TypeFlags.Intersection))) return false;
  const names = checker.getPropertiesOfType(type).map(({ escapedName }) => String(escapedName));
  return [ITERATOR_METHODS, /^__@(iterator|asyncIterator)@/].every((method) => names.some((name) => method.test(name)));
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
