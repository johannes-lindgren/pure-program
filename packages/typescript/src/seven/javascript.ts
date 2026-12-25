/**
 * JavaScript that TypeScript 7 describes in another way than version 6: modules
 * that use `module` and `exports`, and properties that are added to functions.
 */
import * as ast from "typescript7/ast";
import { SymbolFlags } from "typescript7/sync";
import type { Checker, Project, Symbol } from "typescript7/sync";

const EXPORT_EQUALS = "export=";

const isAccess = (node: ast.Node): boolean => ast.isPropertyAccessExpression(node) || ast.isElementAccessExpression(node);

/** For `f.go = …`, version 6 gives the `f.go`. It gives all of `module.exports = …`. */
export const declarationIn = (symbol: Symbol, declaration: ast.Declaration): ast.Declaration => {
  if (symbol.name === EXPORT_EQUALS || !ast.isBinaryExpression(declaration)) return declaration;
  const { left } = declaration;
  return isAccess(left) && !isOnThis(left) ? (left as unknown as ast.Declaration) : declaration;
};

/** For `exports.run = …`, which version 6 has as a property of the module, and 7 as a variable. */
const isExportedProperty = ({ flags, valueDeclaration }: Symbol): boolean =>
  (flags & SymbolFlags.FunctionScopedVariable) !== 0 && valueDeclaration !== undefined && EXPORTING.has(valueDeclaration.kind);

/** Also `Object.defineProperty(exports, "run", …)`. */
const EXPORTING: ReadonlySet<ast.SyntaxKind> = new Set([ast.SyntaxKind.BinaryExpression, ast.SyntaxKind.CallExpression, ast.SyntaxKind.ElementAccessExpression, ast.SyntaxKind.PropertyAccessExpression]);

/** TypeScript writes `exports.run = void 0;` at the start of a module. Version 6 ignores it if there is another value. */
export const isPlaceholder = (declaration: ast.Declaration): boolean => {
  const { parent } = declaration as ast.Node;
  if (!isAccess(declaration) || !ast.isBinaryExpression(parent) || (parent.left as ast.Node) !== declaration) return false;
  let value: ast.Node = parent.right;
  // `exports.a = exports.b = void 0;`
  while (ast.isBinaryExpression(value) && value.operatorToken.kind === ast.SyntaxKind.EqualsToken) value = value.right;
  return ast.isVoidExpression(value);
};

/** `f.go = function () {}` is a method in version 6, which matters because others can call it. */
const isAddedMethod = ({ flags, valueDeclaration }: Symbol, project: Project): boolean => {
  if (!(flags & SymbolFlags.Property) || valueDeclaration?.kind !== ast.SyntaxKind.BinaryExpression) return false;
  const { right } = valueDeclaration.resolve(project) as unknown as ast.BinaryExpression;
  return ast.isFunctionExpression(right) || ast.isArrowFunction(right);
};

export const flagsOf = (symbol: Symbol, project: Project): SymbolFlags =>
  isAddedMethod(symbol, project)
    ? (symbol.flags & ~SymbolFlags.Property) | SymbolFlags.Method
    : isExportedProperty(symbol)
      ? (symbol.flags & ~SymbolFlags.FunctionScopedVariable) | SymbolFlags.Property | SymbolFlags.ExportValue
      : symbol.flags;

const isOnThis = (access: ast.Node): boolean => (access as ast.PropertyAccessExpression).expression.kind === ast.SyntaxKind.ThisKeyword;

/** Whether TypeScript only knows it because the file is a CommonJS module. */
const isOfModule = (symbol: Symbol | undefined): boolean =>
  symbol?.valueDeclaration?.kind === ast.SyntaxKind.SourceFile && (symbol.name === "exports" || symbol.name === "module");

/** `require("./m.js")`, but not one that is called in another way. */
const isRequired = (node: ast.Node): node is ast.StringLiteral => {
  const { parent } = node;
  if (!ast.isStringLiteral(node) || !ast.isCallExpression(parent) || parent.arguments[0] !== node) return false;
  return ast.isIdentifier(parent.expression) && parent.expression.text === "require";
};

/** `find` gives what TypeScript says itself. */
export const createSymbolFinder = ({ program }: Project, checker: Checker, find: (node: ast.Node) => Symbol | undefined): ((node: ast.Node) => Symbol | undefined) => {
  const moduleOf = (fileName: string): Symbol | undefined => checker.getSymbolOfSourceFile(fileName);
  const exportedBy = (file: ast.SourceFile): Symbol | undefined => {
    const module = moduleOf(file.fileName);
    return (module?.getExports() as ReadonlyMap<string, Symbol> | undefined)?.get(EXPORT_EQUALS) ?? module;
  };
  return (node) => {
    if (ast.isSourceFile(node)) return moduleOf(node.fileName);
    const found = find(node);
    if (!found && isRequired(node)) {
      const fileName = program.getResolvedModuleFromModuleSpecifier(node)?.resolvedFileName;
      return fileName === undefined ? undefined : moduleOf(fileName);
    }
    if (!ast.isIdentifier(node) || !isOfModule(found)) return found;
    const { parent } = node;
    // For the first name in `exports.run = …`, version 6 gives what is exported.
    if (node.text === "exports" && isAccess(parent) && ast.isBinaryExpression(parent.parent) && (parent.parent.left as ast.Node) === parent && parent.parent.operatorToken.kind === ast.SyntaxKind.EqualsToken && !isPlaceholder(parent as unknown as ast.Declaration)) return find(parent);
    // Both names in `module.exports`, or `exports` alone.
    const isWhole = ast.isPropertyAccessExpression(parent) && (parent.name === node || node.text === "module");
    return isWhole ? exportedBy(node.getSourceFile()) : node.text === "exports" ? moduleOf(node.getSourceFile().fileName) : found;
  };
};
