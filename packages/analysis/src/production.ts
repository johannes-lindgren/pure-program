/** Leaves out the code of a package that never runs, as bundlers do. */
import { dirname } from "node:path";
import ts from "@pure-program/typescript";
import { assignmentTargets, isCalledInPlace, isFirst, isPropertyOrElement, unwrap, addTo } from "./syntax.js";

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
    if (ts.isTryStatement(node) && node.catchClause && node.tryBlock.statements.length > 0 && node.tryBlock.statements.every(isExport)) {
      replace(startOf(node.catchClause.block), node.catchClause.block.end, "{}");
      visit(node.tryBlock);
      if (node.finallyBlock) visit(node.finallyBlock);
      return;
    }
    ts.forEachChild(node, visit);
  };

  /** Asking for a function or a `var` never throws, also not before it has its value. */
  const isAlwaysThere = (node: ts.Node): boolean => ts.isFunctionDeclaration(node) || (ts.isVariableDeclaration(node) && ts.isVariableDeclarationList(node.parent) && !(node.parent.flags & ts.NodeFlags.BlockScoped));

  /** Whether this is `module.exports = run`, which never throws. */
  const isExport = (node: ts.Statement): boolean => {
    const assignment = ts.isExpressionStatement(node) ? unwrap(node.expression) : undefined;
    if (!isUniversal || !assignment || !ts.isBinaryExpression(assignment) || assignment.operatorToken.kind !== ts.SyntaxKind.EqualsToken || /freeze|seal|defineProperty|defineProperties|preventExtensions|setPrototypeOf|__/.test(source.text)) return false;
    const target = unwrap(assignment.left);
    const module = nameOfProperty(target) === "exports" ? unwrap((target as ts.PropertyAccessExpression).expression) : undefined;
    const value = unwrap(assignment.right);
    const isFunction = ts.isFunctionExpression(value) || (ts.isIdentifier(value) && variables.declarations.get(value.text)?.every(isAlwaysThere) === true);
    return isFunction && module !== undefined && ts.isIdentifier(module) && module.text === "module" && isFree(variables, module) && !isAssigned(variables, "module");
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
  const add = (name: string, node: ts.Node): void => addTo(found, name, node);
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
      if (name !== undefined) addTo(found, name, target);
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
  ...["atob", "btoa", "URL", "URLSearchParams", "TextEncoder", "TextDecoder", "AbortController", "queueMicrotask", "setTimeout", "clearTimeout", "setInterval", "clearInterval"].map((name) => [name, "function"] as const),
  ...["ArrayBuffer", "DataView", "Int8Array", "Uint8Array", "Uint8ClampedArray", "Int16Array", "Uint16Array", "Int32Array", "Uint32Array", "Float32Array", "Float64Array"].map((name) => [name, "function"] as const),
]);

/** What these have in every browser since 2020, and in Node.js if that has them at all. */
const STANDARD_MEMBERS: Readonly<Record<string, string>> = {
  Array: "from isArray of",
  "Array.prototype": "concat copyWithin entries every fill filter find findIndex flat flatMap forEach includes indexOf join keys lastIndexOf map pop push reduce reduceRight reverse shift slice some sort splice unshift values",
  ArrayBuffer: "isView",
  "ArrayBuffer.prototype": "slice",
  Date: "UTC now parse",
  "Date.prototype": "toISOString toJSON",
  "Element.prototype": "after append before closest matches prepend remove replaceWith",
  "Function.prototype": "apply bind call",
  JSON: "parse stringify",
  Math: "acosh asinh atanh cbrt clz32 cosh expm1 fround hypot imul log10 log1p log2 sign sinh tanh trunc",
  "NodeList.prototype": "forEach",
  Number: "isFinite isInteger isNaN isSafeInteger parseFloat parseInt",
  Object: "assign create defineProperties defineProperty entries freeze fromEntries getOwnPropertyDescriptor getOwnPropertyDescriptors getOwnPropertyNames getOwnPropertySymbols getPrototypeOf is isExtensible isFrozen isSealed keys preventExtensions seal setPrototypeOf values",
  "Object.prototype": "hasOwnProperty isPrototypeOf propertyIsEnumerable toString",
  Promise: "all race reject resolve",
  "Promise.prototype": "catch finally then",
  Reflect: "apply construct defineProperty deleteProperty get getOwnPropertyDescriptor getPrototypeOf has isExtensible ownKeys preventExtensions set setPrototypeOf",
  "RegExp.prototype": "exec test",
  String: "fromCharCode fromCodePoint raw",
  "String.prototype": "codePointAt endsWith includes indexOf match normalize padEnd padStart repeat replace search slice split startsWith trim trimEnd trimStart",
  Symbol: "asyncIterator for hasInstance iterator toPrimitive toStringTag",
};

const MEMBERS: ReadonlyMap<string, ReadonlySet<string>> = new Map(Object.entries(STANDARD_MEMBERS).map(([owner, names]) => [owner, new Set(names.split(" "))]));

const ASKS_FOR_STANDARD = new RegExp(
  `\\btypeof (?:${[...STANDARD.keys()].join("|")})\\b|(?:${[...new Set([...MEMBERS.keys()].map((owner) => owner.split(".")[0]))].join("|")}|\\[\\])\\.(?:prototype\\.)?\\w+\\s*(?:\\|\\||&&|\\?(?!\\.)|[!=]=|[),;])`,
);

/** `Array.isArray` or `[].map`, if the file leaves it as it is. */
const isStandardMember = (facts: Facts, node: ts.Expression): boolean => {
  const name = nameOfProperty(node);
  if (name === undefined || mayTakeAway(facts, name, node)) return false;
  const owner = unwrap((node as ts.PropertyAccessExpression).expression);
  if (ts.isArrayLiteralExpression(owner)) return owner.elements.length === 0 && isIn("Array.prototype", name);
  const isPrototype = nameOfProperty(owner) === "prototype";
  const object = isPrototype ? unwrap((owner as ts.PropertyAccessExpression).expression) : owner;
  if (!ts.isIdentifier(object) || !isFree(facts, object) || isAssigned(facts, object.text)) return false;
  if (facts.assigned.get("prototype")?.some((target) => isPropertyOrElement(target) && unwrap(target.expression).getText() === object.text)) return false;
  return isIn(isPrototype ? `${object.text}.prototype` : object.text, name);
};

const isIn = (owner: string, name: string): boolean => MEMBERS.get(owner)?.has(name) === true;

/** Whether the file may have assigned something else than a function to a name, before this place asks for it. */
const mayTakeAway = ({ assigned }: Facts, name: string, place: ts.Node): boolean =>
  (assigned.get(name) ?? []).some((target) => {
    const { parent } = target;
    return !isBefore(place, target) && !isReplacementFor(place, target) && !(ts.isBinaryExpression(parent) && parent.left === target && parent.operatorToken.kind === ts.SyntaxKind.EqualsToken && ts.isFunctionLike(unwrap(parent.right)));
  });

/** Whether this only runs if that is missing: `if (!Array.isArray) { Array.isArray = isArray; }` */
const isReplacementFor = (place: ts.Node, target: ts.Node): boolean => {
  let node = place;
  while (ts.isParenthesizedExpression(node.parent)) node = node.parent;
  if (!ts.isPrefixUnaryExpression(node.parent) || node.parent.operator !== ts.SyntaxKind.ExclamationToken) return false;
  node = node.parent;
  while (ts.isParenthesizedExpression(node.parent) || (ts.isBinaryExpression(node.parent) && node.parent.operatorToken.kind === ts.SyntaxKind.AmpersandAmpersandToken)) node = node.parent;
  const { parent } = node;
  return ts.isIfStatement(parent) && parent.expression === node && ts.findAncestor(target, (outer) => outer === parent.thenStatement) !== undefined;
};

/** The value of an expression with `process.env.NODE_ENV` in it. If more is in it, only whether it counts as true. */
const valueOf = (variables: Facts, expression: ts.Expression, seen: readonly ts.Node[] = []): Known | undefined => {
  const node = unwrap(expression);
  const inside = (node: ts.Expression): Known | undefined => valueOf(variables, node, seen);
  if (variables.isProduction && isNodeEnv(variables, node)) return { value: "production", isOnly: true };
  if (ts.isTypeOfExpression(node)) {
    const name = unwrap(node.expression);
    const standard = ts.isIdentifier(name) && isFree(variables, name) && !mayTakeAway(variables, name.text, name) ? STANDARD.get(name.text) : undefined;
    if (standard) return { value: standard, isOnly: true };
    if (isStandardMember(variables, name) && !/^Symbol\b/.test(name.getText())) return { value: "function", isOnly: true };
    if (!variables.isCommonJs) return undefined;
    if (isMissingInExports(variables, name)) return { value: "undefined", isOnly: true };
    if (isModuleExports(variables, name)) return { value: "object", isOnly: true };
    if (!ts.isIdentifier(name) || !isFree(variables, name) || isAssignedBefore(variables, name)) return undefined;
    // Only a page with a loader of AMD modules has `define`, and those are not in a bundle.
    const type = TYPES_IN_COMMON_JS.get(name.text);
    return type === undefined ? undefined : { value: type, isOnly: true };
  }
  if (isMissingInExports(variables, node)) return { value: undefined, isOnly: true };
  if (isStandardMember(variables, node)) return { value: {}, isOnly: true };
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
    // Which of the two it is does not matter here.
    if ([node.left, node.right].some((side) => isNullish(variables, unwrap(side)))) {
      const other = [node.left, node.right].filter((side) => !isNullish(variables, unwrap(side))).map(inside);
      return other.length === 1 && other[0]?.isOnly && typeof other[0].value !== "boolean" && other[0].value !== undefined ? { value: !isEqual, isOnly: true } : undefined;
    }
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
  return isConst || (!isAssigned(variables, node.text) && (!known.value || isBefore(declaration, node))) ? known : undefined;
};

/** `exports.nodeName` before anything ran, when a module has nothing in its exports. */
const isMissingInExports = (facts: Facts, node: ts.Expression): boolean => {
  const name = nameOfProperty(node);
  if (!facts.isCommonJs || name === undefined || name in {}) return false;
  const owner = unwrap((node as ts.PropertyAccessExpression).expression);
  const isExports = ts.isIdentifier(owner) ? owner.text === "exports" && isFree(facts, owner) : isModuleExports(facts, owner);
  return isExports && isFirst(node);
};

const isNullish = (facts: Facts, node: ts.Expression): boolean => node.kind === ts.SyntaxKind.NullKeyword || (ts.isIdentifier(node) && node.text === "undefined" && isFree(facts, node));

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
  // A declared function further down can be called earlier. Others do not exist yet, with everything inside them.
  let outer: ts.Node | undefined;
  for (let node = second; node.parent; node = node.parent) if (ts.isFunctionLike(node) && !isCalledInPlace(node) && !ts.findAncestor(first, (around) => around === node)) outer = node;
  if (outer && (ts.isFunctionDeclaration(outer) || outer.getStart() < first.getStart())) return false;
  // The second one can run in an earlier round of a loop, or before a call of this function.
  return ts.findAncestor(first, (node) => ts.isIterationStatement(node, false) || (ts.isFunctionLike(node) && !isCalledInPlace(node))) === undefined;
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
