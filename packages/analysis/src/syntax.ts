/** Helpers to read a TypeScript syntax tree. */
import ts from "@pure-program/typescript";

export type Call = ts.CallExpression | ts.NewExpression | ts.TaggedTemplateExpression;

export const isPropertyOrElement = (node: ts.Node): node is ts.PropertyAccessExpression | ts.ElementAccessExpression =>
  ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node);

const MUTATORS = new Set(
  "add assign clear copyWithin delete fill pop push reverse set shift sort splice unshift".split(" "),
);

export const isMutatorName = (call: ts.CallExpression): boolean => {
  const callee = unwrap(call.expression);
  return ts.isPropertyAccessExpression(callee) && MUTATORS.has(callee.name.text);
};

/** The variable in `variable.a[0].b`. */
export const rootOf = (expression: ts.Expression): ts.Expression => {
  const node = unwrap(expression);
  return isPropertyOrElement(node) ? rootOf(node.expression) : node;
};

/** The object that a call changes, if the function that is called changes one. */
export const changedObject = (checker: ts.TypeChecker, call: Call): ts.Expression | undefined => {
  if (!ts.isCallExpression(call)) return undefined;
  const callee = unwrap(call.expression);
  if (!ts.isPropertyAccessExpression(callee)) return undefined;
  // `Object.assign(target, source)` changes its argument.
  const isObjectConstructor = checker.getTypeAtLocation(callee.expression).symbol?.name === "ObjectConstructor";
  return isObjectConstructor ? call.arguments[0] : callee.expression;
};

/** What a node assigns to, if it is an assignment. */
export const assignmentTargets = (node: ts.Node): ts.Expression[] => {
  if (ts.isBinaryExpression(node) && isAssignmentOperator(node.operatorToken.kind)) return targetsIn(node.left);
  if (ts.isDeleteExpression(node)) return [node.expression];
  if (
    (ts.isPrefixUnaryExpression(node) || ts.isPostfixUnaryExpression(node)) &&
    (node.operator === ts.SyntaxKind.PlusPlusToken || node.operator === ts.SyntaxKind.MinusMinusToken)
  ) {
    return [node.operand];
  }
  if ((ts.isForOfStatement(node) || ts.isForInStatement(node)) && !ts.isVariableDeclarationList(node.initializer)) {
    return targetsIn(node.initializer);
  }
  return [];
};

export const isAssignmentOperator = (kind: ts.SyntaxKind): boolean =>
  kind >= ts.SyntaxKind.FirstAssignment && kind <= ts.SyntaxKind.LastAssignment;

/** Takes apart destructuring, such as `[a, b.c] = pair`. */
const targetsIn = (target: ts.Expression): ts.Expression[] => {
  const node = unwrap(target);
  if (ts.isArrayLiteralExpression(node)) return node.elements.flatMap(targetsIn);
  if (ts.isObjectLiteralExpression(node)) {
    return node.properties.flatMap((property) => {
      if (ts.isPropertyAssignment(property)) return targetsIn(property.initializer);
      if (ts.isShorthandPropertyAssignment(property)) return [property.name];
      return ts.isSpreadAssignment(property) ? targetsIn(property.expression) : [];
    });
  }
  if (ts.isSpreadElement(node)) return targetsIn(node.expression);
  // A default value: `[a = 1] = list`.
  if (ts.isBinaryExpression(node)) return targetsIn(node.left);
  return ts.isOmittedExpression(node) ? [] : [node];
};

/** Whether a variable always holds the value from its declaration. */
export const keepsInitialValue = (checker: ts.TypeChecker, declaration: ts.VariableDeclaration): boolean => {
  if (isConst(declaration)) return true;
  // `var` can declare the same variable again, with another value.
  const { declarations = [] } = checker.getSymbolAtLocation(declaration.name) ?? {};
  if (declarations.filter(ts.isVariableDeclaration).length > 1) return false;
  const file = declaration.getSourceFile();
  // Other scripts can assign to a global variable.
  const isGlobal =
    !ts.isExternalModule(file) && !isJavaScript(file) && !ts.findAncestor(declaration, ts.isFunctionLike);
  return !isGlobal && !assignedVariables(checker, file).has(declaration);
};

/**
 * Whether a variable holds the value from its declaration whenever it can be
 * called: `defineProperty = null`, after a test in which it failed, leaves
 * nothing to call.
 */
export const keepsFunction = (checker: ts.TypeChecker, declaration: ts.VariableDeclaration): boolean => {
  if (keepsInitialValue(checker, declaration)) return true;
  const { declarations = [] } = checker.getSymbolAtLocation(declaration.name) ?? {};
  const file = declaration.getSourceFile();
  // Outside of a function, other scripts could assign to it.
  if (declarations.length > 1 || (!ts.isExternalModule(file) && !isJavaScript(file))) return false;
  return assignedVariables(checker, file).get(declaration) === "nothing to call";
};

/**
 * The function that a declaration replaces, which JavaScript allows outside of
 * modules: `function f() { ... } var f = ...`, or another `f` inside of a block.
 */
const replacedFunction = (node: ts.Node): ts.FunctionDeclaration | undefined => {
  const isVariable = ts.isVariableDeclaration(node) && node.initializer !== undefined && !(ts.getCombinedNodeFlags(node) & ts.NodeFlags.BlockScoped);
  const isInBlock = ts.isFunctionDeclaration(node) && ts.isBlock(node.parent) && !ts.isFunctionLike(node.parent.parent);
  if (!(isVariable || isInBlock) || !node.name || !ts.isIdentifier(node.name) || !isJavaScript(node.getSourceFile())) return undefined;
  const { text } = node.name;
  const container = ts.findAncestor(node.parent, (outer) => ts.isSourceFile(outer) || ts.isFunctionLike(outer))!;
  const statements = ts.isSourceFile(container) ? container.statements : "body" in container && container.body && ts.isBlock(container.body as ts.Node) ? (container.body as ts.Block).statements : [];
  return [...statements].filter(ts.isFunctionDeclaration).findLast(({ name, body }) => name?.text === text && body !== undefined);
};

const assignedVariablesOf = new WeakMap<ts.SourceFile, Map<ts.Node, "nothing to call" | "anything">>();

export const assignedVariables = (checker: ts.TypeChecker, file: ts.SourceFile): Map<ts.Node, "nothing to call" | "anything"> => {
  let assigned = assignedVariablesOf.get(file);
  if (!assigned) {
    assigned = new Map();
    const visit = (node: ts.Node): void => {
      for (const target of assignmentTargets(node)) {
        const name = unwrap(target);
        const declaration = ts.isIdentifier(name) ? symbolOf(checker, name)?.valueDeclaration : undefined;
        // `var run = require("./run")` stands for what is in the other module, but it is that variable that changes.
        const variable = ts.isIdentifier(name) ? checker.getSymbolAtLocation(name)?.declarations?.find((each) => ts.isVariableDeclaration(each) || ts.isBindingElement(each)) : undefined;
        if (variable && variable !== declaration) assigned!.set(variable, "anything");
        if (!declaration) continue;
        const value = ts.isBinaryExpression(node) && node.operatorToken.kind === ts.SyntaxKind.EqualsToken && unwrap(node.left) === name ? unwrap(node.right) : undefined;
        const isNothing = value !== undefined && (isEmpty(value) || value.kind === ts.SyntaxKind.FalseKeyword) && assigned!.get(declaration) !== "anything";
        assigned!.set(declaration, isNothing ? "nothing to call" : "anything");
      }
      const earlier = replacedFunction(node);
      if (earlier) assigned!.set(earlier, "anything");
      ts.forEachChild(node, visit);
    };
    visit(file);
    assignedVariablesOf.set(file, assigned);
  }
  return assigned;
};

/** Whether code assigns to the name of a variable, a function or a class in its file. */
export const isAssignedVariable = (checker: ts.TypeChecker, declaration: ts.Declaration): boolean =>
  !declaration.getSourceFile().isDeclarationFile && assignedVariables(checker, declaration.getSourceFile()).has(declaration);

export const isFunctionLiteral = (node: ts.Node): node is ts.ArrowFunction | ts.FunctionExpression =>
  ts.isArrowFunction(node) || ts.isFunctionExpression(node);

/** Removes syntax that does not change the value: `(f)`, `f!`, `f as T`. */
export const unwrap = (expression: ts.Expression): ts.Expression =>
  ts.isParenthesizedExpression(expression) ||
  ts.isNonNullExpression(expression) ||
  ts.isAssertionExpression(expression) ||
  ts.isSatisfiesExpression(expression)
    ? unwrap(expression.expression)
    : expression;

/** The expression with everything around it that does not change its value, such as parentheses. */
export const outermost = (expression: ts.Expression): ts.Expression => {
  const { parent } = expression;
  const isAround = ts.isParenthesizedExpression(parent) || ts.isNonNullExpression(parent) || ts.isAssertionExpression(parent) || ts.isSatisfiesExpression(parent);
  return isAround ? outermost(parent) : expression;
};

const declaredIn = new WeakMap<ts.SourceFile, { name: ts.Identifier; scope: ts.Node }[]>();

/** What declares the name `exports` or `module` around this place, if anything does. */
const declarationNamed = (name: ts.Identifier): ts.Identifier | undefined => {
  const file = name.getSourceFile();
  let declared = declaredIn.get(file);
  if (!declared) {
    const found: { name: ts.Identifier; scope: ts.Node }[] = [];
    const visit = (node: ts.Node): void => {
      const isDeclared = ts.isParameter(node) || ts.isVariableDeclaration(node) || ts.isBindingElement(node) || ts.isFunctionDeclaration(node) || ts.isClassDeclaration(node) || ts.isFunctionExpression(node);
      if (isDeclared && node.name && ts.isIdentifier(node.name) && /^(exports|module)$/.test(node.name.text)) {
        found.push({ name: node.name, scope: ts.isFunctionExpression(node) ? node : (ts.findAncestor(ts.isParameter(node) ? node : node.parent, ts.isFunctionLike) ?? file) });
      }
      ts.forEachChild(node, visit);
    };
    visit(file);
    declaredIn.set(file, (declared = found));
  }
  // The one in the innermost function comes last.
  return declared.findLast((other) => other.name.text === name.text && isWithin(name, other.scope))?.name;
};

/** Whether `exports` or `module` is what the file gets, and not a parameter or variable that is called the same. */
export const isOfModule = (name: ts.Identifier): boolean => declarationNamed(name) === undefined;

/** TypeScript takes `exports` in `exports.x = 1`, and `module`, for those of the file, also if a parameter is called that. */
const isExportsOfOther = (node: ts.Node): boolean =>
  ts.isIdentifier(node) && /^(exports|module)$/.test(node.text) && isJavaScript(node.getSourceFile()) && ts.isPropertyAccessExpression(node.parent) && node.parent.expression === node && !isOfModule(node);

/** The variable, function or property that is referred to, also if it is imported. */
export const symbolOf = (checker: ts.TypeChecker, node: ts.Identifier | ts.PropertyAccessExpression): ts.Symbol | undefined => {
  // In `{ f }`, the name stands for both the new property and the variable.
  const symbol = isExportsOfOther(node)
    ? checker.getSymbolAtLocation(declarationNamed(node as ts.Identifier)!)
    : ts.isShorthandPropertyAssignment(node.parent)
    ? checker.getShorthandAssignmentValueSymbol(node.parent)
    : checker.getSymbolAtLocation(node);
  return symbol && symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol;
};

/**
 * The name of a property that is written as a literal, or kept in a variable that
 * never changes, as in `Object[PROTOTYPE]`. Undefined if it is not clear.
 */
export const constantName = (checker: ts.TypeChecker, expression: ts.Expression, seen: readonly ts.Node[] = []): string | undefined => {
  const node = unwrap(expression);
  if (ts.isStringLiteralLike(node) || ts.isNumericLiteral(node)) return node.text;
  const declaration = ts.isIdentifier(node) ? symbolOf(checker, node)?.valueDeclaration : undefined;
  if (!declaration || !ts.isVariableDeclaration(declaration) || !declaration.initializer || seen.includes(declaration)) return undefined;
  return keepsInitialValue(checker, declaration) ? constantName(checker, declaration.initializer, [...seen, declaration]) : undefined;
};

/** The same for `object.name` and `object[name]`. */
export const accessedName = (checker: ts.TypeChecker, node: ts.PropertyAccessExpression | ts.ElementAccessExpression): string | undefined =>
  ts.isPropertyAccessExpression(node) ? (ts.isIdentifier(node.name) ? node.name.text : undefined) : constantName(checker, node.argumentExpression);

export const isJavaScript = (file: ts.SourceFile): boolean => /\.[cm]?jsx?$/.test(file.fileName);

const isConst = (declaration: ts.VariableDeclaration): boolean =>
  (ts.getCombinedNodeFlags(declaration) & ts.NodeFlags.Const) !== 0;

export const bodyOf = (declaration: ts.SignatureDeclaration): ts.Node | undefined =>
  "body" in declaration ? declaration.body : undefined;

/** Whether something is declared in the types of the browser. */
export const isFromBrowser = (program: ts.Program, declaration: ts.Declaration): boolean => {
  const file = declaration.getSourceFile();
  return program.isSourceFileDefaultLibrary(file) && /lib\.dom\.[^/]*$/.test(file.fileName);
};

export const isStandardLibrary = (program: ts.Program, declaration: ts.Declaration): boolean =>
  program.isSourceFileDefaultLibrary(declaration.getSourceFile());

const mistaken = new WeakMap<ts.SourceFile, ReadonlySet<string>>();

/**
 * The names of a file that TypeScript takes for global ones, because a file
 * without any import or export shares its variables with all others:
 * `const Math = { ... }`.
 */
export const mistakenForGlobal = (program: ts.Program, file: ts.SourceFile): ReadonlySet<string> => {
  const known = mistaken.get(file);
  if (known) return known;
  const names = new Set<string>();
  mistaken.set(file, names);
  if (ts.isExternalModule(file) || file.isDeclarationFile || (file as { commonJsModuleIndicator?: unknown }).commonJsModuleIndicator !== undefined) return names;
  const checker = program.getTypeChecker();
  const add = (name: ts.Node | undefined): void => {
    if (!name || !ts.isIdentifier(name)) return;
    const global = checker.resolveName(name.text, undefined, ts.SymbolFlags.Value, false);
    if (global?.declarations?.some((declaration) => isStandardLibrary(program, declaration))) names.add(name.text);
  };
  const visit = (node: ts.Node): void => {
    if (ts.isVariableDeclaration(node) || ts.isBindingElement(node)) add(node.name);
    if (ts.isClassDeclaration(node) || ts.isFunctionDeclaration(node) || ts.isModuleDeclaration(node) || ts.isEnumDeclaration(node)) return add(node.name);
    if (!ts.isFunctionLike(node)) ts.forEachChild(node, visit);
  };
  visit(file);
  return names;
};

/** Whether this is `null` or `undefined`, as it is written. */
export const isEmpty = (expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  return node.kind === ts.SyntaxKind.NullKeyword || (ts.isIdentifier(node) && node.text === "undefined");
};

/** Whether a node is a part of another one, or the same. */
export const isWithin = (node: ts.Node, container: ts.Node): boolean =>
  ts.findAncestor(node, (ancestor) => ancestor === container) !== undefined;

export const argumentsOf = (call: Call): readonly ts.Expression[] => {
  if (!ts.isTaggedTemplateExpression(call)) return call.arguments ?? [];
  return ts.isTemplateExpression(call.template) ? call.template.templateSpans.map((span) => span.expression) : [];
};

const returned = new WeakMap<ts.SignatureDeclaration, ts.Expression[]>();

/** What a function returns. */
/** The decorators of a class or a part of it, with those of its parameters. They run when the class is defined. */
export const decoratorsOf = (node: ts.Node): readonly ts.Decorator[] => [
  ...((ts.canHaveDecorators(node) && ts.getDecorators(node)) || []),
  ...(ts.isFunctionLike(node) ? node.parameters.flatMap(decoratorsOfParameter) : []),
];

/** Only the older kind of decorators can have these, which TypeScript does not count as such otherwise. */
const decoratorsOfParameter = ({ modifiers }: ts.ParameterDeclaration): readonly ts.Decorator[] => modifiers?.filter(ts.isDecorator) ?? [];

export const returnedBy = (declaration: ts.SignatureDeclaration): readonly ts.Expression[] => {
  const body = bodyOf(declaration);
  if (!body) return [];
  if (!ts.isBlock(body)) return [body as ts.Expression];
  const known = returned.get(declaration);
  if (known) return known;
  const found: ts.Expression[] = [];
  returned.set(declaration, found);
  const visit = (node: ts.Node): void => {
    if (ts.isFunctionLike(node)) return;
    if (ts.isReturnStatement(node) && node.expression) found.push(node.expression);
    ts.forEachChild(node, visit);
  };
  visit(body);
  return found;
};

/** Whether this is `f.call(...)` or `f.apply(...)`, so that the arguments are in other places. */
export const isIndirect = (call: Call): boolean => {
  if (!ts.isCallExpression(call)) return false;
  const method = unwrap(call.expression);
  return ts.isPropertyAccessExpression(method) && /^(call|apply)$/.test(method.name.text);
};

/** Whether nothing that can change something runs before this, in the file or in this node around it. */
export const isFirst = (node: ts.Node, within?: ts.Node): boolean => {
  const { parent } = node;
  if (!parent || node === within) return true;
  if (ts.isFunctionLike(node) && !isCalledInPlace(node)) return false;
  if (ts.isIterationStatement(parent, false) || ts.isTryStatement(parent) || ts.isSwitchStatement(parent) || ts.isClassLike(parent) || ts.isLabeledStatement(parent)) return false;
  const before: ts.Node[] = [];
  ts.forEachChild(parent, (child) => {
    // What a function is called with comes before what it does.
    if (child !== node && (child.pos < node.pos || ts.isCallExpression(parent))) before.push(child);
  });
  const isBranch = (ts.isIfStatement(parent) && parent.expression !== node) || (ts.isConditionalExpression(parent) && parent.condition !== node);
  return (isBranch ? [ts.isIfStatement(parent) ? parent.expression : (parent as ts.ConditionalExpression).condition] : before).every(isHarmless) && isFirst(parent, within);
};

/** Whether this only asks for something, and calls and changes nothing. */
const isHarmless = (node: ts.Node): boolean => {
  if (ts.isFunctionLike(node)) return ts.isFunctionDeclaration(node) || ts.isFunctionExpression(node) || ts.isArrowFunction(node);
  if (ts.isBinaryExpression(node) && node.operatorToken.kind >= ts.SyntaxKind.FirstAssignment && node.operatorToken.kind <= ts.SyntaxKind.LastAssignment) return false;
  if (ts.isPostfixUnaryExpression(node) || (ts.isPrefixUnaryExpression(node) && node.operator !== ts.SyntaxKind.ExclamationToken)) return false;
  const isAsking = ts.isStatement(node) ? ts.isExpressionStatement(node) || ts.isVariableStatement(node) || ts.isEmptyStatement(node) : !(ts.isCallExpression(node) || ts.isNewExpression(node) || ts.isTaggedTemplateExpression(node) || ts.isDeleteExpression(node) || ts.isClassLike(node) || ts.isAwaitExpression(node) || ts.isYieldExpression(node) || ts.isSpreadElement(node) || ts.isObjectBindingPattern(node) || ts.isArrayBindingPattern(node) || ts.isTemplateExpression(node));
  return isAsking && !ts.forEachChild(node, (child) => !isHarmless(child));
};

/** `(function () { ... })()`, which runs once, if what is around it does. */
const isCalledInPlace = (node: ts.Node): boolean => {
  let outer = node;
  while (ts.isParenthesizedExpression(outer.parent)) outer = outer.parent;
  if (ts.isPropertyAccessExpression(outer.parent) && outer.parent.name.text === "call") outer = outer.parent;
  const isOnce = ts.isArrowFunction(node) || (ts.isFunctionExpression(node) && node.name === undefined && !node.asteriskToken);
  return isOnce && !(ts.getCombinedModifierFlags(node) & ts.ModifierFlags.Async) && ts.isCallExpression(outer.parent) && outer.parent.expression === outer;
};

export const isAsync = (declaration: ts.SignatureDeclaration): boolean => (ts.getCombinedModifierFlags(declaration) & ts.ModifierFlags.Async) !== 0;

/** For `pattern.lastIndex = value` and `{ length: value }`, the value, which regular expressions and lists turn into a number when they use it. */
export const numberSet = (node: ts.Node): ts.Expression | undefined => {
  const value = setAsNumber(node);
  const plain = value && unwrap(value);
  // `List.prototype.length = function () { ... }` is a method, not a number.
  return plain && (ts.isFunctionLike(plain) || (ts.isPropertyAccessExpression(plain) && plain.name.text === "length")) ? undefined : value;
};

const setAsNumber = (node: ts.Node): ts.Expression | undefined => {
  if (ts.isPropertyAssignment(node)) return node.name.getText() === "length" ? node.initializer : undefined;
  if (ts.isShorthandPropertyAssignment(node)) return node.name.text === "length" ? node.name : undefined;
  if (!ts.isBinaryExpression(node) || node.operatorToken.kind !== ts.SyntaxKind.EqualsToken) return undefined;
  const target = unwrap(node.left);
  const name = ts.isPropertyAccessExpression(target) ? target.name.text : ts.isElementAccessExpression(target) && ts.isStringLiteralLike(target.argumentExpression) ? target.argumentExpression.text : undefined;
  return name === "lastIndex" || name === "length" ? node.right : undefined;
};

/** Whether this is a method that is called right here: `box.reset()`, `(box.reset)()` or ``box.reset`now` ``. */
export const isCalled = (method: ts.Expression): boolean => {
  let node = method;
  while (ts.isExpression(node.parent) && unwrap(node.parent) === method) node = node.parent;
  const { parent } = node;
  return (ts.isCallExpression(parent) && parent.expression === node) || (ts.isTaggedTemplateExpression(parent) && parent.tag === node);
};

/** Adds to the list under a key. Copying the list each time would take forever for a package with thousands of files. */
export const addTo = <K, T>(map: Map<K, T[]>, key: K, ...items: readonly T[]): void => {
  const list = map.get(key);
  if (list) for (const item of items) list.push(item);
  else map.set(key, [...items]);
};
