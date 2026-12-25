/** The type checker of TypeScript, for an analysis that asks it the same questions many times. */
import ts from "@pure-program/typescript";
import { codeFilesOf } from "./program-files.js";
import { addTo, assignmentTargets, unwrap } from "./syntax.js";

const checkers = new WeakMap<ts.Program, ts.TypeChecker>();

/**
 * The type checker of a program, which remembers what it answered. TypeScript
 * finds most types only once, but still takes time to look them up again. The
 * answers cannot change, because a changed file leads to a new program.
 */
export const checkerOf = (program: ts.Program): ts.TypeChecker => {
  const known = checkers.get(program);
  if (known) return known;
  const checker = program.getTypeChecker();
  const remembering: ts.TypeChecker = {
    ...checker,
    getTypeAtLocation: remember((node: ts.Node) => provenType(checker, node)),
    getSymbolAtLocation: remember(checker.getSymbolAtLocation),
    getAliasedSymbol: remember(checker.getAliasedSymbol),
    getFullyQualifiedName: remember(checker.getFullyQualifiedName),
    getPropertiesOfType: remember(checker.getPropertiesOfType),
  };
  checkers.set(program, remembering);
  return remembering;
};

/**
 * In JavaScript, TypeScript takes `items` in `(items = null) => ...` for `null`,
 * and the same for `{ items: null }`. That is only where it starts, and nothing
 * checks what is put there. So it can be anything.
 */
const provenType = (checker: ts.TypeChecker, node: ts.Node): ts.Type => {
  const type = checker.getTypeAtLocation(node);
  if (!(node.flags & ts.NodeFlags.JavaScriptFile) || !(ts.isIdentifier(node) || ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node))) return type;
  const { Null, Undefined, Void, Never, Any, Unknown, Object: IsObject, Instantiable, NonPrimitive } = ts.TypeFlags;
  const parts = type.isUnion() ? type.types : [type];
  // After `if (items)`, nothing is left of `null`.
  if (parts.every(({ flags }) => flags & (Null | Undefined | Void | Never))) {
    if (ts.isIdentifier(node) && node.text === "undefined") return type;
    empty.add(node);
    return checker.getAnyType();
  }
  if (type.flags & (Any | Unknown)) return type;
  if (!ts.isIdentifier(node) || parts.some(({ flags }) => flags & (Any | Unknown | IsObject | Instantiable | NonPrimitive)) || type.isIntersection()) return type;
  const declaration = checker.getSymbolAtLocation(node)?.valueDeclaration;
  const isDefault = declaration !== undefined && (ts.isParameter(declaration) || ts.isBindingElement(declaration)) && declaration.initializer !== undefined;
  return isDefault && !ts.getJSDocType(declaration) ? checker.getAnyType() : type;
};

interface Replacement {
  /** Undefined if that is not clear, as in `[list] = lists`. */
  value: ts.Expression | undefined;
  /** The function or file that does it. */
  by: ts.Node;
}

const replacements = new WeakMap<ts.SourceFile, Map<ts.Symbol, Replacement[]>>();

const containerOf = (node: ts.Node): ts.Node => ts.findAncestor(node.parent, (parent) => ts.isFunctionLike(parent) || ts.isSourceFile(parent))!;

/** Everything that a file assigns to variables and properties. */
const replacementsIn = (checker: ts.TypeChecker, file: ts.SourceFile): Map<ts.Symbol, Replacement[]> => {
  const known = replacements.get(file);
  if (known) return known;
  const found = new Map<ts.Symbol, Replacement[]>();
  const visit = (node: ts.Node): void => {
    // `size += 1` and `size++` always give a text or a number.
    const isCounted = ts.isPrefixUnaryExpression(node) || ts.isPostfixUnaryExpression(node) || (ts.isBinaryExpression(node) && !/^(\|\||&&|\?\?)?=$/.test(node.operatorToken.getText()));
    for (const each of isCounted ? [] : assignmentTargets(node)) {
      const target = unwrap(each);
      if (!ts.isIdentifier(target) && !ts.isPropertyAccessExpression(target)) continue;
      const symbol = checker.getSymbolAtLocation(target);
      const value = ts.isBinaryExpression(node) && unwrap(node.left) === target ? node.right : undefined;
      if (symbol) addTo(found, symbol, { value, by: containerOf(node) });
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  replacements.set(file, found);
  return found;
};

const empty = new WeakSet<ts.Node>();

/** Whether all that TypeScript knows about something in JavaScript is that it starts as `null` or `undefined`. */
export const startsEmpty = (checker: ts.TypeChecker, node: ts.Node): boolean => {
  checker.getTypeAtLocation(node);
  return empty.has(node);
};

/** Whether nothing else can run between where a variable gets its value and here, as in `let name = "en"; const texts = {}; texts[name] = box`. */
const isSetRightBefore = (program: ts.Program, checker: ts.TypeChecker, node: ts.Identifier, symbol: ts.Symbol, all: readonly Replacement[]): boolean => {
  const statement = ts.findAncestor(node, ts.isStatement);
  if (!statement || !(ts.isBlock(statement.parent) || ts.isSourceFile(statement.parent)) || containerOf(statement) !== containerOf(node)) return false;
  const { statements } = statement.parent;
  let isSet = false;
  let isClear = true;
  const visit = (part: ts.Node): void => {
    // From here on, it does not matter.
    if (part === node || part.pos >= node.pos) return;
    const isWrite = (target: ts.Node): boolean => ts.isIdentifier(target) && checker.getSymbolAtLocation(target) === symbol;
    if (ts.isVariableDeclaration(part) && isWrite(part.name)) {
      if (part.initializer) visit(part.initializer);
      [isSet, isClear] = [part.initializer !== undefined, true];
    } else if (ts.isBinaryExpression(part) && part.operatorToken.kind === ts.SyntaxKind.EqualsToken && isWrite(unwrap(part.left))) {
      visit(part.right);
      [isSet, isClear] = [true, true];
    } else if (bodyRunHere(part)) {
      const body = bodyRunHere(part)!;
      if (all.some(({ by }) => by === body.parent)) isClear = false;
      else visit(body);
      (part as ts.CallExpression).arguments.forEach(visit);
    } else if (runsNothing(part) || (isAccess(part) && !hasAccessors(program))) ts.forEachChild(part, visit);
    else if (!ts.isFunctionLike(part)) isClear = false;
  };
  for (const each of statements.slice(0, statements.indexOf(statement) + 1)) visit(each);
  return isSet && isClear;
};

const isAccess = (node: ts.Node): boolean => ts.isPropertyAccessExpression(node) || ts.isElementAccessExpression(node);

const ACCESSOR = /\b[gs]et(\s+[\w$\\/]|\s*[[#\\/]|\s*("(\\.|[^"\\])*"|'(\\.|[^'\\])*')\s*\()|\bdefinePropert(y|ies)\b|\bProxy\b|__define[GS]etter__/;
const accessors = new WeakMap<ts.Program, boolean>();

/** Whether reading or writing a property can run code. This goes by the text, so it also counts what only looks like that. */
const hasAccessors = (program: ts.Program): boolean => {
  let isFound = accessors.get(program);
  if (isFound === undefined) {
    const texts = codeFilesOf(program).map((file) => file.text);
    // `Object.create(box, { name: { get: read } })` makes one too.
    isFound = texts.some((text) => ACCESSOR.test(text)) || (texts.some((text) => /\bcreate\b/.test(text)) && texts.some((text) => /\b[gs]et\b/.test(text)));
    accessors.set(program, isFound);
  }
  return isFound;
};

/** The body of a function that is called right where it is written: `(function () { ... })()` and `[1, 2].forEach((item) => { ... })`. */
const bodyRunHere = (node: ts.Node): ts.Node | undefined => {
  if (!ts.isCallExpression(node)) return undefined;
  const callee = unwrap(node.expression);
  const isLoop = ts.isPropertyAccessExpression(callee) && callee.name.text === "forEach" && ts.isArrayLiteralExpression(unwrap(callee.expression)) && node.arguments.length === 1;
  const run = isLoop ? unwrap(node.arguments[0]!) : callee;
  return ts.isFunctionExpression(run) || ts.isArrowFunction(run) ? run.body : undefined;
};

/** Whether this does nothing but what its parts do. */
const runsNothing = (node: ts.Node): boolean =>
  ts.isIdentifier(node) ||
  ts.isToken(node) ||
  ts.isLiteralExpression(node) ||
  ts.isParenthesizedExpression(node) ||
  ts.isVariableStatement(node) ||
  ts.isVariableDeclarationList(node) ||
  (ts.isVariableDeclaration(node) && ts.isIdentifier(node.name)) ||
  ts.isExpressionStatement(node) ||
  ts.isReturnStatement(node) ||
  ts.isBlock(node) ||
  ts.isArrayLiteralExpression(node) ||
  ts.isObjectLiteralExpression(node) ||
  ts.isPropertyAssignment(node) ||
  ts.isShorthandPropertyAssignment(node) ||
  (ts.isBinaryExpression(node) && /^(=|,)$/.test(node.operatorToken.getText()));

/**
 * Whether a function can have put an object there that TypeScript does not know
 * of. After `list = [1]`, it takes `list` for a list, also when `reset()` has
 * given it another value since.
 */
export const isOutdated = ({ program, checker }: { program: ts.Program; checker: ts.TypeChecker }, expression: ts.Expression): boolean => {
  const node = unwrap(expression);
  if (!(node.flags & ts.NodeFlags.JavaScriptFile) || !(ts.isIdentifier(node) || ts.isPropertyAccessExpression(node))) return false;
  const symbol = checker.getSymbolAtLocation(node);
  const all = symbol && replacementsIn(checker, node.getSourceFile()).get(symbol);
  if (!all) return false;
  const type = checker.getTypeAtLocation(node);
  const own = containerOf(node);
  if (ts.isIdentifier(node) && isSetRightBefore(program, checker, node, symbol, all)) return false;
  const { Any, Unknown, Object: IsObject, Instantiable, NonPrimitive } = ts.TypeFlags;
  const isOther = (part: ts.Type): boolean =>
    part.isUnion() ? part.types.some(isOther) : (part.flags & (Any | Unknown | IsObject | Instantiable | NonPrimitive)) !== 0 && !(part.symbol && (type.isUnion() ? type.types : [type]).some((mine) => mine.symbol === part.symbol));
  return all.some(({ value, by }) => by !== own && (value === undefined || isOther(checker.getTypeAtLocation(value))));
};

const remember = <Key, Answer>(ask: (key: Key) => Answer): ((key: Key) => Answer) => {
  const answers = new Map<Key, Answer>();
  return (key) => {
    const known = answers.get(key);
    if (known !== undefined || answers.has(key)) return known as Answer;
    const answer = ask(key);
    answers.set(key, answer);
    return answer;
  };
};
