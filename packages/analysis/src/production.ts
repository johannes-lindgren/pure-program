/** Leaves out the code of a package that never runs, as bundlers do. */
import { dirname } from "node:path";
import ts from "typescript";
import { assignmentTargets, isPropertyOrElement, unwrap } from "./syntax.js";

interface Edit {
  start: number;
  end: number;
  text: string;
}

/** What a condition is in production. */
interface Known {
  value: unknown;
  /** Whether it has nothing else in it, so that it can be left out as a whole. */
  isOnly: boolean;
}

/**
 * Leaves out what depends on the kind of module, and with `productionOnly`, what
 * only runs in development. All lines keep their number.
 */
export const withoutDeadCode = (file: ts.SourceFile, options: ts.ScriptTarget | ts.CreateSourceFileOptions, productionOnly: boolean): ts.SourceFile => {
  // Code that sets it itself is left as it is.
  const isProduction = productionOnly && file.text.includes("NODE_ENV") && !/\bprocess\.env(?:\.NODE_ENV)?\s*=(?!=)/.test(file.text);
  const isUniversal = /\b(?:typeof exports|typeof require|module|define)\b/.test(file.text) && isCommonJs(file);
  if (!isProduction && !isUniversal && !ASKS_FOR_STANDARD.test(file.text)) return file;
  const source = ts.createSourceFile(file.fileName, file.text, options, true);
  const variables: Facts = { declarations: variablesIn(source), assigned: assignedIn(source), isProduction, isCommonJs: isUniversal };

  const edits: Edit[] = [];
  const replace = (start: number, end: number, text = ""): void => {
    const lines = source.text.slice(start, end).replace(/[^\n]/g, "");
    edits.push({ start, end, text: text === "(" ? lines + text : text + lines });
  };
  const known = (node: ts.Expression): Known | undefined => valueOf(variables, node);
  const startOf = (node: ts.Node): number => node.getStart(source);

  /** Only the part that has the value is left. */
  const keepOnly = (whole: ts.Expression, part: ts.Expression): void => {
    // Without a semicolon before it, `(` would call the line above.
    const isStatement = ts.isExpressionStatement(whole.parent);
    if (isStatement) edits.push({ start: startOf(whole), end: startOf(whole), text: ";" });
    // Nothing may come between `return` and its value but spaces.
    edits.push({ start: startOf(whole), end: startOf(whole), text: "(" });
    replace(startOf(whole), startOf(part));
    replace(part.end, whole.end, ")");
    visit(part);
  };

  const visitIf = (node: ts.IfStatement, condition: Known): void => {
    const [live, dead] = condition.value ? [node.thenStatement, node.elseStatement] : [node.elseStatement, node.thenStatement];
    if (condition.isOnly) {
      if (!live) replace(startOf(node), node.end, "{}");
      else {
        replace(startOf(node), startOf(live));
        replace(live.end, node.end);
      }
    } else {
      visit(node.expression);
      if (dead) replace(startOf(dead), dead.end, "{}");
    }
    if (live) visit(live);
  };

  const visit = (node: ts.Node): void => {
    if (ts.isIfStatement(node)) {
      const condition = known(node.expression);
      if (condition) return visitIf(node, condition);
    }
    if (ts.isConditionalExpression(node)) {
      const condition = known(node.condition);
      if (condition?.isOnly) return keepOnly(node, condition.value ? node.whenTrue : node.whenFalse);
    }
    if (ts.isBinaryExpression(node) && isLogical(node)) {
      const left = known(node.left);
      const isEnough = left && Boolean(left.value) === (node.operatorToken.kind === ts.SyntaxKind.BarBarToken);
      if (left && isEnough) {
        visit(node.left);
        // The value is that of the left side, so what is on the right does not matter.
        replace(startOf(node.right), node.right.end, String(Boolean(left.value)));
        return;
      }
      if (left?.isOnly) return keepOnly(node, node.right);
    }
    if (ts.isBlock(node) || ts.isSourceFile(node)) {
      const last = node.statements.findIndex((statement) => ts.isIfStatement(statement) && isEnd(statement));
      for (const [index, statement] of node.statements.entries()) {
        if (last >= 0 && index > last && !ts.isFunctionDeclaration(statement)) replace(startOf(statement), statement.end, ";");
        else visit(statement);
      }
      return;
    }
    ts.forEachChild(node, visit);
  };

  /** Whether the code after this never runs. */
  const isEnd = (node: ts.Statement | undefined): boolean => {
    if (!node) return false;
    if (ts.isReturnStatement(node) || ts.isThrowStatement(node)) return true;
    if (ts.isBlock(node)) return isEnd(node.statements.at(-1));
    const condition = ts.isIfStatement(node) ? known(node.expression) : undefined;
    return condition !== undefined && isEnd(condition.value ? (node as ts.IfStatement).thenStatement : (node as ts.IfStatement).elseStatement);
  };

  visit(source);
  if (edits.length === 0) return file;
  let text = "";
  let position = 0;
  // Those at the same place stay in this order.
  for (const { start, end, text: inserted } of edits.sort((a, b) => a.start - b.start || a.end - b.end)) {
    text += source.text.slice(position, start) + inserted;
    position = end;
  }
  return ts.createSourceFile(file.fileName, text + source.text.slice(position), options, true);
};

/** In such a module, there are `exports` and `module`. A script that works everywhere looks for those. */
const isCommonJs = (file: ts.SourceFile): boolean => {
  if (ts.isExternalModule(file) && file.statements.some((statement) => ts.isImportDeclaration(statement) || ts.isExportDeclaration(statement) || ts.isExportAssignment(statement))) return false;
  if (!file.fileName.endsWith(".js")) return file.fileName.endsWith(".cjs");
  const packageFile = ts.findConfigFile(dirname(file.fileName), ts.sys.fileExists, "package.json");
  return packageFile !== undefined && ts.readConfigFile(packageFile, ts.sys.readFile).config?.type !== "module";
};

type Variables = ReadonlyMap<string, readonly ts.Node[]>;

interface Facts {
  declarations: Variables;
  /** Everything that is assigned to, by its name or that of the property. */
  assigned: ReadonlyMap<string, readonly ts.Expression[]>;
  isProduction: boolean;
  isCommonJs: boolean;
}

/** Whether a name does not stand for something that the file declares around this place. */
const isFree = ({ declarations }: Facts, name: ts.Identifier): boolean =>
  (declarations.get(name.text) ?? []).every((declaration) => {
    if (isImportOfProcess(declaration)) return true;
    // A function is known outside of itself.
    const scope = ts.findAncestor(ts.isParameter(declaration) || ts.isBindingElement(declaration) ? declaration : declaration.parent, ts.isFunctionLike);
    return scope !== undefined && ts.findAncestor(name, (node) => node === scope) === undefined;
  });

/** Everything in a file that gives a name a meaning. */
const variablesIn = (source: ts.SourceFile): Variables => {
  const found = new Map<string, ts.Node[]>();
  const add = (name: string, node: ts.Node): void => void found.set(name, [...(found.get(name) ?? []), node]);
  const visit = (node: ts.Node): void => {
    if ((ts.isVariableDeclaration(node) || ts.isParameter(node) || ts.isBindingElement(node)) && ts.isIdentifier(node.name)) add(node.name.text, node);
    else if ((ts.isFunctionLike(node) || ts.isClassLike(node) || ts.isImportClause(node) || ts.isImportSpecifier(node) || ts.isNamespaceImport(node)) && node.name && ts.isIdentifier(node.name)) add(node.name.text, node);
    ts.forEachChild(node, visit);
  };
  visit(source);
  return found;
};

const assignedIn = (source: ts.SourceFile): Facts["assigned"] => {
  const found = new Map<string, ts.Expression[]>();
  const visit = (node: ts.Node): void => {
    for (const target of assignmentTargets(node).map(unwrap)) {
      const name = ts.isIdentifier(target) ? target.text : nameOfProperty(target);
      if (name !== undefined) found.set(name, [...(found.get(name) ?? []), target]);
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return found;
};

/** Whether something is assigned to a variable with this name. */
const isAssigned = ({ assigned }: Facts, name: string): boolean => assigned.get(name)?.some(ts.isIdentifier) === true;

/** Whether it may already have happened at this place. */
const isAssignedBefore = ({ assigned }: Facts, name: ts.Identifier): boolean => assigned.get(name.text)?.some((target) => ts.isIdentifier(target) && !isBefore(name, target)) === true;

const isImportOfProcess = (node: ts.Node): boolean => {
  const from = ts.findAncestor(node, ts.isImportDeclaration)?.moduleSpecifier;
  return from !== undefined && ts.isStringLiteral(from) && /^(node:)?process$/.test(from.text);
};

const isLogical = (node: ts.BinaryExpression): boolean =>
  node.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken || node.operatorToken.kind === ts.SyntaxKind.BarBarToken;

/** What `typeof` gives for the names that module systems have. */
const TYPES_IN_COMMON_JS: ReadonlyMap<string, string> = new Map([["exports", "object"], ["module", "object"], ["require", "function"], ["define", "undefined"]]);

/** What `typeof` gives for what every browser has had since 2020, so that a replacement for it is never used. */
const STANDARD: ReadonlyMap<string, string> = new Map([
  ...["globalThis", "Reflect", "Math", "JSON", "Intl"].map((name) => [name, "object"] as const),
  ...["Object", "Function", "Array", "String", "Number", "Boolean", "Symbol", "BigInt", "Date", "RegExp", "Error", "Promise", "Proxy", "Map", "Set", "WeakMap", "WeakSet"].map((name) => [name, "function"] as const),
  ...["ArrayBuffer", "DataView", "Int8Array", "Uint8Array", "Uint8ClampedArray", "Int16Array", "Uint16Array", "Int32Array", "Uint32Array", "Float32Array", "Float64Array"].map((name) => [name, "function"] as const),
]);

const ASKS_FOR_STANDARD = new RegExp(`\\btypeof (?:${[...STANDARD.keys()].join("|")})\\b`);

/** Whether the file assigns something else than a function to a name. */
const mayTakeAway = ({ assigned }: Facts, name: string): boolean =>
  (assigned.get(name) ?? []).some((target) => {
    const { parent } = target;
    return !(ts.isBinaryExpression(parent) && parent.left === target && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isFunctionLike(unwrap(parent.right)));
  });

/** The value of an expression with `process.env.NODE_ENV` in it. If more is in it, only whether it counts as true. */
const valueOf = (variables: Facts, expression: ts.Expression, seen: readonly ts.Node[] = []): Known | undefined => {
  const node = unwrap(expression);
  const inside = (node: ts.Expression): Known | undefined => valueOf(variables, node, seen);
  if (variables.isProduction && isNodeEnv(variables, node)) return { value: "production", isOnly: true };
  if (ts.isTypeOfExpression(node)) {
    const name = unwrap(node.expression);
    const standard = ts.isIdentifier(name) && isFree(variables, name) && !mayTakeAway(variables, name.text) ? STANDARD.get(name.text) : undefined;
    if (standard) return { value: standard, isOnly: true };
    if (!variables.isCommonJs) return undefined;
    if (isModuleExports(variables, name)) return { value: "object", isOnly: true };
    if (!ts.isIdentifier(name) || !isFree(variables, name) || isAssignedBefore(variables, name)) return undefined;
    // Only a page with a loader of AMD modules has `define`, and those are not in a bundle.
    const type = TYPES_IN_COMMON_JS.get(name.text);
    return type === undefined ? undefined : { value: type, isOnly: true };
  }
  if (variables.isCommonJs && isModuleExports(variables, node)) return { value: {}, isOnly: true };
  if (variables.isCommonJs && ts.isIdentifier(node) && /^(exports|module)$/.test(node.text)) {
    return isFree(variables, node) && !isAssignedBefore(variables, node) ? { value: {}, isOnly: true } : undefined;
  }
  if (ts.isPrefixUnaryExpression(node) && node.operator === ts.SyntaxKind.ExclamationToken) {
    const operand = inside(node.operand);
    return operand && { value: !operand.value, isOnly: operand.isOnly };
  }
  if (ts.isBinaryExpression(node)) {
    if (isLogical(node)) {
      const [left, right] = [inside(node.left), inside(node.right)];
      const isOr = node.operatorToken.kind === ts.SyntaxKind.BarBarToken;
      if (left && Boolean(left.value) === isOr) return left;
      if (left && right) return { value: right.value, isOnly: left.isOnly && right.isOnly };
      return right && Boolean(right.value) === isOr ? { value: isOr, isOnly: false } : undefined;
    }
    const isEqual = /^[!=]==?$/.exec(node.operatorToken.getText())?.[0].startsWith("=");
    if (isEqual === undefined) return undefined;
    const [left, right] = [node.left, node.right].map((side) => (ts.isStringLiteralLike(unwrap(side)) ? { value: (unwrap(side) as ts.StringLiteralLike).text, isOnly: true } : inside(side)));
    // `exports` and `module.exports` are the same object, but another one than `module`.
    if (typeof left?.value === "object" && typeof right?.value === "object") return undefined;
    return left?.isOnly && right?.isOnly ? { value: (left.value === right.value) === isEqual, isOnly: true } : undefined;
  }
  if (!ts.isIdentifier(node)) return undefined;
  const [declaration, ...others] = variables.declarations.get(node.text) ?? [];
  if (!declaration || others.length > 0 || seen.includes(declaration)) return undefined;
  if (!ts.isVariableDeclaration(declaration) || !ts.isIdentifier(declaration.name) || !declaration.initializer) return undefined;
  const known = valueOf(variables, declaration.initializer, [...seen, declaration]);
  if (!known?.isOnly) return undefined;
  // Before it is set, a `var` is undefined, which counts as false too.
  const isConst = (ts.getCombinedNodeFlags(declaration) & ts.NodeFlags.Const) !== 0;
  return isConst || (!known.value && !isAssigned(variables, node.text)) ? known : undefined;
};

/** `module.exports` is an object, until something else is assigned to it. */
const isModuleExports = (facts: Facts, node: ts.Expression): boolean => {
  if (nameOfProperty(node) !== "exports") return false;
  const module = unwrap((node as ts.PropertyAccessExpression).expression);
  if (!ts.isIdentifier(module) || module.text !== "module" || !isFree(facts, module) || isAssigned(facts, "module")) return false;
  return (facts.assigned.get("exports") ?? []).every((target) => ts.isIdentifier(target) || isBefore(node, target));
};

/** Whether one place in the code always runs before another. */
const isBefore = (first: ts.Node, second: ts.Node): boolean => {
  if (first.getStart() >= second.getStart()) return false;
  // A function further down can be called earlier.
  const outer = ts.findAncestor(second, (node) => ts.isFunctionLike(node) && !isCalledInPlace(node));
  if (outer && !ts.findAncestor(first, (node) => node === outer)) return false;
  // The second one can run in an earlier round of a loop, or before a call of this function.
  return ts.findAncestor(first, (node) => ts.isIterationStatement(node, false) || (ts.isFunctionLike(node) && !isCalledInPlace(node))) === undefined;
};

/** `(function () { ... })()`, which runs once, if what is around it does. */
const isCalledInPlace = (node: ts.Node): boolean => {
  let outer = node;
  while (ts.isParenthesizedExpression(outer.parent)) outer = outer.parent;
  if (ts.isPropertyAccessExpression(outer.parent) && outer.parent.name.text === "call") outer = outer.parent;
  const isOnce = ts.isArrowFunction(node) || (ts.isFunctionExpression(node) && node.name === undefined && !node.asteriskToken);
  return isOnce && !(ts.getCombinedModifierFlags(node) & ts.ModifierFlags.Async) && ts.isCallExpression(outer.parent) && outer.parent.expression === outer;
};

const isNodeEnv = (facts: Facts, node: ts.Expression): boolean => {
  if (nameOfProperty(node) !== "NODE_ENV") return false;
  const env = unwrap((node as ts.PropertyAccessExpression).expression);
  if (nameOfProperty(env) !== "env") return false;
  const process = unwrap((env as ts.PropertyAccessExpression).expression);
  if (ts.isIdentifier(process)) return process.text === "process" && isFree(facts, process);
  const owner = nameOfProperty(process) === "process" ? unwrap((process as ts.PropertyAccessExpression).expression) : undefined;
  return owner !== undefined && ts.isIdentifier(owner) && owner.text === "globalThis" && isFree(facts, owner);
};

const nameOfProperty = (node: ts.Expression): string | undefined => {
  if (!isPropertyOrElement(node)) return undefined;
  if (ts.isPropertyAccessExpression(node)) return node.name.text;
  return ts.isStringLiteralLike(node.argumentExpression) ? node.argumentExpression.text : undefined;
};
