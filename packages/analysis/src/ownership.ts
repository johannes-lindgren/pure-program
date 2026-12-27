/**
 * Finds out whether code may change an object: only if the same run of that code
 * created it. A run is a call of a function, with everything that it calls, or
 * the import of a module.
 *
 * It does not matter whether the object has been handed to others in between:
 * whoever keeps it for later has a side effect of its own.
 */
import ts from "@pure-program/typescript";
import { isOfFile } from "./scopes.js";
import { askTogether, codeFilesOf } from "./program-files.js";
import { argumentsGiven, passedAt, calleeOf, givenFor, type Environment, CHANGES_LIST, directCallee, exportedBy, isRunInPlace, listOfCallback, nameOf, sharesExports, GIVES_ITSELF, GIVES_NEW, usesArguments, isOnlyInItsObject, isPlainProperty, valuesUnder, classOf, constructorOf, extendedBy } from "./callees.js";
import { builtinIn, isAt, isCallbackAt, isInherits, objectsAt } from "./builtins.js";
import type { Builtin, Place } from "./catalog.js";
import type { Context } from "./context.js";
import {
  accessedName,
  argumentsOf,
  assignmentTargets,
  bodyOf,
  constantName,
  isFunctionLiteral,
  isFirst,
  isIndirect,
  isJavaScript,
  isOfModule,
  isPropertyOrElement,
  isAssignedVariable,
  isStandardLibrary,
  isWithin,
  keepsInitialValue,
  returnedBy,
  symbolOf,
  unwrap,
  type Call,
  isCalled,
  addTo,
} from "./syntax.js";

/** The function that is called, or the module that is imported. */
export type Run = ts.SignatureDeclaration | ts.SourceFile | ts.ClassLikeDeclaration;

/** Where a function can get an object from: a parameter, or `this`, for which the function itself stands. */
export type Source = ts.ParameterDeclaration | ts.SignatureDeclaration;

/**
 * What an object was passed as, so that it is up to the caller whether it may be
 * changed. If there is nothing, the run created the object. Undefined if the
 * object is, or may be, from somewhere else.
 */
export type Owners = ReadonlySet<Source> | undefined;

const CREATED: Owners = new Set();

interface Question {
  context: Context;
  run: Run;
  /** The expressions that are being looked at, to end circles, and how deep each of them is. */
  active: Map<ts.Node, number>;
  /** What the parameters of the run stand for, if this is about one call of it. */
  env?: Environment | undefined;
  /** The least deep of these that an answer was assumed for. */
  assumed: { depth: number };
}

/** The answers that do not depend on such an assumption. */
const answers = new WeakMap<Run | Environment, Map<ts.Node, Owners>>();

export const ownersOf = (context: Context, run: Run, expression: ts.Expression, env?: Environment): Owners =>
  owners({ context, run, env, active: new Map(), assumed: { depth: Infinity } }, expression);

/** Whether whoever owns a class or function also owns its prototype. Something else can be assigned to that, such as `Array.prototype`. */
export const hasPrototypeOfOwner = (context: Context, run: Run, object: ts.Expression, at: ts.Node): boolean => {
  const question: Question = { context, run, active: new Map(), assumed: { depth: Infinity } };
  const prototype = ownersInside(question, object, at, "prototype");
  const own = prototype && (prototype.size === 0 ? prototype : owners(question, object));
  return prototype !== undefined && [...prototype].every((source) => own?.has(source));
};

const owners = (question: Question, expression: ts.Expression): Owners => {
  const node = unwrap(expression);
  return answerOnce(question, node, () => ownersOfNode(question, node));
};

/** Remembers the answer about a node, and ends circles. */
const answerOnce = (question: Question, node: ts.Node, find: () => Owners): Owners => {
  const { active, assumed, run } = question;
  // A value that comes from itself adds nothing: `var Action = fill(Action || {})`.
  const known = active.get(node);
  if (known !== undefined) {
    assumed.depth = Math.min(assumed.depth, known);
    return CREATED;
  }
  // With an environment, there is only one run.
  const about = question.env ?? run;
  const found = answers.get(about) ?? new Map<ts.Node, Owners>();
  answers.set(about, found);
  if (found.has(node)) return found.get(node);
  const before = assumed.depth;
  const depth = active.size;
  assumed.depth = Infinity;
  active.set(node, depth);
  try {
    const answer = find();
    if (assumed.depth >= depth) {
      assumed.depth = Infinity;
      found.set(node, answer);
    }
    return answer;
  } finally {
    active.delete(node);
    assumed.depth = Math.min(assumed.depth, before);
  }
};

const allOwners = (question: Question, expressions: readonly ts.Expression[]): Owners => {
  const all = new Set<Source>();
  for (const expression of expressions) {
    const found = owners(question, expression);
    if (!found) return undefined;
    for (const parameter of found) all.add(parameter);
  }
  return expressions.length > 0 ? all : undefined;
};

/**
 * What a variable is because of a statement right before this one, or before one
 * that this is in: `props` in `if (key) { props = {}; for (name in box) props[name] = box[name]; }`.
 * Nothing else may give it another value on the way there.
 */
const setInBlock = (context: Context, node: ts.Identifier, declaration: ts.Declaration): ts.Expression | undefined => {
  if (!(ts.isParameter(declaration) || ts.isVariableDeclaration(declaration)) || !ts.isIdentifier(declaration.name)) return undefined;
  if (!assignmentsIn(context, declaration.getSourceFile()).get(declaration)) return undefined;
  const container = ts.findAncestor(node, ts.isFunctionLike);
  const isTarget = (reference: ts.Identifier): boolean => {
    let part: ts.Expression = reference;
    while (ts.isExpression(part.parent) && unwrap(part.parent) === reference) part = part.parent;
    return isPatternTarget(reference) || assignmentTargets(part.parent).some((target) => unwrap(target) === reference);
  };
  const targets = referencesTo(context, declaration).filter(isTarget);
  // Another function can run at any time.
  if (ts.findAncestor(declaration, ts.isFunctionLike) !== container || targets.some((target) => ts.findAncestor(target, ts.isFunctionLike) !== container)) return undefined;
  const isSetIn = (part: ts.Node): boolean => targets.some((target) => isWithin(target, part));
  for (let part: ts.Node = node; part.parent && part !== container; part = part.parent) {
    const { parent } = part;
    if (!(ts.isBlock(parent) || ts.isSourceFile(parent) || ts.isCaseOrDefaultClause(parent)) || !ts.isStatement(part)) continue;
    if (isSetIn(part)) return undefined;
    for (let index = parent.statements.indexOf(part) - 1; index >= 0; index--) {
      const before = parent.statements[index]!;
      if (!isSetIn(before)) continue;
      const assignment = ts.isExpressionStatement(before) ? unwrap(before.expression) : undefined;
      const isSet = assignment && ts.isBinaryExpression(assignment) && assignment.operatorToken.kind === ts.SyntaxKind.EqualsToken && unwrap(assignment.left) === targets.find((target) => isWithin(target, before)) && !isSetIn(assignment.right);
      return isSet ? assignment.right : undefined;
    }
  }
  return undefined;
};

const ownersOfNode = (question: Question, node: ts.Expression): Owners => {
  const { context, run } = question;
  if (ts.isObjectLiteralExpression(node) || ts.isArrayLiteralExpression(node)) return CREATED;
  if (ts.isNewExpression(node)) return ownersOfInstance(question, node);
  // There is no object to change.
  if (node.kind === ts.SyntaxKind.NullKeyword || ts.isLiteralExpression(node) || isNamed(node, "undefined")) return CREATED;
  // Functions are objects too: `Component.displayName = "Component"`.
  if (isFunctionLiteral(node) || ts.isClassExpression(node)) return CREATED;
  if (isExports(node)) {
    if (run !== node.getSourceFile()) return undefined;
    assignmentsIn(context, run);
    // Assigning to `module.exports` does not change what `exports` is.
    const assigned = (exportsAssigned.get(run) ?? []).filter(({ parent }) => !isNamed(node, "exports") || !isModuleExports(unwrap((parent as ts.BinaryExpression).left)));
    return assigned.length > 0 ? allOwners(question, assigned) : CREATED;
  }
  if (node.kind === ts.SyntaxKind.ThisKeyword || node.kind === ts.SyntaxKind.SuperKeyword) return ownersOfThis(context, node, run);
  if (ts.isConditionalExpression(node)) return allOwners(question, [node.whenTrue, node.whenFalse]);
  if (ts.isBinaryExpression(node)) {
    switch (node.operatorToken.kind) {
      case ts.SyntaxKind.EqualsToken:
      case ts.SyntaxKind.CommaToken:
        return owners(question, node.right);
      case ts.SyntaxKind.BarBarToken:
      case ts.SyntaxKind.QuestionQuestionToken:
      case ts.SyntaxKind.BarBarEqualsToken:
      case ts.SyntaxKind.QuestionQuestionEqualsToken:
        return allOwners(question, [node.left, node.right]);
      case ts.SyntaxKind.AmpersandAmpersandToken:
        // If the left side is not an object, changing it does nothing.
        return owners(question, node.right);
      default:
        return undefined;
    }
  }
  if (ts.isCallExpression(node)) return ownersOfResult(question, node);
  if (isPropertyOrElement(node)) return ownersOfProperty(question, node);
  if (!ts.isIdentifier(node)) return undefined;

  const declaration = symbolOf(context.checker, node)?.valueDeclaration;
  if (!declaration) return undefined;
  const assigned = assignedJustBefore(context, node, declaration);
  if (assigned) return owners(question, assigned);
  const set = setInBlock(context, node, declaration);
  if (set) return owners(question, set);
  if (ts.isFunctionDeclaration(declaration) || ts.isClassDeclaration(declaration)) {
    if (!isWithin(declaration.parent, run)) return undefined;
    const others = assignmentsIn(context, declaration.getSourceFile()).get(declaration) ?? [];
    return others.length === 0 ? CREATED : others.includes(undefined) ? undefined : allOwners(question, others as ts.Expression[]);
  }
  if (ts.isParameter(declaration)) return ownersOfParameter(question, declaration);
  const given = ts.isBindingElement(declaration) ? ownersOfGiven(question, node) : undefined;
  if (given) return given;
  // `group` in `for (const [name, group] of Object.entries(styles))`
  const styles = ts.isBindingElement(declaration) && isWithin(declaration, run) && !isInGenerator(declaration) ? objectOfEntry(context, declaration) : undefined;
  if (styles) return answerOnce(question, declaration, () => ownersInside(question, styles, node));
  // `rest` in `const { name, ...rest } = item` is a new object.
  if (ts.isBindingElement(declaration) && declaration.dotDotDotToken && ts.isIdentifier(declaration.name) && isWithin(declaration, run)) {
    const assigned = assignmentsIn(context, declaration.getSourceFile()).get(declaration) ?? [];
    return assigned.length === 0 && !isInGenerator(declaration) ? CREATED : undefined;
  }
  if (!ts.isVariableDeclaration(declaration) || !isWithin(declaration, run) || isInGenerator(declaration)) return undefined;
  if (ts.isForOfStatement(declaration.parent.parent)) return ownersInside(question, declaration.parent.parent.expression, node);
  // Everything that uses the variable has the same answer. Without this, `text = trim(text)` a few times would take forever.
  return answerOnce(question, declaration, () => {
    const values = valuesOf(context, node, declaration);
    return values && allOwners(question, values);
  });
};

/**
 * The object that a variable was set to by an argument that goes before, which
 * is how bundlers write a CommonJS module: `run((mod = { exports: {} }).exports, mod)`.
 */
const assignedJustBefore = ({ checker }: Context, node: ts.Identifier, declaration: ts.Declaration): ts.ObjectLiteralExpression | undefined => {
  const { parent: call } = node;
  if (!ts.isCallExpression(call)) return undefined;
  const before = call.arguments.slice(0, Math.max(0, call.arguments.indexOf(node)));
  // Nothing may set it to something else after that.
  const isSet = (part: ts.Node): boolean => assignmentTargets(part).some((target) => ts.isIdentifier(unwrap(target)) && unwrap(target).getText() === node.text) || (ts.forEachChild(part, isSet) ?? false);
  if (before.filter(isSet).length !== 1 || !before.every(isPlainArgument)) return undefined;
  for (const argument of before) {
    let part = unwrap(argument);
    while (ts.isPropertyAccessExpression(part)) part = unwrap(part.expression);
    if (!ts.isBinaryExpression(part) || part.operatorToken.kind !== ts.SyntaxKind.EqualsToken) continue;
    const [target, value] = [unwrap(part.left), unwrap(part.right)];
    if (ts.isIdentifier(target) && symbolOf(checker, target)?.valueDeclaration === declaration && ts.isObjectLiteralExpression(value)) return value;
  }
  return undefined;
};

/**
 * Whether no code can run for this argument. Besides calls, there are getters,
 * setters, `toString` and iterators, so only what is written here is accepted:
 * `(mod = { exports: {} }).exports`, names, fixed values and functions.
 */
const isPlainArgument = (argument: ts.Expression): boolean => {
  const node = unwrap(argument);
  if (ts.isIdentifier(node) || ts.isLiteralExpression(node) || isFunctionLiteral(node)) return true;
  if (node.kind === ts.SyntaxKind.ThisKeyword || node.kind === ts.SyntaxKind.NullKeyword || node.kind === ts.SyntaxKind.TrueKeyword || node.kind === ts.SyntaxKind.FalseKeyword) return true;
  if (ts.isVoidExpression(node)) return isPlainArgument(node.expression);
  if (ts.isArrayLiteralExpression(node)) return node.elements.every(isPlainArgument);
  if (ts.isObjectLiteralExpression(node)) {
    return node.properties.every((property) => {
      if (!property.name || ts.isComputedPropertyName(property.name) || property.name.text === "__proto__") return false;
      return ts.isShorthandPropertyAssignment(property) || ts.isMethodDeclaration(property) || (ts.isPropertyAssignment(property) && isPlainArgument(property.initializer));
    });
  }
  if (ts.isBinaryExpression(node)) return node.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isIdentifier(unwrap(node.left)) && isPlainArgument(node.right);
  // A property of an object that is written right here, which has no getters.
  if (!ts.isPropertyAccessExpression(node)) return false;
  const object = unwrap(node.expression);
  return ts.isBinaryExpression(object) && ts.isObjectLiteralExpression(unwrap(object.right)) && isPlainArgument(object);
};

const ownersOfParameter = (question: Question, parameter: ts.ParameterDeclaration): Owners => {
  const { context, run } = question;
  const assigned = assignmentsIn(context, parameter.getSourceFile()).get(parameter) ?? [];
  if (assigned.includes(undefined) || !ts.isIdentifier(parameter.name)) return undefined;
  const others = [...(assigned as ts.Expression[]), ...(parameter.initializer ? [parameter.initializer] : [])];

  const own = ((): Owners => {
    // `(function (Action) { ... })(Action || (Action = {}))`
    const call = callInPlace(parameter.parent);
    if (call && parameter.parent !== run) {
      const index = parameter.parent.parameters.indexOf(parameter);
      if (parameter.dotDotDotToken) return CREATED;
      const passed = call.arguments.slice(0, index + 1);
      if (passed.some(ts.isSpreadElement)) return undefined;
      // Without an argument, there is no object to change.
      return passed[index] ? owners(question, passed[index]) : CREATED;
    }
    const { parent } = parameter.parent;
    const isResult = parameter.parent.parameters[0] === parameter && ts.isCallExpression(parent) && parent.arguments[0] === parameter.parent;
    const results = isResult ? resultsOfReduce(context, parent) : undefined;
    if (results) return allOwners(question, results);
    const list = listOfCallback(context, parameter);
    if (list) return ownersInside(question, list, parameter.name);
    const given = ownersOfGiven(question, parameter.name);
    if (given) return given;
    const passed = passedByWrapper(context, parameter);
    if (passed && parameter.parent !== run) return allOwners(question, passed);
    // A rest parameter is a new list.
    return parameter.dotDotDotToken ? CREATED : new Set([parameter]);
  })();
  if (!own || others.length === 0) return own;
  const rest = allOwners(question, others);
  return rest && new Set([...own, ...rest]);
};

/** Whether this is a parameter of a function, or something inside of it: `api.items` in `(api) => ...`. */
const isPartOfParameter = ({ checker }: Context, expression: ts.Expression, run: Run): boolean => {
  let node = unwrap(expression);
  while (isPropertyOrElement(node)) node = unwrap(node.expression);
  const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  const whole = declaration && ts.isBindingElement(declaration) ? ts.walkUpBindingElementsAndPatterns(declaration) : declaration;
  return whole !== undefined && ts.isParameter(whole) && whole.parent === run;
};

/** For something that a described function gives: its entry can say whose object it is. */
const ownersOfGiven = ({ context, env, ...question }: Question, node: ts.Expression): Owners => {
  const all = new Set<Source>();
  const { run } = question;
  for (const item of givenFor(context, node, env) ?? [undefined]) {
    if (typeof item !== "object" || !("given" in item)) return undefined;
    // What this run did not ask for or get itself is not its own.
    const isCalledHere = isWithin(item.call, run);
    if (!isCalledHere && !isPartOfParameter(context, node, run)) return undefined;
    const { given } = item;
    if (given === "new" || given === "primitive" || (typeof given === "object" && given.new)) continue;
    if (!isCalledHere || typeof given !== "object" || given.param === undefined) return undefined;
    for (const argument of argumentsGiven(item, [given.param])) {
      const found = argument && owners({ ...question, context: item.context, env: item.env }, argument);
      if (!found) return undefined;
      for (const source of found) all.add(source);
    }
  }
  return all;
};

/**
 * What a function gets from the wrapper that it is passed to, as `exports` in
 * `(function (factory) { factory({}); })(function (exports) { ... })`. Only if
 * the wrapper does nothing else with it than calling it.
 */
const passedByWrapper = (context: Context, parameter: ts.ParameterDeclaration): ts.Expression[] | undefined => {
  const { parent: call } = parameter.parent;
  if (!isFunctionLiteral(parameter.parent) || parameter.dotDotDotToken || !ts.isCallExpression(call) || call.arguments.some(ts.isSpreadElement)) return undefined;
  const wrapper = unwrap(call.expression);
  const to = isFunctionLiteral(wrapper) && callInPlace(wrapper) === call ? wrapper.parameters[call.arguments.indexOf(parameter.parent as ts.Expression)] : undefined;
  if (!to || to.dotDotDotToken || to.initializer || !ts.isIdentifier(to.name) || usesArguments(to.parent)) return undefined;
  const index = parameter.parent.parameters.indexOf(parameter);
  const passed: ts.Expression[] = [];
  for (const reference of referencesTo(context, to)) {
    if (reference === to.name) continue;
    const { parent } = reference;
    if (!ts.isCallExpression(parent) || parent.expression !== reference || parent.arguments.slice(0, index + 1).some(ts.isSpreadElement)) return undefined;
    // Without an argument, there is no object to change.
    if (parent.arguments[index]) passed.push(parent.arguments[index]);
  }
  return passed;
};

/**
 * What a call of `reduce` can give, and what its callback gets as its first
 * argument. Without a first value, that starts as an item of the list.
 */
const resultsOfReduce = (context: Context, call: ts.CallExpression): ts.Expression[] | undefined => {
  const [callback] = call.arguments;
  if (!callback || !isFunctionLiteral(callback) || isDeferred(callback) || call.arguments.length !== 2) return undefined;
  const callee = directCallee(context, call);
  if (!callee || !isStandardLibrary(context.program, callee) || !/^(Readonly)?Array\.reduce(Right)?$/.test(nameOf(context.checker, callee))) return undefined;
  return [call.arguments[1]!, ...returnedBy(callback)];
};

/** The call in `(function () { ... })()`. */
export const callInPlace = (node: ts.Node): ts.CallExpression | undefined => {
  if (!isFunctionLiteral(node)) return undefined;
  let expression: ts.Node = node;
  while (ts.isExpression(expression.parent) && unwrap(expression.parent) === node) expression = expression.parent;
  const { parent } = expression;
  return ts.isCallExpression(parent) && parent.expression === expression ? parent : undefined;
};

const ownersOfResult = (question: Question, call: ts.CallExpression): Owners => {
  const { context, run } = question;
  const { program, checker } = context;
  const callee = directCallee(context, call);
  if (callee && !bodyOf(callee)) return ownersOfBuiltin(question, call, builtinIn(context, call, callee));
  // What a function creates and returns was created during this run too.
  const { targets } = calleeOf(context, call, question.env);
  const method = unwrap(call.expression);
  if (targets.length > 0 && targets.every(({ kind }) => kind === "data") && ts.isPropertyAccessExpression(method)) {
    return GIVES_NEW.test(method.name.text) ? CREATED : GIVES_ITSELF.test(method.name.text) ? owners(question, method.expression) : undefined;
  }
  const all = new Set<Source>();
  for (const target of targets) {
    if (target.kind !== "function") return undefined;
    const { declaration } = target;
    // What `f.bind(null, box)` was given is not among the arguments of the call.
    if (target.isBound || !bodyOf(declaration) || ts.isConstructorDeclaration(declaration)) return undefined;
    // Each call of a generator function gives a new iterator.
    if ("asteriskToken" in declaration && declaration.asteriskToken) continue;
    if (isDeferred(declaration)) return undefined;
    const returned = returnedBy(declaration);
    // Without a result, there is no object to change.
    if (returned.length === 0) continue;
    // Something that is called where it is written can use what is around it.
    const inner = callInPlace(declaration) === call ? run : declaration;
    const found = allOwners({ ...question, context: context.contextOf(declaration.getSourceFile()), run: inner, env: inner === run ? question.env : undefined }, returned);
    if (!found) return undefined;
    for (const parameter of found) {
      if (parameter === declaration) {
        const receiver = objectOfCall(call);
        const own = receiver ? owners(question, receiver) : undefined;
        if (!own) return undefined;
        for (const other of own) all.add(other);
        continue;
      }
      const index = ts.isParameter(parameter) ? declaration.parameters.indexOf(parameter) : -1;
      if (index < 0) {
        if (inner !== run) return undefined;
        all.add(parameter);
        continue;
      }
      const passed = passedAt(call, index)?.filter((argument) => !isPrimitive(checker, argument));
      const own = passed && (passed.length === 0 ? CREATED : allOwners(question, passed));
      if (!own) return undefined;
      for (const other of own) all.add(other);
    }
  }
  return targets.length > 0 ? all : undefined;
};

/** What `new C()` gives is new, unless the constructor returns something else. */
const ownersOfInstance = (question: Question, node: ts.NewExpression): Owners => {
  const { context } = question;
  const [target] = calleeOf(context, node).targets;
  if (target?.kind !== "function") return CREATED;
  const { declaration } = target;
  if (bodyOf(declaration)) return returnedBy(declaration).every((value) => isPrimitive(context.checker, value)) ? CREATED : undefined;
  // `new Uint8Array(buffer)` is a window on the buffer.
  const returns = builtinIn(context, node, declaration)?.returns;
  const [first] = argumentsOf(node);
  // `new Object(box)` is `box` itself.
  const isWindow = returns === "inside" || returns === 0;
  return isWindow && first ? owners(question, first) : CREATED;
};

const ownersOfBuiltin = (question: Question, call: ts.CallExpression, builtin: Builtin | undefined): Owners => {
  const { context } = question;
  const returns = builtin?.returns;
  if (returns === "new" || returns === "primitive") return CREATED;
  if (returns === "this" || typeof returns === "number") {
    const [object] = objectsAt(call, [returns]);
    return object && owners(question, object);
  }
  const receiver = isIndirect(call) ? undefined : receiverOf(call);
  if (returns === "inside" && receiver) {
    return /\.subarray$/.test(builtin!.name) ? owners(question, receiver) : ownersInside(question, receiver, call);
  }
  const results = resultsOfReduce(context, call);
  return results && allOwners(question, results);
};

const ownersOfProperty = (question: Question, node: ts.PropertyAccessExpression | ts.ElementAccessExpression): Owners => {
  const given = ownersOfGiven(question, node);
  if (given) return given;
  if (ts.isPropertyAccessExpression(node)) {
    if (ts.isPrivateIdentifier(node.name)) return holdsOwnObject(question.context, node.name) ? owners(question, node.expression) : undefined;
    return ownersInside(question, node.expression, node, node.name.text) ?? (alwaysHoldsOwnObject(question.context, node) ? owners(question, node.expression) : undefined);
  }
  const key = node.argumentExpression;
  if (ts.isStringLiteralLike(key)) return ownersInside(question, node.expression, node, key.text);
  return ownersInside(question, node.expression, node, key);
};

/**
 * Whether a field such as `#items` always holds an object that was created for
 * it, so that it belongs to whoever has the instance. No code outside the class
 * can assign to it.
 */
const holdsOwnObject = (context: Context, name: ts.PrivateIdentifier): boolean => {
  const field = context.checker.getSymbolAtLocation(name)?.valueDeclaration;
  if (!field || !ts.isPropertyDeclaration(field)) return false;
  const isNew = (value: ts.Expression, at: ts.Node): boolean => {
    const run = ts.findAncestor(at, ts.isFunctionLike) ?? at.getSourceFile();
    const found = ownersOf(context, run, value);
    return isPrimitive(context.checker, value) || found?.size === 0;
  };
  if (field.initializer && !(isNew(field.initializer, field) && !isShared(field.initializer))) return false;
  const visit = (node: ts.Node): boolean => {
    for (const target of assignmentTargets(node).map(unwrap)) {
      if (!ts.isPropertyAccessExpression(target) || !ts.isPrivateIdentifier(target.name) || target.name.text !== name.text) continue;
      const isPlain = ts.isBinaryExpression(node) && unwrap(node.left) === target;
      if (!isPlain || !isNew(node.right, node) || isShared(node.right)) return true;
    }
    return ts.forEachChild(node, visit) ?? false;
  };
  return !visit(field.parent);
};

/**
 * The same for a property that everything can use, such as `items` in
 * `class Registry { items = []; add(item) { this.items.push(item); } }`. For
 * that, every object with an `items` has to get a new one, in the whole program.
 */
const alwaysHoldsOwnObject = (context: Context, node: ts.PropertyAccessExpression): boolean => {
  const property = context.checker.getSymbolAtLocation(node.name);
  const isKnown = property?.declarations?.length && property.declarations.every((declaration) => !declaration.getSourceFile().isDeclarationFile && (ts.isPropertyDeclaration(declaration) || ts.isPropertyAssignment(declaration) || ts.isPropertyAccessExpression(declaration) || ts.isBinaryExpression(declaration)));
  if (!isKnown || isInherited(node.name.text)) return false;
  const known = ownObjects.get(property) ?? findOwnObject(context, node.name.text);
  ownObjects.set(property, known);
  return known;
};

const ownObjects = new WeakMap<ts.Symbol, boolean>();

const findOwnObject = (context: Context, name: string): boolean => {
  const values = valuesUnder(context, name);
  return values !== undefined && values.length > 0 && values.every((value) => isPrimitive(context.checker, value) || (!isShared(value) && ownersOf(context.contextOf(value.getSourceFile()), ts.findAncestor(value.parent, ts.isFunctionLike) ?? value.getSourceFile(), value)?.size === 0));
};

/** Whether a value has a name, by which more than one instance could get it. */
const isShared = (value: ts.Expression): boolean => {
  const node = unwrap(value);
  return !(ts.isArrayLiteralExpression(node) || ts.isObjectLiteralExpression(node) || ts.isNewExpression(node) || ts.isLiteralExpression(node));
};

const givingExports = new WeakMap<ts.SourceFile, boolean>();

/** Whether a function can change the exports with `this`, as after `exports.start()`. */
const givesExportsAsThis = (file: ts.SourceFile): boolean => {
  let known = givingExports.get(file);
  if (known === undefined) {
    let isCalled = false;
    let hasThis = false;
    const visit = (node: ts.Node): void => {
      hasThis ||= node.kind === ts.SyntaxKind.ThisKeyword;
      if (ts.isCallExpression(node)) {
        const callee = unwrap(node.expression);
        isCalled ||= isPropertyOrElement(callee) && isExports(unwrap(callee.expression));
      }
      ts.forEachChild(node, visit);
    };
    visit(file);
    known = isCalled && hasThis;
    givingExports.set(file, known);
  }
  return known;
};

/**
 * Whether what is inside an object is new too: with a name, that property, and
 * otherwise any of them. This needs to know everything that was ever put in the
 * object, so it only works for a variable that is used in simple ways.
 */
const ownersInside = (question: Question, object: ts.Expression, at: ts.Node, key?: string | ts.Expression): Owners => {
  const { context, run } = question;
  const { checker } = context;
  const variable = unwrap(object);
  // `exports.Dates || (exports.Dates = {})`
  if (isExports(variable) && typeof key === "string" && run === variable.getSourceFile() && !sharesExports(run)) {
    const values = exportedBy(run).get(key);
    // `[exports.Dates] = given` and `exports.Dates ||= given` leave the target itself, which tells nothing.
    const isClear = values?.every((value) => !(ts.isPropertyAccessExpression(value) && isExports(unwrap(value.expression)) && value.name.text === key));
    return values && isClear && !givesExportsAsThis(run) ? allOwners(question, values) : undefined;
  }
  // `(mod = { exports: {} }).exports`
  const literal = ts.isBinaryExpression(variable) && variable.operatorToken.kind === ts.SyntaxKind.EqualsToken ? unwrap(variable.right) : undefined;
  if (literal && ts.isObjectLiteralExpression(literal) && typeof key === "string") {
    const contents = contentsOf(literal, key);
    return contents && allOwners(question, contents);
  }
  // `for (const group of Object.values(styles))`
  if (key === undefined && isListOf(context, variable, "values")) return ownersInside(question, variable.arguments[0]!, at);
  if (isPropertyOrElement(variable) && typeof key === "string") return ownersInPath(question, variable, at, key);
  if (!ts.isIdentifier(variable)) return undefined;
  const declaration = symbolOf(checker, variable)?.valueDeclaration;
  // The prototype of a function that is passed belongs to it, and so to whoever has the function.
  if (key === "prototype" && declaration && ts.isParameter(declaration) && isWithin(declaration, run) && givesNewPrototypes(context, true) && (declaration.parent === run || getsOwnFunctions(context, declaration))) return owners(question, variable);
  if (!declaration || !isWithin(declaration, run)) return undefined;
  if (ts.isParameter(declaration) && typeof key === "string" && ts.isExpression(at)) {
    const set = setBefore(context, at, declaration, key);
    if (set) return owners(question, set);
  }
  if (ts.isParameter(declaration) && typeof key === "object" && isIndex(checker, key) && getsNewObjects(context, declaration)) return CREATED;

  const name = typeof key === "string" ? key : undefined;
  if (name === "prototype") {
    const own = ownersOfPrototype(question, variable, declaration);
    if (own) return own;
  }
  const isFunction = ts.isFunctionDeclaration(declaration) || ts.isClassDeclaration(declaration);
  const created = isFunction ? [declaration] : ts.isVariableDeclaration(declaration) ? valuesOf(context, variable, declaration)?.map((value) => justStored(context, value, declaration, at) ?? unwrap(value)) : undefined;
  if (!created || created.length === 0) return undefined;

  // What every object has is not in what was put in this one.
  if (name !== undefined && name !== "prototype" && isInherited(name) && created.some((value) => !contentsOf(value, name)?.length)) return undefined;
  const values: ts.Expression[] = [];
  let isPrototype = false;
  let isNewRecord = false;
  for (const value of created) {
    if (ts.isFunctionLike(value) || ts.isClassLike(value)) {
      if (name === undefined || (ts.isClassLike(value) && mayHaveStatic(value, name))) return undefined;
      isPrototype ||= name === "prototype" && !ts.isArrowFunction(value);
      continue;
    }
    if (name === "prototype" && ts.isCallExpression(value) && givesFunction(question, value)) {
      isPrototype = true;
      continue;
    }
    // `object["__proto__"]` is an object that everything shares.
    if (key !== undefined && typeof key !== "string" && !isSafeKey(context, key) && !isWithoutPrototype(value)) return undefined;
    const record = ts.isCallExpression(value) ? recordMadeBy(question, value) : undefined;
    const contents = contentsOf(record ?? value, name);
    if (!contents) return undefined;
    // What another function made for it only counts if it is new.
    if (record && !contents.every((content) => isPrimitive(checker, content) || isNewIn(question, record, content))) return undefined;
    isNewRecord ||= record !== undefined;
    if (!record) values.push(...contents);
  }

  for (const reference of referencesTo(context, declaration)) {
    if (run === reference.getSourceFile() && isOnlyExported(context, reference)) continue;
    const written = writtenBy(context, reference);
    if (written === "nothing") continue;
    if (isLater(context, reference, at, run, declaration)) continue;
    if (written === "unknown") return undefined;
    for (const write of written) {
      // `delete box.items` can uncover what it inherits.
      if (write.name === "__proto__") return undefined;
      if (write.name !== undefined && name !== undefined && write.name !== name) continue;
      if (write.isNewFunction) continue;
      if (!write.value) return undefined;
      if (!isPrimitive(checker, write.value)) values.push(write.value);
    }
  }
  if (values.length === 0) return isPrototype || isNewRecord ? CREATED : undefined;
  return allOwners(question, values);
};

/**
 * What was put there by a statement that goes before, with nothing in between that
 * could put something else there: `module.exports = Box; module.exports.Box = Box;`.
 */
const setBefore = (context: Context, place: ts.Expression, declaration: ts.Declaration, key: string): ts.Expression | undefined => {
  const { checker } = context;
  const isPlace = (expression: ts.Expression): boolean => {
    const node = unwrap(expression);
    return isPropertyOrElement(node) && accessedName(checker, node) === key && ts.isIdentifier(unwrap(node.expression)) && symbolOf(checker, unwrap(node.expression) as ts.Identifier)?.valueDeclaration === declaration;
  };
  const isHarmless = (value: ts.Expression): boolean => {
    const node = unwrap(value);
    return ts.isIdentifier(node) || isPrimitive(checker, node) && ts.isLiteralExpression(node) || isFunctionLiteral(node) || (ts.isObjectLiteralExpression(node) && node.properties.length === 0);
  };
  const assignmentIn = (statement: ts.Statement): ts.BinaryExpression | undefined => {
    const node = ts.isExpressionStatement(statement) ? unwrap(statement.expression) : undefined;
    return node && ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken && isHarmless(node.right) ? node : undefined;
  };
  // `module.exports.Box = Box`
  const isPart = (assignment: ts.BinaryExpression): boolean => ts.isPropertyAccessExpression(assignment.left) && isPlace(assignment.left.expression);
  const statement = ts.findAncestor(place, ts.isStatement);
  const block = statement?.parent;
  const own = statement && assignmentIn(statement);
  if (!block || !(ts.isBlock(block) || ts.isSourceFile(block)) || !own || !isPart(own) || unwrap((own.left as ts.PropertyAccessExpression).expression) !== unwrap(place) || !isPlainProperty(context, key)) return undefined;
  for (let index = block.statements.indexOf(statement) - 1; index >= 0; index--) {
    const before = block.statements[index]!;
    if (ts.isFunctionDeclaration(before)) continue;
    const assignment = assignmentIn(before);
    if (assignment && isPlace(assignment.left)) return assignment.right;
    if (!assignment || !isPart(assignment)) return undefined;
  }
  return undefined;
};

/** `["to", "rgb"]` with `colors` for `colors.to.rgb`. */
const pathOf = (checker: ts.TypeChecker, expression: ts.Expression): { root: ts.Identifier; path: string[] } | undefined => {
  const node = unwrap(expression);
  if (ts.isIdentifier(node)) return { root: node, path: [] };
  const name = isPropertyOrElement(node) ? accessedName(checker, node) : undefined;
  const before = name === undefined ? undefined : pathOf(checker, (node as ts.PropertyAccessExpression).expression);
  return before && { root: before.root, path: [...before.path, name!] };
};

/**
 * The same for an object inside of a variable: whose `colors.to.rgb` is. All
 * objects on the way have to be written in place, so that they have no other
 * name, and nothing else may get hold of them.
 */
const ownersInPath = (question: Question, object: ts.Expression, at: ts.Node, key: string): Owners => {
  const { context, run } = question;
  const { root, path } = pathOf(context.checker, object) ?? {};
  const declaration = root && symbolOf(context.checker, root)?.valueDeclaration;
  if (!root || !path || !declaration || !ts.isVariableDeclaration(declaration) || !isWithin(declaration, run) || isInGenerator(declaration)) return undefined;
  let holders = valuesOf(context, root, declaration)?.map(unwrap);
  const references = referencesTo(context, declaration).filter((reference) => !(run === reference.getSourceFile() && isOnlyExported(context, reference)) && !isLater(context, reference, at, run, declaration));
  for (const [depth, name] of [...path, key].entries()) {
    if (!holders?.length) return undefined;
    const isLast = depth === path.length;
    const values: ts.Expression[] = [];
    let isPrototype = false;
    for (const holder of holders) {
      if (isFunctionLiteral(holder) || ts.isClassExpression(holder)) {
        if (ts.isClassExpression(holder) && mayHaveStatic(holder, name)) return undefined;
        isPrototype ||= name === "prototype" && !ts.isArrowFunction(holder);
        if (isInherited(name) && !(isPrototype && isLast)) return undefined;
        continue;
      }
      const contents = ts.isObjectLiteralExpression(holder) ? contentsOf(holder, name) : undefined;
      if (!contents || (isInherited(name) && contents.length === 0)) return undefined;
      values.push(...contents);
    }
    for (const reference of references) {
      const written = writtenInPath(context, reference, path.slice(0, depth), name);
      if (!written) return undefined;
      values.push(...written);
    }
    const objects = values.filter((value) => !isPrimitive(context.checker, value));
    if (isLast) return objects.length > 0 ? allOwners(question, objects) : isPrototype ? CREATED : undefined;
    holders = objects.map(unwrap);
  }
  return undefined;
};

/** What the use of a variable puts in `name` of the object at a path in there, or undefined if that is not clear. */
const writtenInPath = (context: Context, reference: ts.Identifier, path: readonly string[], name: string): ts.Expression[] | undefined => {
  let node: ts.Expression = reference;
  for (const step of path) {
    while (ts.isExpression(node.parent) && unwrap(node.parent) === unwrap(node)) node = node.parent;
    const { parent } = node;
    // Its own declaration, and `typeof colors`.
    if (ts.isVariableDeclaration(parent) && parent.name === node) return [];
    if (!isPropertyOrElement(parent) || parent.expression !== node) return ts.isTypeOfExpression(parent) ? [] : undefined;
    const found = accessedName(context.checker, parent);
    if (found === undefined) return undefined;
    // `colors.reset()` gets all of `colors` as `this`.
    if (isCalled(parent) && writtenBy(context, node) !== "nothing") return undefined;
    if (found !== step) return [];
    // What is written there is looked at as a value of its own.
    if (assignmentTargets(parent.parent).some((target) => unwrap(target) === parent)) return [];
    node = parent;
  }
  const written = writtenBy(context, node);
  if (written === "nothing") return [];
  if (written === "unknown") return undefined;
  const values: ts.Expression[] = [];
  for (const write of written) {
    if (write.isNewFunction || (write.name !== undefined && write.name !== name)) continue;
    if (!write.value) return undefined;
    values.push(write.value);
  }
  return values;
};

/** `Object.entries(object)` or `Object.values(object)` */
const isListOf = (context: Context, node: ts.Node, name: "entries" | "values"): node is ts.CallExpression => {
  if (!ts.isCallExpression(node) || node.arguments.length !== 1 || ts.isSpreadElement(node.arguments[0]!) || isIndirect(node)) return false;
  const callee = directCallee(context, node);
  return callee !== undefined && builtinIn(context, node, callee)?.name === `ObjectConstructor.${name}`;
};

/** The object of which this is one of the values, in a loop over its entries. */
const objectOfEntry = (context: Context, element: ts.BindingElement): ts.Expression | undefined => {
  const pattern = element.parent;
  const variable = pattern.parent;
  if (!ts.isArrayBindingPattern(pattern) || pattern.elements[1] !== element || element.dotDotDotToken || element.initializer || !ts.isIdentifier(element.name)) return undefined;
  if (!ts.isVariableDeclaration(variable) || !ts.isForOfStatement(variable.parent.parent)) return undefined;
  const list = unwrap(variable.parent.parent.expression);
  if (!isListOf(context, list, "entries") || (assignmentsIn(context, element.getSourceFile()).get(element) ?? []).length > 0) return undefined;
  // `var` could declare it twice.
  return symbolOf(context.checker, element.name)?.declarations?.length === 1 ? list.arguments[0] : undefined;
};

/**
 * Whether this only exports a variable. During the import of a module, other
 * modules can change what it exports, but then that is a side effect of theirs.
 */
const isOnlyExported = ({ checker }: Context, reference: ts.Identifier): boolean => {
  if (!ts.isExportSpecifier(reference.parent) && !(ts.isExportAssignment(reference.parent) && !reference.parent.isExportEquals)) return false;
  const file = reference.getSourceFile();
  // A module can import itself.
  return !file.statements.some((statement) => ts.isImportDeclaration(statement) && checker.getSymbolAtLocation(statement.moduleSpecifier)?.valueDeclaration === file);
};

/**
 * The same for the prototype of a function or class, which is created together
 * with it. A function can also be the result of a call around it, as in
 * `const Box = (function () { function Box() {} return Box; })()`.
 */
const ownersOfPrototype = (question: Question, variable: ts.Identifier, declaration: ts.Declaration): Owners => {
  const { context, run } = question;
  const names = new Set<ts.Declaration>([declaration]);
  const values: ts.Expression[] = [];
  for (const name of names) {
    if (!isWithin(name, run)) return undefined;
    if (ts.isVariableDeclaration(name)) {
      const created = valuesOf(context, name === declaration ? variable : (name.name as ts.Identifier), name)?.map(unwrap);
      if (!created?.length) return undefined;
      for (const value of created) {
        if (ts.isFunctionExpression(value) || ts.isClassExpression(value)) continue;
        const inner = createdInPlace(context, value);
        if (!inner) return undefined;
        names.add(inner);
      }
    } else if (ts.isClassDeclaration(name) || ts.isFunctionDeclaration(name)) {
      if (ts.isClassDeclaration(name) && name.members.some((member) => isStaticNamed(member, "prototype"))) return undefined;
    } else return undefined;
    for (const reference of referencesTo(context, name)) {
      const written = writtenBy(context, reference);
      if (written === "nothing") continue;
      if (written === "unknown") {
        // Under another name, the function can get another prototype, but not one from outside.
        if (isPassedToUnread(context, reference) || !givesNewPrototypes(context)) return undefined;
        continue;
      }
      for (const write of written) {
        if (write.name !== undefined && write.name !== "prototype") continue;
        if (!write.value) return undefined;
        if (!isPrimitive(context.checker, write.value)) values.push(write.value);
      }
    }
  }
  return values.length > 0 ? allOwners(question, values) : CREATED;
};

/** What `(a, b)` gives, which is how minified code writes several statements. */
const lastOf = (expression: ts.Expression): ts.Expression => {
  const node = unwrap(expression);
  return ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.CommaToken ? lastOf(node.right) : node;
};

/** Whether a call gives a function that is written where it is returned, so that it comes with a prototype of its own. */
const givesFunction = ({ context, env }: Question, call: ts.CallExpression): boolean => {
  const { targets } = calleeOf(context, call, env);
  const isMeant = (value: ts.Expression): boolean => ts.isFunctionExpression(unwrap(value));
  const isKnown = targets.every((target) => {
    const returned = target.kind === "function" && bodyOf(target.declaration) && !isDeferred(target.declaration) ? returnedBy(target.declaration) : [];
    return returned.length > 0 && returned.every(isMeant);
  });
  return targets.length > 0 && isKnown && givesNewPrototypes(context);
};

/** The function or class that a call creates and gives back, if the function that is called is written in place. */
const createdInPlace = (context: Context, value: ts.Expression): ts.Declaration | undefined => {
  const literal = ts.isCallExpression(value) ? unwrap(value.expression) : undefined;
  if (!literal || !isFunctionLiteral(literal) || isDeferred(literal)) return undefined;
  const [returned, ...others] = returnedBy(literal).map(lastOf);
  const declaration = returned && others.length === 0 && ts.isIdentifier(returned) ? symbolOf(context.checker, returned)?.valueDeclaration : undefined;
  return declaration && isWithin(declaration, literal) ? declaration : undefined;
};

/** Whether a function is passed to one that cannot be read, but that is known otherwise. */
const isPassedToUnread = (context: Context, reference: ts.Identifier): boolean => {
  const { parent } = reference;
  if (!(ts.isCallExpression(parent) || ts.isNewExpression(parent)) || !argumentsOf(parent).includes(reference)) return false;
  return calleeOf(context, parent).targets.some((target) => target.kind !== "parameter" && (target.kind !== "function" || !bodyOf(target.declaration)));
};

const newPrototypes = { byOtherName: new WeakMap<ts.Program, boolean>(), byAnyName: new WeakMap<ts.Program, boolean>() };

/**
 * Whether every prototype that the code gives to a function under another name
 * is a new object, as in `child.prototype = Object.create(parent.prototype)`.
 * With `byAnyName`, also those that it gives to a function under its own name.
 */
export const givesNewPrototypes = (context: Context, byAnyName = false): boolean => {
  const { program } = context;
  const known = byAnyName ? newPrototypes.byAnyName : newPrototypes.byOtherName;
  let isNew = known.get(program);
  if (isNew !== undefined) return isNew;
  // If this depends on itself, assume the worst.
  known.set(program, false);
  const isFunctionName = (node: ts.Expression): boolean => {
    const declaration = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
    return declaration !== undefined && (ts.isFunctionDeclaration(declaration) || ts.isClassDeclaration(declaration));
  };
  const isOther = (node: ts.Node): boolean => {
    // `{ prototype: ... }`, or `"prototype"` as the name of what is set.
    if (ts.isObjectLiteralElement(node) && node.name && /^["']?prototype["']?$/.test(node.name.getText())) return true;
    if (ts.isStringLiteralLike(node) && node.text === "prototype" && !isCompared(node) && !isLocked(node)) return true;
    return assignmentTargets(node).map(unwrap).some((target) => {
      if (!ts.isPropertyAccessExpression(target) || target.name.text !== "prototype" || (!byAnyName && isFunctionName(unwrap(target.expression)))) return false;
      if (!ts.isBinaryExpression(node) || unwrap(node.left) !== target) return !ts.isDeleteExpression(node);
      if (!byAnyName && isFirstPrototype(context, node.right)) return false;
      const own = ownersOf(context, ts.findAncestor(node, ts.isFunctionLike) ?? node.getSourceFile(), node.right);
      return !(own?.size === 0 || isPrimitive(context.checker, node.right));
    });
  };
  const visit = (node: ts.Node): boolean => isOther(node) || (ts.forEachChild(node, visit) ?? false);
  isNew = !codeFilesOf(program).some((file) => visit(file));
  known.set(program, isNew);
  return isNew;
};

/** Whether this is in `Object.defineProperty(Box, "prototype", { writable: false })`, which leaves the prototype as it is. */
const isLocked = ({ parent }: ts.StringLiteralLike): boolean => {
  const description = ts.isCallExpression(parent) && /\.defineProperty$/.test(parent.expression.getText()) ? parent.arguments[2] : undefined;
  return description !== undefined && ts.isObjectLiteralExpression(description) && description.properties.every(({ name }) => name && ts.isIdentifier(name) && /^(writable|enumerable|configurable)$/.test(name.text));
};

/** Whether this is `Box.prototype`, or a variable for it, and `Box` still has the prototype that it was created with. */
const isFirstPrototype = (context: Context, expression: ts.Expression): boolean => {
  const { checker } = context;
  const valueOf = (node: ts.Expression): ts.Expression | undefined => {
    const variable = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
    if (!variable || !ts.isVariableDeclaration(variable) || !ts.isIdentifier(variable.name)) return undefined;
    const [value, ...others] = valuesOf(context, variable.name, variable) ?? [];
    return others.length === 0 && value ? unwrap(value) : undefined;
  };
  const node = unwrap(expression);
  const prototype = ts.isIdentifier(node) ? valueOf(node) : node;
  if (!prototype || !ts.isPropertyAccessExpression(prototype) || prototype.name.text !== "prototype") return false;
  const owner = unwrap(prototype.expression);
  if (!ts.isIdentifier(owner)) return false;
  // What can set another one: all names that the function has are followed.
  const names: ts.Declaration[] = [];
  for (let declaration = symbolOf(checker, owner)?.valueDeclaration; declaration; ) {
    names.push(declaration);
    if (ts.isFunctionDeclaration(declaration) || ts.isClassDeclaration(declaration)) break;
    const value = ts.isVariableDeclaration(declaration) && ts.isIdentifier(declaration.name) ? valueOf(declaration.name) : undefined;
    if (value && (ts.isFunctionExpression(value) || ts.isClassExpression(value))) break;
    declaration = value && createdInPlace(context, value);
    if (!declaration || names.includes(declaration)) return false;
  }
  return (
    names.length > 0 &&
    names.every((name) => {
      if (name.getSourceFile().isDeclarationFile || (ts.isClassLike(name) && name.members.some((member) => isStaticNamed(member, "prototype")))) return false;
      return referencesTo(context, name).every((reference) => {
        const written = writtenBy(context, reference);
        if (typeof written === "string") return written === "nothing" || !isPassedToUnread(context, reference);
        return written.every((write) => write.name !== undefined && write.name !== "prototype");
      });
    })
  );
};

/** Whether a text is only compared with others, or a part of a list. */
const isCompared = ({ parent }: ts.Node): boolean =>
  ts.isCaseClause(parent) || ts.isArrayLiteralExpression(parent) || (ts.isBinaryExpression(parent) && /^([!=]==?|in)$/.test(parent.operatorToken.getText()));

/** Whether a class may have a static property that is not assigned to its name, which it can also have from a class that it extends. */
const mayHaveStatic = (declaration: ts.ClassLikeDeclaration, name: string): boolean => {
  if (declaration.members.some((member) => isStaticNamed(member, name))) return true;
  // Each class has its own prototype, which cannot be replaced.
  if (name === "prototype") return false;
  return declaration.members.some(ts.isClassStaticBlockDeclaration) || declaration.heritageClauses?.some(({ token }) => token === ts.SyntaxKind.ExtendsKeyword) === true;
};

const isStaticNamed = (member: ts.ClassElement, name: string): boolean =>
  ts.canHaveModifiers(member) &&
  ts.getModifiers(member)?.some(({ kind }) => kind === ts.SyntaxKind.StaticKeyword) === true &&
  (!member.name || ts.isComputedPropertyName(member.name) || member.name.getText() === name);

/** Whether every object has this, so that it is shared by all of them. */
const isInherited = (name: string): boolean => name === "prototype" || name in Object.prototype || name in Array.prototype || name in Function.prototype;

/** Whether a computed name cannot be that of something that every object has. */
const isSafeKey = (context: Context, key: ts.Expression): boolean => {
  const { checker } = context;
  const isSafe = (type: ts.Type): boolean => {
    if (type.isUnion()) return type.types.every(isSafe);
    if (type.isStringLiteral()) return !isInherited(type.value);
    return (type.flags & (ts.TypeFlags.NumberLike | ts.TypeFlags.ESSymbolLike)) !== 0;
  };
  return isFromForIn(checker, key) || isSafe(checker.getTypeAtLocation(key)) || keysGivenFor(context, key)?.every((name) => !isInherited(name)) === true;
};

type Prototype = object;

/** Whether this is a method of all such objects that changes them or calls something: `push`, or `call` for a function. */
const isInheritedAction = (name: string, prototypes: readonly Prototype[]): boolean =>
  prototypes.some((prototype) => typeof Object.getOwnPropertyDescriptor(prototype, name)?.value === "function") &&
  !/^(at|concat|entries|flat|has.*|includes|indexOf|is.*|join|keys|lastIndexOf|propertyIs.*|slice|to(Reversed|Spliced)|.*String|valueOf|values|with)$/.test(name) &&
  // `Object("text")` and `Array(1)` do nothing.
  !(name === "constructor" && !prototypes.includes(Function.prototype));

/** What an object inherits from, as far as its type tells. */
const prototypesOf = (checker: ts.TypeChecker, type: ts.Type): readonly Prototype[] => {
  if (type.isUnionOrIntersection()) return type.types.flatMap((part) => prototypesOf(checker, part));
  if (!(type.flags & ts.TypeFlags.Object)) return [Object.prototype, Array.prototype, Function.prototype];
  if (checker.isArrayLikeType(type)) return [Object.prototype, Array.prototype];
  return type.getCallSignatures().length > 0 || type.getConstructSignatures().length > 0 ? [Object.prototype, Function.prototype] : [Object.prototype];
};

/**
 * Whether `items[key]` can be something else than what is in there: with the key
 * `push`, it is a method that every list has. If nothing is known about the key,
 * that depends on whether such a name is written anywhere.
 */
export const mayBeInherited = (context: Context, object: ts.Type, key: ts.Expression): boolean => {
  const { checker, program } = context;
  if (isOwnKey(checker, key) || (checker.getTypeAtLocation(key).flags & (ts.TypeFlags.NumberLike | ts.TypeFlags.ESSymbolLike)) !== 0) return false;
  const type = checker.getTypeAtLocation(key);
  const types = type.isUnion() ? type.types : [type];
  const known = types.every((each) => each.isStringLiteral()) ? types.map((each) => (each as ts.StringLiteralType).value) : keysGivenFor(context, key);
  // `{ push: (n) => n }` has its own.
  const isOwn = (name: string): boolean => checker.getPropertyOfType(object, name)?.declarations?.every((declaration) => !isStandardLibrary(program, declaration)) === true;
  const prototypes = prototypesOf(checker, object);
  // A list has numbers as keys. With a text, or something that is put together, this is about something else.
  const isMade = ts.isCallExpression(unwrap(key)) || ts.isTemplateExpression(unwrap(key)) || ts.isBinaryExpression(unwrap(key));
  if (!known && prototypes.length > 1 && (isMade || (type.flags & ts.TypeFlags.StringLike && !(object.flags & ts.TypeFlags.Any)))) return true;
  return (known ?? inheritedNamesIn(program)).some((name) => isInheritedAction(name, prototypes) && !isOwn(name));
};

const inheritedNames = new WeakMap<ts.Program, readonly string[]>();

/** The names of such methods that are written as a text somewhere, and not only to compare something with it. */
const inheritedNamesIn = (program: ts.Program): readonly string[] => {
  const known = inheritedNames.get(program);
  if (known) return known;
  const names = new Set<string>();
  const isName = (node: ts.StringLiteralLike): boolean => (ts.isArrayLiteralExpression(node.parent) || !isCompared(node)) && !(ts.isElementAccessExpression(node.parent) && node.parent.argumentExpression === node);
  const visit = (node: ts.Node): void => {
    // `for (const key in { push: 1 })`
    if (ts.isObjectLiteralElementLike(node) && node.name && ts.isIdentifier(node.name) && isInheritedAction(node.name.text, [Object.prototype, Array.prototype, Function.prototype])) names.add(node.name.text);
    if (ts.isStringLiteralLike(node) && isInheritedAction(node.text, [Object.prototype, Array.prototype, Function.prototype]) && isName(node)) names.add(node.text);
    ts.forEachChild(node, visit);
  };
  for (const file of codeFilesOf(program)) visit(file);
  const found = [...names];
  inheritedNames.set(program, found);
  return found;
};

const givenKeys = new WeakMap<ts.ParameterDeclaration, readonly string[] | undefined>();

/**
 * Every name that a computed one can stand for, if that is a parameter and each
 * call gives a fixed text: `mode` in `define("math", "+")`. That needs to know
 * every call, so the function may not be used for anything but calls.
 */
const keysGivenFor = (context: Context, key: ts.Expression): readonly string[] | undefined => {
  const { checker } = context;
  const node = unwrap(key);
  const constant = constantName(checker, node);
  if (constant !== undefined) return [constant];
  const parameter = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  // `for (const mode of ["math", "text"])`
  if (parameter && ts.isVariableDeclaration(parameter) && ts.isForOfStatement(parameter.parent.parent)) {
    const list = unwrap(parameter.parent.parent.expression);
    const isConst = (ts.getCombinedNodeFlags(parameter) & ts.NodeFlags.Const) !== 0;
    const names = ts.isArrayLiteralExpression(list) && isConst ? list.elements.map((element) => constantName(checker, element)) : [undefined];
    return names.every((name) => name !== undefined) ? names : undefined;
  }
  if (!parameter || !ts.isParameter(parameter)) return undefined;
  if (givenKeys.has(parameter)) return givenKeys.get(parameter);
  // If this depends on itself, it is not known.
  givenKeys.set(parameter, undefined);
  const found = keysPassedTo(context, parameter);
  givenKeys.set(parameter, found);
  return found;
};

/** Whether no other file of the program could import something from this one. */
const isOnlyFile = ({ program }: Context, file: ts.SourceFile): boolean =>
  codeFilesOf(program).every((other) => other === file || other.fileName === `${file.fileName}.entry.js`);

const keysPassedTo = (context: Context, parameter: ts.ParameterDeclaration): readonly string[] | undefined => {
  const keys = new Set<string>();
  // Another file could pass something else, such as `__proto__`.
  for (const argument of argumentsFor(context, parameter, isOnlyFile(context, parameter.getSourceFile())) ?? [undefined]) {
    const given = argument && (argument === "none" ? ["undefined"] : keysGivenFor(context, argument));
    if (!given) return undefined;
    for (const each of given) keys.add(each);
  }
  return [...keys];
};

/**
 * Whether every call passes a new list of new objects, as in
 * `createClass(Box, [{ key: "size", get }])`. Nothing else has those objects.
 */
const getsNewObjects = (context: Context, parameter: ts.ParameterDeclaration, seen: readonly ts.Node[] = []): boolean => {
  if (seen.includes(parameter)) return true;
  const isNew = (value: ts.Expression): boolean => {
    const node = unwrap(value);
    if (ts.isArrayLiteralExpression(node)) return node.elements.every((element) => ts.isObjectLiteralExpression(unwrap(element)));
    if (isPrimitive(context.checker, node)) return true;
    const declaration = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
    return declaration !== undefined && ts.isParameter(declaration) && getsNewObjects(context, declaration, [...seen, parameter]);
  };
  // Another module could pass something else, and this function could put something else in the list.
  return isOnlyListed(context, parameter) && argumentsFor(context, parameter, false)?.every((argument) => argument === "none" || isNew(argument)) === true;
};

const isIndex = (checker: ts.TypeChecker, key: ts.Expression): boolean => (checker.getTypeAtLocation(key).flags & ts.TypeFlags.NumberLike) !== 0;

/** Whether something else is put in this place, also by `[list[0]] = pair` or `delete`. */
const isReplaced = (place: ts.Expression): boolean => ts.findAncestor(place, (node) => assignmentTargets(node).some((target) => unwrap(target) === place)) !== undefined;

/** Whether a function only reads the items of a list, or passes it on to one that does. */
const isOnlyListed = (context: Context, parameter: ts.ParameterDeclaration, seen: readonly ts.Node[] = []): boolean => {
  if (seen.includes(parameter)) return true;
  return referencesTo(context, parameter).every((reference) => {
    const { parent } = reference;
    if (reference === parameter.name) return true;
    if (ts.isPropertyAccessExpression(parent)) return parent.expression === reference && parent.name.text === "length" && !isReplaced(parent);
    if (ts.isElementAccessExpression(parent)) return parent.expression === reference && isIndex(context.checker, parent.argumentExpression) && !isReplaced(parent);
    if (ts.isIfStatement(parent)) return true;
    if (ts.isBinaryExpression(parent)) return parent.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken && parent.left === reference;
    if (!ts.isCallExpression(parent) || !parent.arguments.includes(reference) || parent.arguments.some(ts.isSpreadElement)) return false;
    const called = directCallee(context, parent);
    const to = called && bodyOf(called) && !usesArguments(called) ? called.parameters[parent.arguments.indexOf(reference)] : undefined;
    return to !== undefined && ts.isIdentifier(to.name) && !to.dotDotDotToken && isOnlyListed(context.contextOf(to.getSourceFile()), to, [...seen, parameter]);
  });
};

/** What every call passes for a parameter, if the function is only called and, unless that matters, exported. */
const argumentsFor = (context: Context, parameter: ts.ParameterDeclaration, mayBeExported = true): (ts.Expression | "none")[] | undefined => {
  const { parent: declaration } = parameter;
  if (!ts.isIdentifier(parameter.name) || parameter.dotDotDotToken || parameter.initializer || usesArguments(declaration)) return undefined;
  if ((assignmentsIn(context, parameter.getSourceFile()).get(parameter) ?? []).length > 0) return undefined;
  const owner = ts.isFunctionDeclaration(declaration) ? declaration : isFunctionLiteral(declaration) ? variableOf(declaration) : undefined;
  if (!owner?.name || !ts.isIdentifier(owner.name)) return undefined;
  const { name } = owner;
  if (ts.isVariableDeclaration(owner) && !keepsInitialValue(context.checker, owner)) return undefined;
  if ((assignmentsIn(context, owner.getSourceFile()).get(owner) ?? []).length > 0) return undefined;
  if (!mayBeExported && ts.getCombinedModifierFlags(owner) & ts.ModifierFlags.Export) return undefined;
  const index = declaration.parameters.indexOf(parameter);
  const passed: (ts.Expression | "none")[] = [];
  for (const reference of referencesTo(context, owner)) {
    if (reference === name) continue;
    const { parent } = reference;
    // Who imports it calls it in another run, which does not own the object.
    if (mayBeExported && (ts.isExportSpecifier(parent) || ts.isExportAssignment(parent))) continue;
    if (!ts.isCallExpression(parent) || parent.expression !== reference || parent.arguments.slice(0, index + 1).some(ts.isSpreadElement)) return undefined;
    passed.push(parent.arguments[index] ?? "none");
  }
  return passed;
};

/** `f` in `var f = function () { ... }`, also if another function gives it: `var f = (function () { return function () { ... }; })()`. */
const variableOf = (literal: ts.ArrowFunction | ts.FunctionExpression): ts.VariableDeclaration | undefined => {
  let value: ts.Expression = literal;
  if (ts.isReturnStatement(literal.parent)) {
    const maker = ts.findAncestor(literal.parent, ts.isFunctionLike);
    const call = maker && !isDeferred(maker) && returnedBy(maker).length === 1 ? callInPlace(maker) : undefined;
    if (!call) return undefined;
    value = call;
  }
  while (ts.isParenthesizedExpression(value.parent)) value = value.parent;
  return ts.isVariableDeclaration(value.parent) ? value.parent : undefined;
};

/** Whether every call passes a function or class that comes with a prototype of its own. */
const getsOwnFunctions = (context: Context, parameter: ts.ParameterDeclaration, seen: readonly ts.Node[] = []): boolean =>
  !seen.includes(parameter) &&
  argumentsFor(context, parameter)?.every((argument) => argument !== "none" && isOwnFunction(context, argument, (other) => getsOwnFunctions(context, other, [...seen, parameter]))) === true;

/** Whether this is a function or class that is written in the file. Another object can have the prototype of something shared. */
const isOwnFunction = (context: Context, expression: ts.Expression, isOwnParameter: (parameter: ts.ParameterDeclaration) => boolean): boolean => {
  const node = unwrap(expression);
  if (ts.isFunctionExpression(node) || ts.isClassExpression(node) || createdInPlace(context, node)) return true;
  const declaration = ts.isIdentifier(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
  if (!declaration || declaration.getSourceFile() !== node.getSourceFile()) return false;
  if (ts.isParameter(declaration)) return isOwnParameter(declaration);
  if (ts.isFunctionDeclaration(declaration) || ts.isClassDeclaration(declaration)) return isNeverReplaced(context, declaration);
  const value = ts.isVariableDeclaration(declaration) && declaration.initializer && keepsInitialValue(context.checker, declaration) ? unwrap(declaration.initializer) : undefined;
  return value !== undefined && !ts.isIdentifier(value) && isOwnFunction(context, value, isOwnParameter);
};

/** Whether nothing is assigned to the name of a function or class. */
const isNeverReplaced = (context: Context, declaration: ts.Declaration): boolean => (assignmentsIn(context, declaration.getSourceFile()).get(declaration) ?? []).length === 0;

/**
 * Whether a function can change the prototype of an argument that is not a
 * function with a prototype of its own, as in `addMethod(Object.create(Array))`.
 */
export const mayChangeSharedPrototype = (context: Context, argument: ts.Expression, calledContext: Context, parameter: ts.ParameterDeclaration): boolean =>
  // For what this function was passed itself, its callers look at it.
  !isOwnFunction(context, argument, () => true) && usesPrototype(calledContext, parameter);

/** The answers of `usesPrototype`, which many calls ask for. */
const prototypeUsers = new WeakMap<ts.ParameterDeclaration, boolean>();

/** Whether a function uses the prototype of what it is passed, or passes it on to one that does. */
const usesPrototype = (context: Context, parameter: ts.ParameterDeclaration): boolean => {
  const known = prototypeUsers.get(parameter);
  if (known !== undefined) return known;
  const reached = new Map([[parameter, context]]);
  let answer = false;
  // What is found on the way is added to the map, and visited too.
  for (const [each, where] of reached) {
    answer = prototypeUsers.get(each) ?? referencesTo(where, each).some((reference) => {
      const { parent } = reference;
      if (ts.isPropertyAccessExpression(parent)) return parent.expression === reference && parent.name.text === "prototype";
      if (ts.isCallExpression(parent) && parent.arguments.includes(reference)) {
        if (calleeOf(where, parent).targets.some((target) => target.kind === "function" && isInherits(where, target.declaration))) return true;
        for (const { target: to, context: other } of parametersFor(where, parent, reference)) if (!reached.has(to)) reached.set(to, other);
      }
      return false;
    });
    if (answer) break;
  }
  prototypeUsers.set(parameter, answer);
  // None of the functions that this one reaches uses it either.
  if (!answer) for (const each of reached.keys()) prototypeUsers.set(each, false);
  return answer;
};

/** The parameters that get an argument of a call. */
const parametersFor = (context: Context, call: ts.CallExpression, argument: ts.Expression): { target: ts.ParameterDeclaration; context: Context }[] =>
  calleeOf(context, call).targets.flatMap((target) => {
    const parameter = target.kind === "function" && bodyOf(target.declaration) ? target.declaration.parameters[call.arguments.indexOf(argument)] : undefined;
    return parameter && ts.isIdentifier(parameter.name) ? [{ target: parameter, context: context.contextOf(parameter.getSourceFile()) }] : [];
  });

/** Whether this is `box[key]` in `for (var key in box)`, so that the key is that of something in there. */
const isOwnKey = (checker: ts.TypeChecker, key: ts.Expression): boolean => {
  const { parent: access } = key;
  const name = unwrap(key);
  const declaration = ts.isIdentifier(name) ? symbolOf(checker, name)?.valueDeclaration : undefined;
  if (!declaration || !ts.isElementAccessExpression(access) || !ts.isVariableDeclaration(declaration) || !ts.isForInStatement(declaration.parent.parent) || isAssignedVariable(checker, declaration)) return false;
  const [object, box] = [access.expression, declaration.parent.parent.expression].map((each) => {
    const node = unwrap(each);
    return ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  });
  return object !== undefined && object === box && !isAssignedVariable(checker, object);
};

/** Whether this is `key` in `for (const key in object)`, which skips what every object has. */
const isFromForIn = (checker: ts.TypeChecker, key: ts.Expression): boolean => {
  const node = unwrap(key);
  const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  return declaration !== undefined && ts.isVariableDeclaration(declaration) && ts.isForInStatement(declaration.parent.parent) && (ts.getCombinedNodeFlags(declaration) & ts.NodeFlags.Const) !== 0;
};

const isWithoutPrototype = (value: ts.Node): boolean =>
  ts.isCallExpression(value) &&
  value.expression.getText() === "Object.create" &&
  value.arguments.length === 1 &&
  value.arguments[0]!.kind === ts.SyntaxKind.NullKeyword;

/** The object in `const create = () => ({ names: [], values: {} })`, for `create()`. */
const recordMadeBy = ({ context, env }: Question, call: ts.CallExpression): ts.ObjectLiteralExpression | undefined => {
  const { targets, captured } = calleeOf(context, call, env);
  const [target] = targets;
  if (targets.length !== 1 || captured.length > 0 || target?.kind !== "function" || !bodyOf(target.declaration) || isDeferred(target.declaration)) return undefined;
  const [value, ...others] = returnedBy(target.declaration).map(unwrap);
  return others.length === 0 && value && ts.isObjectLiteralExpression(value) ? value : undefined;
};

/** Whether the function that returns this object creates what it holds here too. */
const isNewIn = (question: Question, record: ts.ObjectLiteralExpression, content: ts.Expression): boolean => {
  const run = ts.findAncestor(record, ts.isFunctionLike);
  return run !== undefined && owners({ ...question, context: question.context.contextOf(record.getSourceFile()), run, env: undefined }, content)?.size === 0;
};

/** What an object holds when it is created, or undefined if that is not clear. */
const contentsOf = (value: ts.Node, name: string | undefined): ts.Expression[] | undefined => {
  if (ts.isArrayLiteralExpression(value)) return value.elements.some(ts.isSpreadElement) ? undefined : [...value.elements];
  if (isWithoutPrototype(value)) return [];
  if (ts.isNewExpression(value)) {
    const isMap = ts.isIdentifier(value.expression) && /^(Weak)?Map$/.test(value.expression.text);
    return isMap && !value.arguments?.length && name === undefined ? [] : undefined;
  }
  if (!ts.isObjectLiteralExpression(value)) return undefined;
  const contents: ts.Expression[] = [];
  for (const property of value.properties) {
    if (!property.name || ts.isComputedPropertyName(property.name) || ts.isAccessor(property)) return undefined;
    // `delete box.items` can uncover what it inherits.
    if (ts.isPropertyAssignment(property) && /^["']?__proto__["']?$/.test(property.name.getText()) && property.initializer.kind !== ts.SyntaxKind.NullKeyword) return undefined;
    if (name !== undefined && ts.isMemberName(property.name) && property.name.text !== name) continue;
    if (ts.isPropertyAssignment(property)) contents.push(property.initializer);
    else if (ts.isShorthandPropertyAssignment(property)) contents.push(property.name);
  }
  return contents;
};

/** Whether its type rules out that a value is an object. */
export const isPrimitive = (checker: ts.TypeChecker, value: ts.Expression): boolean => {
  const { Any, Unknown, Object: IsObject, TypeParameter, NonPrimitive, Instantiable } = ts.TypeFlags;
  const mayBeObject = (type: ts.Type): boolean =>
    type.isUnionOrIntersection() ? type.types.some(mayBeObject) : (type.flags & (Any | Unknown | IsObject | TypeParameter | NonPrimitive | Instantiable)) !== 0;
  return !mayBeObject(checker.getTypeAtLocation(value));
};

export interface Write {
  /** Undefined if it can be any property. */
  name?: string;
  /** Undefined if that is not clear. */
  value?: ts.Expression;
  /** Whether the value is a method that is written in place. */
  isNewFunction?: boolean;
}

/** Whether destructuring assigns to an expression, as in `[box.item] = [other]`. */
export const isPatternTarget = (expression: ts.Expression): boolean => {
  let node: ts.Node = expression;
  while (
    ts.isArrayLiteralExpression(node.parent) ||
    ts.isObjectLiteralExpression(node.parent) ||
    ts.isPropertyAssignment(node.parent) ||
    ts.isShorthandPropertyAssignment(node.parent) ||
    ts.isSpreadElement(node.parent) ||
    ts.isSpreadAssignment(node.parent) ||
    // A default, as in `[box.item = other] = []`.
    (ts.isBinaryExpression(node.parent) && node.parent.left === node)
  ) {
    node = node.parent;
    if (node !== expression.parent && assignmentTargets(node).some((target) => unwrap(target) === unwrap(expression))) return true;
  }
  return assignmentTargets(node.parent).some((target) => unwrap(target) === unwrap(expression)) && node !== expression;
};

/**
 * What the use of a variable puts in its object. It is `"unknown"` if other code
 * can get hold of the object, and could put something in it.
 */
export const writtenBy = (context: Context, reference: ts.Expression): Write[] | "nothing" | "unknown" => {
  const { checker, program } = context;
  let node: ts.Expression = reference;
  while (ts.isExpression(node.parent) && unwrap(node.parent) === reference) node = node.parent;
  const { parent } = node;

  if (isPropertyOrElement(parent) && parent.expression === node) {
    const key = ts.isPropertyAccessExpression(parent) ? parent.name.text : ts.isStringLiteralLike(parent.argumentExpression) ? parent.argumentExpression.text : undefined;
    const named = key === undefined ? {} : { name: key };
    let access: ts.Expression = parent;
    while (ts.isExpression(access.parent) && unwrap(access.parent) === parent) access = access.parent;
    if (isPatternTarget(access)) return [named];

    const user = access.parent;
    if (assignmentTargets(user).some((target) => unwrap(target) === parent)) {
      if (ts.isBinaryExpression(user) && user.left === access) return [{ ...named, value: user.right }];
      return ts.isDeleteExpression(user) ? "nothing" : [named];
    }
    if (ts.isTaggedTemplateExpression(user) && user.tag === access) return "unknown";
    if (!ts.isCallExpression(user) || user.expression !== access) return "nothing";
    const call = user;
    const callee = directCallee(context, call);
    if (callee && bodyOf(callee) && !usesThis(callee)) return "nothing";
    const builtin = callee && builtinIn(context, call, callee);
    // A method of a text or list of those, of which TypeScript does not know that it is one.
    const { targets } = calleeOf(context, call);
    if (targets.length > 1 && targets.every((target) => target.kind === "function" && bodyOf(target.declaration) && !usesThis(target.declaration))) return "nothing";
    if (key !== undefined && targets.length > 0 && targets.every((target) => target.kind === "data" || (target.kind === "parameter" && target.isFromResult))) {
      if (!CHANGES_LIST.test(key)) return "nothing";
      return ts.isExpressionStatement(call.parent) ? (call.arguments.some(ts.isSpreadElement) ? [{}] : call.arguments.map((value) => ({ value }))) : "unknown";
    }
    if (!builtin || builtin.described || isIndirect(call)) return "unknown";
    // `const same = list.sort()` is another name for the list.
    if (builtin.returns === "this" && !ts.isExpressionStatement(call.parent)) return "unknown";
    if (call.arguments.some((argument) => isCallbackAt(builtin, call, argument) && getsList(checker, builtin, argument))) return "unknown";
    if (!builtin.stores) return "nothing";
    if (call.arguments.some(ts.isSpreadElement)) return [{}];
    return call.arguments.filter((_, index) => isAt(builtin, index, builtin.stores)).map((value) => ({ value }));
  }
  if (ts.isCallExpression(parent) && parent.arguments.includes(node)) {
    const callee = directCallee(context, parent);
    const builtin = callee && builtinIn(context, parent, callee);
    if (!builtin || builtin.described || isIndirect(parent) || /^Reflect\./.test(builtin.name)) return "unknown";
    const index = parent.arguments.indexOf(node);
    // The child keeps its own prototype, which gets another parent.
    if (index === 0 && isInherits(context, callee) && parent.arguments[1] && !ts.isSpreadElement(parent.arguments[1])) return [{ name: "super_", value: parent.arguments[1] }];
    const isAtOneOf = (places: readonly Place[] = []): boolean => isAt(builtin, index, places);
    // `const same = Object.defineProperty(object, ...)` is another name for the object.
    const isKept = builtin.returns === index && !ts.isExpressionStatement(parent.parent);
    if (isAtOneOf(builtin.mutates) && builtin.stores && !isKept) {
      const [, property, description] = parent.arguments;
      if (builtin.name === "ObjectConstructor.defineProperties" && property) return describedProperties(property) ?? [{}];
      if (builtin.name !== "ObjectConstructor.defineProperty" || !property) return [{}];
      const value = description && describedValue(description);
      return [{ ...(ts.isStringLiteralLike(property) && { name: property.text }), ...value }];
    }
    if (isKept) return "unknown";
    // The list has what is inside the object, not the object itself.
    if (/^ObjectConstructor\.(entries|values)$/.test(builtin.name)) return "nothing";
    // `new Map(list)` takes what is in the list, but `[].concat(list)` and `lists.push(list)` can keep the list.
    const isTakenApart = isAtOneOf(builtin.implicit?.iterate) || isAtOneOf(builtin.implicit?.getters);
    if (!isTakenApart && (isAtOneOf(builtin.stores) || isAtOneOf(builtin.shares))) return "unknown";
    // The object that a callback gets as `this`.
    const isThis = builtin.calls?.some((place) => typeof place === "number" && place < index);
    return isThis ? "unknown" : "nothing";
  }
  const isHarmless =
    parent === undefined ||
    // Its own declaration, and assignments, of which the values are known.
    (ts.isVariableDeclaration(parent) && parent.name === node) ||
    ((ts.isFunctionLike(parent) || ts.isClassLike(parent)) && parent.name === node) ||
    (ts.isBinaryExpression(parent) && parent.left === node && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isExpressionStatement(parent.parent)) ||
    ts.isTypeOfExpression(parent) ||
    ts.isPrefixUnaryExpression(parent) ||
    ((ts.isCallExpression(parent) || ts.isNewExpression(parent)) && parent.expression === node) ||
    ts.isSpreadAssignment(parent) ||
    ts.isSpreadElement(parent) ||
    (ts.isBinaryExpression(parent) && /^([!=]==?|instanceof|in)$/.test(parent.operatorToken.getText())) ||
    ts.isHeritageClause(parent.parent) ||
    ts.isForOfStatement(parent) ||
    ts.isForInStatement(parent);
  return isHarmless ? "nothing" : "unknown";
};

/** The value in `{ value: list, enumerable: false }`, which describes a property. */
const describedValue = (description: ts.Expression): Pick<Write, "value" | "isNewFunction"> | undefined => {
  const object = unwrap(description);
  if (!ts.isObjectLiteralExpression(object)) return undefined;
  let value: Pick<Write, "value" | "isNewFunction"> | undefined;
  for (const property of object.properties) {
    if (!property.name || !ts.isIdentifier(property.name) || !/^(value|writable|enumerable|configurable)$/.test(property.name.text)) return undefined;
    if (ts.isMethodDeclaration(property)) value = { isNewFunction: true };
    else if (!ts.isPropertyAssignment(property)) return undefined;
    else if (property.name.text === "value") value = { value: property.initializer };
  }
  return value;
};

/** The same for `{ items: { value: list }, size: { value: 1 } }`. */
const describedProperties = (descriptions: ts.Expression): Write[] | undefined => {
  const object = unwrap(descriptions);
  if (!ts.isObjectLiteralExpression(object)) return undefined;
  const writes: Write[] = [];
  for (const property of object.properties) {
    const value = ts.isPropertyAssignment(property) ? describedValue(property.initializer) : undefined;
    if (!property.name || ts.isComputedPropertyName(property.name) || !value) return undefined;
    writes.push({ name: property.name.text, ...value });
  }
  return writes;
};

/** Whether a callback gets the list itself too, as in `list.map((item, index, list) => ...)`. */
const getsList = (checker: ts.TypeChecker, { name }: Builtin, callback: ts.Expression): boolean => {
  const position = /\.reduce(Right)?$/.test(name) ? 3 : 2;
  const signatures = checker.getSignaturesOfType(checker.getTypeAtLocation(callback), ts.SignatureKind.Call);
  return signatures.length === 0 || signatures.some(({ parameters, declaration }) => parameters.length > position || declaration?.parameters.some((parameter) => ts.isParameter(parameter) && parameter.dotDotDotToken) === true);
};

/** Whether a method can get at the object that it is called on. */
const usesThis = (declaration: ts.SignatureDeclaration): boolean => {
  const visit = (node: ts.Node): boolean =>
    node.kind === ts.SyntaxKind.ThisKeyword || node.kind === ts.SyntaxKind.SuperKeyword || (ts.forEachChild(node, visit) ?? false);
  return visit(declaration);
};

/** The call of a function that only runs once: `const styles = fill();` is the only use of it, and no part of a function or loop. */
const onlyCallOf = (context: Context, node: ts.Node): ts.CallExpression | undefined => {
  if (!ts.isFunctionDeclaration(node) || !node.name || isDeferred(node) || ts.getCombinedModifierFlags(node) & ts.ModifierFlags.Export || !ts.isSourceFile(node.parent)) return undefined;
  const uses = referencesTo(context, node).filter((use) => use !== node.name);
  const call = uses[0]?.parent;
  if (uses.length !== 1 || !call || !ts.isCallExpression(call) || call.expression !== uses[0]) return undefined;
  const isOnce = symbolOf(context.checker, node.name)?.declarations?.length === 1 && ts.findAncestor(call, (outer) => ts.isFunctionLike(outer) || ts.isClassLike(outer) || ts.isIterationStatement(outer, false)) === undefined;
  return isOnce ? call : undefined;
};

/**
 * Whether a reference to a variable is only reached after some other code that
 * uses it. Every call of a function has its own variables, so no code around the
 * function that has the variable matters.
 */
const isLater = (context: Context, reference: ts.Node, at: ts.Node, run: Run, declaration: ts.Declaration): boolean => {
  if (reference.getStart() < at.end && !isPassedWith(reference, at)) return false;
  const isOutside = (node: ts.Node): boolean => node === run || (ts.isFunctionLike(node) && isWithin(declaration.parent, node));
  for (let node: ts.Node | undefined = at; node && !isOutside(node); node = node.parent) {
    const call = onlyCallOf(context, node);
    if (call) {
      if (isWithin(reference, node)) continue;
      return isLater(context, reference, call, run, declaration);
    }
    // The next round comes back here.
    if ((ts.isIterationStatement(node, false) || (ts.isFunctionLike(node) && !callInPlace(node))) && isWithin(reference, node)) return false;
    if (ts.isFunctionLike(node) && !isRunInPlace(node)) return false;
  }
  // A function declaration can be called before its place in the file.
  const container = ts.findAncestor(reference, (node) => isOutside(node) || (ts.isFunctionDeclaration(node) && !(isWithin(at, node) && onlyCallOf(context, node))));
  return container !== undefined && isOutside(container);
};

/** The object in `const entry = cache[id] = { items: [] }`, for the statement after it. Later on, the cache gives it to others. */
const justStored = (context: Context, value: ts.Expression, declaration: ts.VariableDeclaration, at: ts.Node): ts.Expression | undefined => {
  const node = unwrap(value);
  if (!ts.isBinaryExpression(node) || value !== declaration.initializer) return undefined;
  const object = createdJustBefore(declaration, at);
  return object && !runsGetterBefore(context, at, declaration) ? object : undefined;
};

/** The object that a variable gets in the statement before this one, if nothing is called in between. */
const createdJustBefore = (declaration: ts.VariableDeclaration, at: ts.Node): ts.ObjectLiteralExpression | undefined => {
  const value = declaration.initializer && unwrap(declaration.initializer);
  const object = value && ts.isBinaryExpression(value) && value.operatorToken.kind === ts.SyntaxKind.EqualsToken ? unwrap(value.right) : value;
  if (!object) return undefined;
  const list = declaration.parent;
  const statement = list.parent;
  if (!ts.isObjectLiteralExpression(object) || !ts.isVariableDeclarationList(list) || !ts.isVariableStatement(statement) || !ts.isBlock(statement.parent) || list.declarations.at(-1) !== declaration) return undefined;
  const next = statement.parent.statements[statement.parent.statements.indexOf(statement) + 1];
  return next && (ts.isExpressionStatement(next) || ts.isReturnStatement(next)) && isWithin(at, next) && isFirst(at, next) ? object : undefined;
};

/** Whether something may have a getter that runs before this. Not for `items[id].call(entry, entry.items)`, if `items` is a list that is only read. */
const runsGetterBefore = (context: Context, at: ts.Node, declaration: ts.Declaration): boolean => {
  const isRead = (node: ts.Node): boolean => {
    if (node === at || node.getStart() >= at.getStart() || ts.isFunctionLike(node)) return false;
    if (!ts.isExpression(node) || !isPropertyOrElement(node)) return ts.forEachChild(node, isRead) ?? false;
    let object: ts.Expression = node;
    while (isPropertyOrElement(object)) {
      if (ts.isElementAccessExpression(object) && isRead(object.argumentExpression)) return true;
      object = unwrap(object.expression);
    }
    if (!ts.isIdentifier(object)) return true;
    const owner = symbolOf(context.checker, object)?.valueDeclaration;
    return owner !== declaration && !(owner && isFixedList(context, owner));
  };
  const statement = ts.findAncestor(at, ts.isStatement);
  return !statement || isRead(statement);
};

/**
 * Whether this is a list or an object that no other code gets hold of, and that
 * nothing changes: `items` in `(function (items) { items[id](entry); })([...])`.
 * Then nothing is in it but what is written there.
 */
export const isFixedList = (context: Context, declaration: ts.Declaration): boolean => {
  const known = fixedLists.get(declaration);
  if (known !== undefined) return known;
  const result = isListFixed(context, declaration);
  fixedLists.set(declaration, result);
  return result;
};

const fixedLists = new WeakMap<ts.Declaration, boolean>();

const isListFixed = (context: Context, declaration: ts.Declaration): boolean => {
  if (!isNeverReplaced(context, declaration)) return false;
  let value: ts.Expression | undefined;
  if (ts.isVariableDeclaration(declaration) && ts.isIdentifier(declaration.name)) {
    // Another file can import it.
    if (ts.getCombinedModifierFlags(declaration) & ts.ModifierFlags.Export) return false;
    value = declaration.initializer;
  } else if (ts.isParameter(declaration) && ts.isIdentifier(declaration.name) && !declaration.initializer && !declaration.dotDotDotToken) {
    const { parent } = declaration;
    const call = callInPlace(parent);
    const index = parent.parameters.indexOf(declaration);
    // A function with a name can call itself with something else.
    if (!call || usesArguments(parent) || (ts.isFunctionExpression(parent) && parent.name) || call.arguments.slice(0, index + 1).some(ts.isSpreadElement)) return false;
    value = call.arguments[index];
  }
  const literal = value && unwrap(value);
  if (!literal) return false;
  const contents = ts.isArrayLiteralExpression(literal) ? literal.elements : ts.isObjectLiteralExpression(literal) ? literal.properties.map((property) => (ts.isPropertyAssignment(property) && !ts.isComputedPropertyName(property.name) && !isInherited(property.name.text) ? property.initializer : property)) : undefined;
  if (!contents?.every((content) => ts.isExpression(content) && isFunctionLiteral(unwrap(content)))) return false;

  const isMethod = !contents.some((content) => usesOwnThis(unwrap(content as ts.Expression)));
  return referencesTo(context, declaration).every((reference) => {
    const access = reference.parent;
    if (access === declaration) return true;
    if (isKeptUnread(context, declaration, reference, contents.map((content) => unwrap(content as ts.Expression) as ts.FunctionExpression))) return true;
    if (!ts.isElementAccessExpression(access) || access.expression !== reference || !ts.isCallExpression(access.parent) && !ts.isPropertyAccessExpression(access.parent)) return false;
    // `items[id].call(entry, a)` does not give the list to the function.
    if (ts.isPropertyAccessExpression(access.parent)) return access.parent.name.text === "call" && ts.isCallExpression(access.parent.parent) && access.parent.parent.expression === access.parent;
    // `items[id](a)` does, and `id` can be the name of a method such as `push`.
    const call = access.parent;
    return isMethod && call.expression === access && call.arguments.every((argument) => isNotFunction(context, argument, call));
  });
};

/**
 * Whether a list is only kept in a property that nothing reads. Bundlers write
 * `load.m = items` in `(function (items) { function load(id) { items[id](load); } load.m = items; })([...])`.
 * For that, all uses of `load` have to be clear, also in the functions of the list.
 */
const isKeptUnread = (context: Context, list: ts.Declaration, reference: ts.Identifier, functions: readonly (ts.ArrowFunction | ts.FunctionExpression)[]): boolean => {
  const { checker } = context;
  const { parent: assignment } = reference;
  if (!ts.isBinaryExpression(assignment) || assignment.right !== reference || assignment.operatorToken.kind !== ts.SyntaxKind.EqualsToken || !ts.isExpressionStatement(assignment.parent)) return false;
  const place = unwrap(assignment.left);
  const holder = ts.isPropertyAccessExpression(place) && ts.isIdentifier(place.expression) ? symbolOf(checker, place.expression)?.valueDeclaration : undefined;
  if (!holder || !ts.isFunctionDeclaration(holder) || !isNeverReplaced(context, holder) || usesArguments(holder)) return false;
  const kept = (place as ts.PropertyAccessExpression).name.text;

  /** What is put in the properties of the function, and which of them are called. */
  const values = new Map<string, ts.Expression[]>();
  const called = new Set<string>();
  const seen = new Set<ts.Declaration>([holder]);
  const isClear = (use: ts.Identifier): boolean => {
    const { parent } = use;
    if ((parent === holder || ts.isParameter(parent)) && (parent as ts.NamedDeclaration).name === use) return true;
    if ((ts.isCallExpression(parent) || ts.isNewExpression(parent)) && parent.expression === use) return true;
    if (ts.isCallExpression(parent)) return isGivenToList(parent, parent.arguments.indexOf(use));
    if (!isPropertyOrElement(parent) || parent.expression !== use) return false;
    const name = ts.isPropertyAccessExpression(parent) ? parent.name.text : ts.isStringLiteralLike(parent.argumentExpression) ? parent.argumentExpression.text : undefined;
    if (name === undefined) return false;
    const { parent: user } = parent;
    if (ts.isBinaryExpression(user) && user.left === parent && user.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
      addTo(values, name, user.right);
      return true;
    }
    if (name === kept || assignmentTargets(user).some((target) => unwrap(target) === parent)) return false;
    // These give the function itself, or something that has it.
    if (name in Object.prototype) return false;
    if (isCalled(parent) && !/^(apply|bind|call)$/.test(name)) called.add(name);
    return true;
  };
  /** `items[id](load)` and `items[id].call(entry, load)` */
  const isGivenToList = (call: ts.CallExpression, index: number): boolean => {
    const callee = unwrap(call.expression);
    const isCall = ts.isPropertyAccessExpression(callee) && callee.name.text === "call";
    const item = isCall ? unwrap(callee.expression) : callee;
    if (!ts.isElementAccessExpression(item) || !ts.isIdentifier(item.expression) || symbolOf(checker, item.expression)?.valueDeclaration !== list) return false;
    const position = isCall ? index - 1 : index;
    if (position < 0 || call.arguments.some(ts.isSpreadElement)) return false;
    return functions.every((each) => {
      const parameter = each.parameters[position];
      if (usesArguments(each) || each.parameters.some(({ dotDotDotToken }) => dotDotDotToken)) return false;
      return !parameter || (ts.isIdentifier(parameter.name) && !parameter.initializer && areUsesClear(parameter));
    });
  };
  const areUsesClear = (declaration: ts.Declaration): boolean => {
    if (seen.has(declaration) && declaration !== holder) return true;
    seen.add(declaration);
    return referencesTo(context, declaration).every(isClear);
  };
  // `load.run()` gives `load` to that function as `this`.
  return areUsesClear(holder) && [...called].every((name) => (values.get(name) ?? []).length > 0 && values.get(name)!.every((value) => isFunctionLiteral(unwrap(value)) && !usesOwnThis(unwrap(value))));
};

/** Whether a call passes no other function than the one that it is in: only that, or an object that was just created. */
const isNotFunction = (context: Context, argument: ts.Expression, call: ts.CallExpression): boolean => {
  const node = unwrap(argument);
  if (isPrimitive(context.checker, node)) return true;
  const object = ts.isPropertyAccessExpression(node) ? unwrap(node.expression) : node;
  if (!ts.isIdentifier(object)) return false;
  const declaration = symbolOf(context.checker, object)?.valueDeclaration;
  if (!declaration) return false;
  if (ts.isFunctionDeclaration(declaration)) return node === object && isWithin(call, declaration) && isNeverReplaced(context, declaration);
  const created = ts.isVariableDeclaration(declaration) ? createdJustBefore(declaration, argument) : undefined;
  if (!created || !isNeverReplaced(context, declaration)) return false;
  // Something with a function in it is still no function.
  const contents = node === object ? [created] : contentsOf(created, (node as ts.PropertyAccessExpression).name.text);
  return contents !== undefined && contents.length > 0 && contents.map(unwrap).every((content) => ts.isObjectLiteralExpression(content) || ts.isArrayLiteralExpression(content));
};

/** Whether a function uses the `this` that it is called with. That of the functions in it is another one. */
const usesOwnThis = (declaration: ts.Node): boolean => {
  if (ts.isArrowFunction(declaration)) return false;
  const visit = (node: ts.Node): boolean => {
    if (node.kind === ts.SyntaxKind.ThisKeyword || node.kind === ts.SyntaxKind.SuperKeyword || (ts.isIdentifier(node) && node.text === "eval")) return true;
    return !ts.isFunctionDeclaration(node) && !ts.isFunctionExpression(node) && (ts.forEachChild(node, visit) ?? false);
  };
  return ts.forEachChild(declaration, visit) ?? false;
};

/** Whether a call gets both, as in `run(box, box.items)`. It starts when it has all of its arguments. */
const isPassedWith = (reference: ts.Node, at: ts.Node): boolean => {
  const { parent } = reference;
  return ts.isCallExpression(parent) && parent.arguments.some((argument) => argument === reference) && parent.arguments.some((argument) => unwrap(argument) === at);
};

/** Every value that a variable can have, or undefined if that is not clear. */
export const valuesOf = (context: Context, node: ts.Identifier, declaration: ts.VariableDeclaration): ts.Expression[] | undefined => {
  const file = declaration.getSourceFile();
  // Other scripts can assign to a global variable.
  const isGlobal = !ts.isExternalModule(file) && !isJavaScript(file) && !ts.findAncestor(declaration, ts.isFunctionLike);
  if (isGlobal && !keepsInitialValue(context.checker, declaration)) return undefined;
  // TypeScript also counts `Button.displayName = "Button"` as a declaration of `Button`.
  const declarations = (symbolOf(context.checker, node)?.declarations ?? []).filter(
    (other) => ts.isVariableDeclaration(other) || ts.isBindingElement(other) || ts.isParameter(other) || ts.isFunctionLike(other),
  );
  const initial = declarations.map((other) => (ts.isVariableDeclaration(other) && ts.isIdentifier(other.name) ? other : undefined));
  const assigned = assignmentsIn(context, file).get(declaration) ?? [];
  if (initial.includes(undefined) || assigned.includes(undefined)) return undefined;
  return [...initial.flatMap((other) => other?.initializer ?? []), ...(assigned as ts.Expression[])];
};

type Assignments = Map<ts.Node, (ts.Expression | undefined)[]>;

const assignments = new WeakMap<ts.SourceFile, Assignments>();
const exportsAssigned = new WeakMap<ts.SourceFile, ts.Expression[]>();
const references = new WeakMap<ts.Declaration, ts.Identifier[]>();
const identifiers = new WeakMap<ts.SourceFile, Map<string, ts.Identifier[]>>();

/** The values that are assigned to each variable in a file. They are undefined if they are not simply written there. */
export const assignmentsIn = ({ checker }: Context, file: ts.SourceFile): Assignments => {
  const known = assignments.get(file);
  if (known) return known;
  const found: Assignments = new Map();
  const toExports: ts.Expression[] = [];
  const visit = (node: ts.Node): void => {
    for (const target of assignmentTargets(node)) {
      const name = unwrap(target);
      const isPlain = ts.isBinaryExpression(node) && unwrap(node.left) === name;
      if (isPlain && isExports(name)) toExports.push(node.right);
      const declaration = ts.isIdentifier(name) ? symbolOf(checker, name)?.valueDeclaration : undefined;
      if (declaration) addTo(found, declaration, isPlain ? node.right : undefined);
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  assignments.set(file, found);
  exportsAssigned.set(file, toExports);
  return found;
};

const identifiersIn = (file: ts.SourceFile): Map<string, ts.Identifier[]> => {
  let byName = identifiers.get(file);
  if (!byName) {
    byName = new Map();
    const visit = (node: ts.Node): void => {
      if (ts.isIdentifier(node)) {
        const same = byName!.get(node.text);
        if (same) same.push(node);
        else byName!.set(node.text, [node]);
      }
      ts.forEachChild(node, visit);
    };
    visit(file);
    identifiers.set(file, byName);
  }
  return byName;
};

/** Those in the same file. */
export const referencesTo = ({ checker }: Context, declaration: ts.Declaration): ts.Identifier[] => {
  const known = references.get(declaration);
  if (known) return known;
  const name = ts.getNameOfDeclaration(declaration);
  const same = name && ts.isIdentifier(name) ? (identifiersIn(declaration.getSourceFile()).get(name.text) ?? []) : [];
  const found = same.filter((node) => symbolOf(checker, node)?.valueDeclaration === declaration);
  references.set(declaration, found);
  return found;
};

const nameOfImport = ({ parent }: ts.Identifier): boolean => ts.isImportClause(parent) || ts.isImportSpecifier(parent) || ts.isNamespaceImport(parent) || ts.isImportEqualsDeclaration(parent);

/** Whether a name stands for a value here. The names of properties and in types do not. */
const isPlainUse = (node: ts.Identifier): boolean => {
  const { parent } = node;
  if (ts.isPropertyAccessExpression(parent) || ts.isElementAccessExpression(parent)) return parent.expression === node || ts.isElementAccessExpression(parent);
  if (ts.isPropertyAssignment(parent) || ts.isVariableDeclaration(parent)) return parent.initializer === node;
  return (
    ts.isCallExpression(parent) ||
    ts.isNewExpression(parent) ||
    ts.isBinaryExpression(parent) ||
    ts.isConditionalExpression(parent) ||
    ts.isArrayLiteralExpression(parent) ||
    ts.isReturnStatement(parent) ||
    ts.isParenthesizedExpression(parent) ||
    ts.isSpreadElement(parent) ||
    ts.isJsxExpression(parent) ||
    ts.isJsxOpeningElement(parent) ||
    ts.isJsxClosingElement(parent) ||
    ts.isJsxSelfClosingElement(parent)
  );
};

/** Where files use the variables, functions and classes that they import from other files, by declaration. */
export const importedIn = ({ checker }: Context, files: readonly ts.SourceFile[]): Map<ts.Declaration, ts.Identifier[]> => {
  const found = new Map<ts.Declaration, ts.Identifier[]>();
  const add = (node: ts.Identifier, symbol = symbolOf(checker, node)): void => {
    const declaration = symbol?.valueDeclaration;
    if (declaration && declaration.getSourceFile() !== node.getSourceFile()) addTo(found, declaration, node);
  };
  const uses = files.flatMap((file) => [...identifiersIn(file).values()].map((nodes) => ({ nodes, imports: nodes.filter(nameOfImport) })).filter(({ imports }) => imports.length > 0));
  askTogether(checker, uses.flatMap(({ imports }) => imports));
  for (const { nodes, imports } of uses) {
    // `import { count as total }` has two names, of which the first is about the other file.
    const [first, ...others] = imports.filter((node) => !(ts.isImportSpecifier(node.parent) && node.parent.propertyName === node));
    const imported = first && others.length === 0 ? symbolOf(checker, first) : undefined;
    const isModule = !imported || (imported.flags & ts.SymbolFlags.Module) !== 0;
    for (const node of nodes) {
      if (ts.isTypeNode(node.parent) || ts.findAncestor(node, ts.isImportDeclaration)) continue;
      // All of these stand for the same, which saves asking about each.
      if (first && others.length === 0 && isPlainUse(node) && !isOfFile(node)) {
        if (imported) add(node, imported);
      } else add(node);
      // `counter.count`, for `import * as counter`.
      if (isModule && ts.isPropertyAccessExpression(node.parent) && node.parent.expression === node && ts.isIdentifier(node.parent.name)) add(node.parent.name);
    }
  }
  return found;
};

/** Whether `this` can be an object that was there already, as with `class Base { constructor(box) { return box; } }`. */
export const mayReplaceThis = (context: Context, declaration: ts.ClassLikeDeclaration, seen: readonly ts.Node[] = []): boolean => {
  const base = extendedBy(declaration);
  if (!base || seen.includes(declaration)) return false;
  const known = replacers.get(declaration);
  if (known !== undefined) return known;
  const parent = classOf(context.checker, base);
  const isReplaced =
    constructorOf(context, base).targets.some((target) => {
      const values = target.kind === "function" && bodyOf(target.declaration) ? returnedBy(target.declaration) : [];
      return values.some((value) => unwrap(value).kind !== ts.SyntaxKind.ThisKeyword && !isPrimitive(context.checker, value));
    }) || (parent !== undefined && mayReplaceThis(context.contextOf(parent.getSourceFile()), parent, [...seen, declaration]));
  if (seen.length === 0) replacers.set(declaration, isReplaced);
  return isReplaced;
};

const replacers = new WeakMap<ts.Node, boolean>();

const ownersOfThis = (context: Context, node: ts.Node, run: Run): Owners => {
  const container = ts.findAncestor(
    node,
    (ancestor) => (ts.isFunctionLike(ancestor) && !ts.isArrowFunction(ancestor)) || ts.isClassStaticBlockDeclaration(ancestor) || ts.isPropertyDeclaration(ancestor),
  );
  // `reset = () => { this.items = []; }` changes the object that it is called on, if no other object can get it.
  if (container && ts.isPropertyDeclaration(container)) {
    const value = container.initializer && unwrap(container.initializer);
    return value && ts.isArrowFunction(value) && isWithin(value, run) && isOnlyInItsObject(context, container) ? new Set([value]) : undefined;
  }
  if (!container || !isWithin(container, run)) return undefined;
  // In a static block, `this` is the class that is being created.
  if (ts.isClassStaticBlockDeclaration(container)) return CREATED;
  if (ts.isConstructorDeclaration(container)) return mayReplaceThis(context, container.parent) ? undefined : CREATED;
  return ts.isFunctionLike(container) ? new Set([container]) : undefined;
};

/** The object that a method is called on. */
export const receiverOf = (call: Call): ts.Expression | undefined => {
  const method = unwrap(ts.isTaggedTemplateExpression(call) ? call.tag : call.expression);
  return !ts.isNewExpression(call) && isPropertyOrElement(method) ? method.expression : undefined;
};

/** What `this` is in the function that is called: also `object` in `f.call(object)`. */
export const objectOfCall = (call: Call): ts.Expression | undefined => {
  if (!isIndirect(call)) return receiverOf(call);
  const [first] = argumentsOf(call);
  return first && !ts.isSpreadElement(first) ? first : undefined;
};

/** Whether a function goes on after the run that called it has ended. */
export const isDeferred = (node: ts.SignatureDeclaration): boolean => {
  if (ts.getCombinedModifierFlags(node) & ts.ModifierFlags.Async) return true;
  if ("asteriskToken" in node && node.asteriskToken) return true;
  // The callbacks of a promise.
  const { parent } = node;
  if (!ts.isCallExpression(parent)) return false;
  const method = unwrap(parent.expression);
  return ts.isPropertyAccessExpression(method) && /^(then|catch|finally)$/.test(method.name.text);
};

/** `exports` and `module.exports`, in JavaScript. */
export const isExports = (node: ts.Node): boolean =>
  isJavaScript(node.getSourceFile()) && ((isNamed(node, "exports") && isOfModule(node as ts.Identifier)) || isModuleExports(node));

const isNamed = (node: ts.Node, name: string): boolean => ts.isIdentifier(node) && node.text === name;

export const isModuleExports = (node: ts.Node): boolean =>
  ts.isPropertyAccessExpression(node) && isNamed(node.expression, "module") && node.name.text === "exports" && isOfModule(node.expression as ts.Identifier);

const isInGenerator = (node: ts.Node): boolean => {
  const container = ts.findAncestor(node, ts.isFunctionLike);
  return container !== undefined && "asteriskToken" in container && container.asteriskToken !== undefined;
};

