/**
 * Finds out whether an error can leave a function. An error that a promise is
 * rejected with counts too: the type of a promise does not show that either.
 */
import ts from "@pure-program/typescript";
import { builtinOf } from "./builtins.js";
import { calleeOf, evaluate, isFunctionType, mayBeFunction, nameOf, type Target } from "./callees.js";
import type { Context } from "./context.js";
import { covers } from "./effect-list.js";
import { implicitCallsIn } from "./implicit.js";
import { referencesTo } from "./ownership.js";
import { tagsOf } from "./tags.js";
import { argumentsOf, bodyOf, isAsync, isFunctionLiteral, isIndirect, isPropertyOrElement, isStandardLibrary, isWithin, keepsInitialValue, symbolOf, unwrap, type Call } from "./syntax.js";

/** What happens to an error of a function, where the function is used. */
interface Handled {
  /** Whether an error that it throws is caught. */
  throws: boolean;
  /** Whether it is handled if the promise that it returns is rejected. */
  rejects: boolean;
}

/** What runs as a whole, and what is known to be handled outside of it. */
export interface ErrorUnit extends Handled {
  node: ts.Node;
}

const NOTHING: Handled = { throws: false, rejects: false };
const EVERYTHING: Handled = { throws: true, rejects: true };

const both = (all: readonly Handled[]): Handled => ({ throws: all.every(({ throws }) => throws), rejects: all.every(({ rejects }) => rejects) });

/** Whether an error at this place is caught before it leaves the unit, or outside of that. */
export const isErrorCaught = (context: Context, node: ts.Node, unit: ErrorUnit): boolean => {
  let child = node;
  while (child !== unit.node && child.parent) {
    const { parent } = child;
    if (ts.isTryStatement(parent) && parent.tryBlock === child && parent.catchClause) return true;
    // This runs with the constructor, and not where the class is.
    if (parent !== unit.node && ts.isPropertyDeclaration(parent) && parent.initializer === child && !parent.modifiers?.some(({ kind }) => kind === ts.SyntaxKind.StaticKeyword)) {
      return ts.isConstructorDeclaration(unit.node) && unit.node.parent === parent.parent && unit.throws;
    }
    // A part of the unit can be a callback that is written in place.
    if (ts.isFunctionLike(parent) && parent !== unit.node) return isHandledAsErrorOf(parent, handledForFunction(context, parent, unit));
    child = parent;
  }
  return child === unit.node && isHandledAsErrorOf(unit.node, unit);
};

/** An error in an `async` function does not leave it in another way than as a promise. */
const isHandledAsErrorOf = (node: ts.Node, handled: Handled): boolean => (ts.isFunctionLike(node) && isPlainAsync(node) ? handled.rejects : handled.throws);

/** For a function that is written in a call, and that call. */
const handledForFunction = (context: Context, declaration: ts.SignatureDeclaration, unit: ErrorUnit): Handled => {
  const user = isFunctionLiteral(declaration) ? userOf(declaration) : undefined;
  if (!user || !isCall(user.parent)) return NOTHING;
  return calleeExpressionOf(user.parent) === user.child
    ? handledForCallee(context, user.parent, declaration, unit)
    : handledForCallback(context, user.parent, user.child, declaration, unit);
};

/** For the function that a call runs. */
export const handledForCallee = (context: Context, call: Call, declaration: ts.SignatureDeclaration | undefined, unit: ErrorUnit): Handled => {
  if (declaration && isGenerator(declaration)) return { throws: isReadInPlace(call) && isErrorCaught(context, call, unit), rejects: false };
  const rejects = isRejectionCaught(context, call, unit);
  // The functions of JavaScript itself that return a promise do not throw otherwise.
  const isRejectionOnly = declaration !== undefined && isStandardLibrary(context.program, declaration) && mayBePromise(context.checker, context.checker.getTypeAtLocation(call));
  return { throws: isRejectionOnly ? rejects : isErrorCaught(context, call, unit), rejects };
};

/** For a function that is passed to a call as this argument, or as a part of it. */
export const handledForCallback = (context: Context, call: Call, argument: ts.Node, callback: ts.SignatureDeclaration | undefined, unit: ErrorUnit): Handled => {
  if (callback && isGenerator(callback)) return NOTHING;
  const { targets } = calleeOf(context, call);
  return targets.length === 0 ? NOTHING : both(targets.map((target) => handledByTarget(context, call, argument, target, unit)));
};

const handledByTarget = (context: Context, call: Call, argument: ts.Node, target: Target, unit: ErrorUnit): Handled => {
  const { checker, program } = context;
  const isPromise = mayBePromise(checker, checker.getTypeAtLocation(call));
  const called = target.kind === "function" ? target.declaration : undefined;
  if (called && bodyOf(called)) {
    const index = argumentsOf(call).findIndex((passed) => passed === argument);
    if (index < 0 || (target.kind === "function" && target.isBound) || isIndirect(call) || argumentsOf(call).slice(0, index + 1).some(ts.isSpreadElement)) return NOTHING;
    const position = ts.isTaggedTemplateExpression(call) ? index + 1 : index;
    const parameters = called.parameters.filter(({ name }) => name.getText() !== "this");
    const parameter = parameters[position] ?? (parameters.at(-1)?.dotDotDotToken && parameters.at(-1));
    if (!parameter) return usesArguments(called) ? NOTHING : EVERYTHING;
    return handledForParameter(context.contextOf(called.getSourceFile()), parameter, { node: called, ...handledForCallee(context, call, called, unit) });
  }
  const isLater = called !== undefined && (builtinOf(context, called)?.later?.length ?? 0) > 0;
  if (called && isStandardLibrary(program, called)) {
    const rejects = isRejectionCaught(context, call, unit);
    // An error in the function that makes a promise rejects it, but a promise that this function returns is lost.
    if (ts.isNewExpression(call) && isPromise) return { throws: rejects, rejects: false };
    if (isPromise) return { throws: rejects, rejects };
    if (isLater) return NOTHING;
    // `list.map(async () => ...)` returns a list of promises, and `list.filter(async () => ...)` loses them.
    const isListOfResults = /^((Readonly)?Array\.(map|flatMap)|ArrayConstructor\.from)$/.test(nameOf(checker, called));
    return { throws: isErrorCaught(context, call, unit), rejects: isListOfResults && isRejectionCaught(context, call, unit, true) };
  }
  if (isLater) return NOTHING;
  const rejects = isPromise && isRejectionCaught(context, call, unit);
  return { throws: (!isPromise || rejects) && isErrorCaught(context, call, unit), rejects };
};

/**
 * For a function that another one gave: `arrayOf(isText)` runs `isText`, which can
 * only be seen in the function that `arrayOf` returned.
 */
export const handledForKept = (context: Context, holders: readonly Target[], handled: Handled): Handled =>
  both(holders.map((holder) => {
    if (holder.kind !== "function" || holder.isBound || !bodyOf(holder.declaration)) return NOTHING;
    return handledForOuter(context.contextOf(holder.declaration.getSourceFile()), { node: holder.declaration, ...handled });
  }));

/** For what a function uses from the functions around it. */
const handledForOuter = (context: Context, unit: ErrorUnit): Handled => {
  const found: Handled[] = [];
  const visit = (node: ts.Node): void => {
    if (ts.isTypeNode(node)) return;
    if (node.kind === ts.SyntaxKind.ThisKeyword) found.push(NOTHING);
    const variable = ts.isIdentifier(node) && isRead(node) ? symbolOf(context.checker, node)?.valueDeclaration : undefined;
    if (variable && !isWithin(variable, unit.node) && ts.findAncestor(variable, (parent) => parent !== variable && ts.isFunctionLike(parent)) && mayBeFunction(context.checker, node as ts.Identifier)) {
      if (ts.findAncestor(variable, ts.isParameter)) found.push(handledForUse(context, node as ts.Identifier, unit));
      else if (!ts.isFunctionDeclaration(variable) && !ts.isClassLike(variable) && !(ts.isVariableDeclaration(variable) && variable.initializer && isFunctionLiteral(unwrap(variable.initializer)))) found.push(NOTHING);
    }
    ts.forEachChild(node, visit);
  };
  visit(unit.node);
  return both(found);
};

/** What is being looked at, since functions can pass a parameter to each other in a circle. */
const active = new Map<ts.ParameterDeclaration, number>();
const MAX_DEPTH = 6;
/** Only answers that did not depend on what was being looked at. */
const answers = new WeakMap<ts.ParameterDeclaration, Map<number, Handled>>();

/** For a function that was passed for this parameter: what happens to its errors everywhere it is used. */
const handledForParameter = (context: Context, parameter: ts.ParameterDeclaration, unit: ErrorUnit): Handled => {
  if (!unit.throws && !unit.rejects && !mayCatch(unit.node)) return NOTHING;
  // It is kept in `this`.
  if (ts.isParameterPropertyDeclaration(parameter, parameter.parent) || usesArguments(unit.node)) return NOTHING;
  const state = Number(unit.throws) + 2 * Number(unit.rejects);
  const answer = answers.get(parameter)?.get(state);
  if (answer) return answer;
  const known = active.get(parameter);
  // Going around does not add an error. With other surroundings, it has to be looked at again.
  if (known === state) return EVERYTHING;
  if (known !== undefined || active.size >= MAX_DEPTH) return NOTHING;
  active.set(parameter, state);
  try {
    const names = new Set<ts.Declaration>();
    const addNames = (name: ts.BindingName): void => {
      if (ts.isIdentifier(name)) names.add(name.parent as ts.Declaration);
      else for (const element of name.elements) if (ts.isBindingElement(element)) addNames(element.name);
    };
    addNames(parameter.name);
    const found: Handled[] = [];
    const visit = (node: ts.Node): void => {
      if (ts.isTypeNode(node)) return;
      if (ts.isIdentifier(node) && isRead(node) && names.has(symbolOf(context.checker, node)?.valueDeclaration as ts.Declaration)) found.push(handledForUse(context, node, unit));
      ts.forEachChild(node, visit);
    };
    visit(unit.node);
    const result = both(found);
    if (active.size === 1) answers.set(parameter, (answers.get(parameter) ?? new Map<number, Handled>()).set(state, result));
    return result;
  } finally {
    active.delete(parameter);
  }
};

/** Whether anything in it could handle an error. */
const mayCatch = (node: ts.Node): boolean => {
  if (ts.isTryStatement(node) && node.catchClause) return true;
  if (ts.isPropertyAccessExpression(node) && /^(catch|then|allSettled)$/.test(node.name.text)) return true;
  // Another function can do it.
  if (isCall(node) && argumentsOf(node).length > 0) return true;
  return ts.forEachChild(node, mayCatch) ?? false;
};

/** For one place where a function is used that has this name, or that is inside of what has it. */
const handledForUse = (context: Context, name: ts.Identifier, unit: ErrorUnit): Handled => {
  const { checker, program } = context;
  let { child, parent } = userOf(name);
  while (isPropertyOrElement(parent) && parent.expression === child) {
    const property = ts.isPropertyAccessExpression(parent) ? symbolOf(checker, parent) : undefined;
    const { parent: outer } = userOf(parent);
    const isStandard = property?.declarations?.some((declaration) => isStandardLibrary(program, declaration as ts.SignatureDeclaration)) ?? false;
    if (isStandard && !(isCall(outer) && isIndirect(outer))) return mayBeFunction(checker, parent) || isCall(outer) ? NOTHING : EVERYTHING;
    ({ child, parent } = userOf(parent));
  }
  if (isCall(parent)) {
    if (calleeExpressionOf(parent) !== child) return handledForCallback(context, parent, child, undefined, unit);
    return { throws: isErrorCaught(context, parent, unit), rejects: isRejectionCaught(context, parent, unit) };
  }
  // `if (f)` and `typeof f` do not run it.
  const isOnlyTested =
    ts.isTypeOfExpression(parent) ||
    (ts.isPrefixUnaryExpression(parent) && parent.operator === ts.SyntaxKind.ExclamationToken) ||
    ((ts.isIfStatement(parent) || ts.isWhileStatement(parent)) && parent.expression === child) ||
    (ts.isConditionalExpression(parent) && parent.condition === child) ||
    (ts.isBinaryExpression(parent) && (/^[!=]==?$/.test(ts.tokenToString(parent.operatorToken.kind) ?? "") || (parent.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken && parent.left === child)));
  return isOnlyTested || !mayBeFunction(checker, child as ts.Expression) ? EVERYTHING : NOTHING;
};

/** Whether a name stands for a value here, and is not only the name of something. */
const isRead = (node: ts.Identifier): boolean => {
  const { parent } = node;
  if (ts.isShorthandPropertyAssignment(parent)) return true;
  if (ts.isPropertyAccessExpression(parent)) return parent.expression === node;
  return !((ts.isParameter(parent) || ts.isBindingElement(parent) || ts.isVariableDeclaration(parent) || ts.isPropertyAssignment(parent) || ts.isMethodDeclaration(parent)) && (parent.name === node || (ts.isBindingElement(parent) && parent.propertyName === node)));
};

const usesArguments = (node: ts.Node): boolean => {
  const visit = (part: ts.Node): boolean => (ts.isIdentifier(part) && part.text === "arguments") || (ts.forEachChild(part, visit) ?? false);
  return visit(node);
};

/** Whether the function that makes a promise can reject it by calling what it gets for that. */
export const mayReject = (context: Context, call: ts.NewExpression): boolean => {
  const [target, ...others] = calleeOf(context, call).targets;
  if (target?.kind !== "function" || others.length > 0 || !isStandardLibrary(context.program, target.declaration) || nameOf(context.checker, target.declaration) !== "new PromiseConstructor") return false;
  const [argument] = argumentsOf(call);
  if (!argument) return false;
  return evaluate(context, argument).targets.some((executor) => {
    if (executor.kind !== "function" || executor.isBound || !bodyOf(executor.declaration)) return true;
    const { declaration } = executor;
    const [first, second] = declaration.parameters.filter(({ name }) => name.getText() !== "this");
    if (first?.dotDotDotToken || usesArguments(declaration)) return true;
    if (!second) return false;
    const { checker } = context.contextOf(declaration.getSourceFile());
    const visit = (node: ts.Node): boolean => (ts.isIdentifier(node) && node !== second.name && symbolOf(checker, node)?.valueDeclaration === second) || (ts.forEachChild(node, visit) ?? false);
    return !ts.isIdentifier(second.name) || visit(declaration);
  });
};

/** For a function without source, of which it is not known in which way its errors leave it. */
export const isHandledFor = (context: Context, call: Call, called: ts.SignatureDeclaration, handled: Handled): boolean =>
  isHandledAs(builtinOf(context, called)?.errors, handled) ?? (handled.throws && (handled.rejects || isStandardLibrary(context.program, called) || !mayBePromise(context.checker, context.checker.getTypeAtLocation(call))));

const isHandledAs = (errors: Handled | undefined, handled: Handled): boolean | undefined => errors && (handled.throws || !errors.throws) && (handled.rejects || !errors.rejects);

/**
 * Whether it is handled when a promise is rejected: by `catch`, or by waiting for
 * it where errors are caught. With `isInside`, the promises are in a list.
 */
export const isRejectionCaught = (context: Context, promise: ts.Expression, unit: ErrorUnit, isInside = false): boolean => {
  const { child, parent } = userOf(promise);
  // This is about a promise itself, and not about a function.
  if (isWithin(unit.node, child)) return !isInside && unit.rejects;
  const isPromise = (): boolean => mayBePromise(context.checker, context.checker.getTypeAtLocation(promise));
  if (!isInside && ts.isVariableDeclaration(parent) && parent.initializer === child) return isPromise() && isHandledByName(context, parent, unit);
  if (!isInside && isCall(parent) && calleeExpressionOf(parent) !== child && isPromise()) {
    const own = handledByReceiver(context, parent, child, unit);
    if (own !== undefined) return own;
  }
  if (ts.isAwaitExpression(parent)) return !isInside && isErrorCaught(context, parent, unit);
  if (ts.isArrayLiteralExpression(parent)) return !isInside && isRejectionCaught(context, parent, unit, true);
  if (ts.isSpreadElement(parent) && isInside && ts.isArrayLiteralExpression(parent.parent)) return isRejectionCaught(context, parent.parent, unit, true);
  if (isPassedOnBy(parent, child)) return isRejectionCaught(context, parent as ts.Expression, unit, isInside);

  // `() => load()` is rejected if `load()` is.
  const returning = ts.isReturnStatement(parent) ? ts.findAncestor(parent, ts.isFunctionLike) : ts.isArrowFunction(parent) && parent.body === child ? parent : undefined;
  if (returning) return !isInside && !isGenerator(returning) && (returning === unit.node ? unit : handledForFunction(context, returning, unit)).rejects;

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

/** Whether an expression such as `flag ? a : b` can be this part of it. */
const isPassedOnBy = (parent: ts.Node, child: ts.Node): boolean =>
  (ts.isConditionalExpression(parent) && parent.condition !== child) ||
  (ts.isBinaryExpression(parent) && (parent.right === child ? /^(&&|\|\||\?\?|,)$/ : /^(\|\||\?\?)$/).test(ts.tokenToString(parent.operatorToken.kind) ?? ""));

/** Whether it is handled if the promise is rejected that is passed here. Undefined if the function that gets it is not one of the project. */
const handledByReceiver = (context: Context, call: Call, argument: ts.Node, unit: ErrorUnit): boolean | undefined => {
  const [target, ...others] = calleeOf(context, call).targets;
  const called = target?.kind === "function" && !target.isBound && others.length === 0 ? target.declaration : undefined;
  if (!called || !bodyOf(called) || ts.isTaggedTemplateExpression(call) || isIndirect(call)) return undefined;
  const args = argumentsOf(call);
  const index = args.findIndex((passed) => passed === argument);
  const parameter = called.parameters.filter(({ name }) => name.getText() !== "this")[index];
  if (!parameter || parameter.dotDotDotToken || args.slice(0, index + 1).some(ts.isSpreadElement) || isGenerator(called) || usesArguments(called)) return false;
  return isHandledByName(context.contextOf(called.getSourceFile()), parameter, { node: called, ...handledForCallee(context, call, called, unit) });
};

const followed = new Set<ts.Declaration>();

/**
 * For a promise that gets a name: whether everything that is done with it takes
 * care of it, and starts with that before anything else can happen. Otherwise,
 * nothing waits for it if something goes wrong in between:
 * `const a = load(); const b = load(); await a; await b;`
 */
const isHandledByName = (context: Context, declaration: ts.VariableDeclaration | ts.ParameterDeclaration, unit: ErrorUnit): boolean => {
  if (!ts.isIdentifier(declaration.name) || (ts.isParameter(declaration) ? declaration.initializer !== undefined || ts.isParameterPropertyDeclaration(declaration, declaration.parent) : !(ts.getCombinedNodeFlags(declaration) & ts.NodeFlags.Const))) return false;
  if (followed.has(declaration) || followed.size >= MAX_DEPTH) return false;
  const uses = referencesTo(context, declaration).filter((name) => name !== declaration.name && !ts.findAncestor(name, ts.isTypeNode));
  const [first] = [...uses].sort((a, b) => a.pos - b.pos);
  if (!first || !isReachedFrom(context, declaration, first)) return false;
  followed.add(declaration);
  try {
    return uses.every((use) => isRejectionCaught(context, use, unit));
  } finally {
    followed.delete(declaration);
  }
};

/** Whether the first use surely runs after the promise got its name, with nothing in between that waits, leaves or throws. */
const isReachedFrom = (context: Context, declaration: ts.VariableDeclaration | ts.ParameterDeclaration, use: ts.Identifier): boolean => {
  const inStatements = (statements: readonly ts.Statement[]): boolean => {
    for (const statement of statements) {
      if (isWithin(use, statement)) return inStatement(statement);
      if (!isHarmless(context, statement)) return false;
    }
    return false;
  };
  const inStatement = (statement: ts.Statement): boolean => {
    if (ts.isBlock(statement)) return inStatements(statement.statements);
    if (ts.isTryStatement(statement)) return isWithin(use, statement.tryBlock) && inStatements(statement.tryBlock.statements);
    if (ts.isVariableStatement(statement)) return inVariables(statement.declarationList.declarations);
    return (ts.isExpressionStatement(statement) || ts.isReturnStatement(statement)) && statement.expression !== undefined && inExpression(statement.expression);
  };
  const inVariables = (all: readonly ts.VariableDeclaration[]): boolean => {
    for (const { initializer } of all) {
      if (initializer && isWithin(use, initializer)) return inExpression(initializer);
      if (initializer && !isHarmless(context, initializer)) return false;
    }
    return false;
  };
  /** From the inside to the outside. What is on the left goes first. */
  const inExpression = (expression: ts.Expression): boolean => {
    for (let node: ts.Node = use; node !== expression; node = node.parent) {
      const { parent } = node;
      const isPassedOn = unwrap(parent as ts.Expression) === unwrap(node as ts.Expression) || ts.isAwaitExpression(parent) || ts.isVoidExpression(parent) || ts.isArrayLiteralExpression(parent) || ts.isPropertyAccessExpression(parent) || ts.isCallExpression(parent);
      const isOperand = ts.isBinaryExpression(parent) && !/^(&&|\|\||\?\?|,)$|=$/.test(ts.tokenToString(parent.operatorToken.kind) ?? "");
      if (!isPassedOn && !isOperand) return false;
      const before = ts.isBinaryExpression(parent) ? [parent.left] : ts.isArrayLiteralExpression(parent) ? parent.elements : ts.isCallExpression(parent) ? [parent.expression, ...parent.arguments] : [];
      if (before.some((other) => other.end <= node.pos && !isHarmless(context, other))) return false;
    }
    return true;
  };
  if (ts.isParameter(declaration)) {
    const { parameters } = declaration.parent as ts.SignatureDeclaration;
    const body = bodyOf(declaration.parent as ts.SignatureDeclaration);
    if (!body || parameters.some(({ initializer, name }) => initializer !== undefined || !ts.isIdentifier(name))) return false;
    return ts.isBlock(body) ? inStatements(body.statements) : isWithin(use, body) && inExpression(body as ts.Expression);
  }
  const list = declaration.parent;
  const statement = list.parent;
  if (!ts.isVariableDeclarationList(list) || !ts.isVariableStatement(statement)) return false;
  const others = list.declarations.slice(list.declarations.indexOf(declaration) + 1);
  if (others.some((other) => isWithin(use, other))) return inVariables(others);
  const { parent } = statement;
  if (!ts.isBlock(parent) || others.some(({ initializer }) => initializer && !isHarmless(context, initializer))) return false;
  return inStatements(parent.statements.slice(parent.statements.indexOf(statement) + 1));
};

/** Whether code neither waits, leaves nor throws. The only calls in it are of functions that give their errors to a promise. */
const isHarmless = (context: Context, node: ts.Node): boolean => {
  if (ts.isFunctionLike(node) || ts.isTypeNode(node)) return true;
  if (ts.isStatement(node) && !ts.isVariableStatement(node) && !ts.isExpressionStatement(node) && !ts.isFunctionDeclaration(node) && !ts.isEmptyStatement(node) && !ts.isInterfaceDeclaration(node) && !ts.isTypeAliasDeclaration(node)) return false;
  if (ts.isAwaitExpression(node) || ts.isYieldExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node) || ts.isClassLike(node) || ts.isSpreadElement(node) || ts.isObjectBindingPattern(node) || ts.isArrayBindingPattern(node)) return false;
  // `toString` in `${box}`, or a getter.
  if (implicitCallsIn(context, node).length > 0) return false;
  if (isPropertyOrElement(node) && propertyOf(context, node)?.declarations?.some(ts.isAccessor)) return false;
  if (ts.isCallExpression(node)) {
    const { targets } = calleeOf(context, node);
    const isAnswered = targets.length > 0 && targets.every((target) => target.kind === "function" && !target.isBound && (isPlainAsync(target.declaration) || (isStandardLibrary(context.program, target.declaration) && mayBePromise(context.checker, context.checker.getTypeAtLocation(node)))));
    if (!isAnswered) return false;
  }
  return !ts.forEachChild(node, (child) => !isHarmless(context, child));
};

/**
 * Whether code waits here for a promise that it did not make itself, and that
 * nothing is known about: a parameter without a tag, or something outside. Who
 * made it may not have cared that it can be rejected.
 */
export const isForeignPromise = (context: Context, node: ts.Identifier | ts.PropertyAccessExpression | ts.ElementAccessExpression, unit: ErrorUnit): boolean => {
  const { checker } = context;
  let { child, parent } = userOf(node);
  while (isPassedOnBy(parent, child) && !isWithin(unit.node, child)) ({ child, parent } = userOf(parent as ts.Expression));
  if (ts.isPropertyAccessExpression(node.parent) && node.parent.name === node) return false;
  const isRunHere = isWithin(unit.node, child);
  // Most arguments are something else.
  if (isCall(parent) && calleeExpressionOf(parent) !== child && !isRunHere && !holdsPromises(checker, checker.getTypeAtLocation(node))) return false;
  if (ts.isForOfStatement(parent) && parent.awaitModifier && parent.expression === child) return !isKnownPromise(context, node, unit) && !isErrorCaught(context, parent, unit);
  const isList = isCall(parent) && calleeExpressionOf(parent) !== child && /^PromiseConstructor\.(all|any|race)$/.test(standardNameOf(context, parent) ?? "");
  const isInList = ts.isArrayLiteralExpression(parent);
  const around = ts.isReturnStatement(parent) ? ts.findAncestor(parent, ts.isFunctionLike) : ts.isArrowFunction(parent) && parent.body === child ? parent : undefined;
  const isWaitedFor =
    isRunHere ||
    isList ||
    ts.isAwaitExpression(parent) ||
    (isInList && isCall(userOf(parent as ts.Expression).parent) && /^PromiseConstructor\./.test(standardNameOf(context, userOf(parent as ts.Expression).parent as Call) ?? "")) ||
    (isCall(parent) && calleeExpressionOf(parent) !== child && standardNameOf(context, parent) === "PromiseConstructor.resolve") ||
    (around !== undefined && isAsync(around)) ||
    (ts.isPropertyAccessExpression(parent) && parent.expression === child && ts.isCallExpression(parent.parent) && /^Promise\.(then|catch|finally)$/.test(standardNameOf(context, parent.parent) ?? ""));
  if (!isWaitedFor) return false;
  const type = checker.getTypeAtLocation(node);
  const isPromise = isCertainlyPromise(checker, type);
  const element = isList && !isPromise ? checker.getIndexTypeOfType(type, ts.IndexKind.Number) : undefined;
  if (!isPromise && !(element && isCertainlyPromise(checker, element))) return false;
  return !isKnownPromise(context, node, unit) && !isRejectionCaught(context, node, unit, !isPromise);
};

const propertyOf = ({ checker }: Context, node: ts.PropertyAccessExpression | ts.ElementAccessExpression): ts.Symbol | undefined => checker.getSymbolAtLocation(ts.isPropertyAccessExpression(node) ? node.name : node.argumentExpression);

/** What a constant holds. */
export const initializerOf = (context: Context, node: ts.Identifier): ts.Expression | undefined => {
  const variable = symbolOf(context.checker, node)?.valueDeclaration;
  return variable && ts.isVariableDeclaration(variable) && ts.isIdentifier(variable.name) && variable.initializer && keepsInitialValue(context.checker, variable) ? variable.initializer : undefined;
};

/** Whether errors of a promise are counted where it was made, or its maker had to show that there are none. */
const isKnownPromise = (context: Context, expression: ts.Expression, unit: ErrorUnit): boolean => {
  const node = unwrap(expression);
  if (ts.isConditionalExpression(node)) return isKnownPromise(context, node.whenTrue, unit) && isKnownPromise(context, node.whenFalse, unit);
  if (ts.isBinaryExpression(node)) return isKnownPromise(context, node.left, unit) && isKnownPromise(context, node.right, unit);
  if (isPropertyOrElement(node)) return propertyOf(context, node)?.declarations?.some((part) => ts.isGetAccessor(part) && part.body !== undefined) ?? false;
  if (!ts.isIdentifier(node)) return true;
  const variable = symbolOf(context.checker, node)?.valueDeclaration;
  if (!variable) return false;
  if (ts.isParameter(variable)) return covers(tagsOf(context, variable), { tag: "noThrow" });
  // For a promise itself, what is outside of it is followed.
  if (!ts.isFunctionLike(unit.node) && ts.isExpression(unit.node) && initializerOf(context, node)) return true;
  return ts.isVariableDeclaration(variable) && variable.initializer !== undefined && isWithin(variable, unit.node) && keepsInitialValue(context.checker, variable) && isKnownPromise(context, variable.initializer, unit);
};

/** For a promise that is made of others: what one of those is that has a name, if it is made outside of this. */
export const outerPromiseOf = (context: Context, node: ts.Identifier, unit: ErrorUnit): ts.Expression | undefined => {
  if (!isRead(node)) return undefined;
  const variable = symbolOf(context.checker, node)?.valueDeclaration;
  if (!variable || isWithin(variable, unit.node) || !holdsPromises(context.checker, context.checker.getTypeAtLocation(node))) return undefined;
  const initializer = initializerOf(context, node);
  return initializer && !isRejectionCaught(context, node, unit) ? unwrap(initializer) : undefined;
};

const holdsPromises = (checker: ts.TypeChecker, type: ts.Type): boolean => mayBePromise(checker, type) || mayBePromise(checker, checker.getIndexTypeOfType(type, ts.IndexKind.Number) ?? checker.getNeverType());

/** Not for a type that only could be one, such as that of `value` in `<T>(value: T) => value`. */
export const isCertainlyPromise = (checker: ts.TypeChecker, type: ts.Type): boolean =>
  type.isUnion() ? type.types.some((part) => isCertainlyPromise(checker, part)) : (type.flags & ts.TypeFlags.Instantiable) === 0 && mayBePromise(checker, type);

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

/** An error in an `async` generator goes to the loop that reads it. */
export const isPlainAsync = (declaration: ts.SignatureDeclaration): boolean => isAsync(declaration) && !isGenerator(declaration);

export const isGenerator = (declaration: ts.SignatureDeclaration): boolean => "asteriskToken" in declaration && declaration.asteriskToken !== undefined;

/** A generator runs where it is read. That is only clear if it happens at the call. */
const isReadInPlace = (call: Call): boolean => {
  const { child, parent } = userOf(call);
  return (ts.isForOfStatement(parent) && parent.expression === child) || ts.isSpreadElement(parent);
};

export const mayReturnPromise = (checker: ts.TypeChecker, declaration: ts.SignatureDeclaration): boolean => {
  const signature = bodyOf(declaration) ? checker.getSignatureFromDeclaration(declaration) : undefined;
  return signature !== undefined && mayBePromise(checker, checker.getReturnTypeOfSignature(signature));
};

export const mayBePromise = (checker: ts.TypeChecker, type: ts.Type): boolean => {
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
