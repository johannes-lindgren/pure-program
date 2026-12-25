/**
 * Finds out from the code alone that a name belongs to the file itself. That
 * saves asking TypeScript about most names, when only those from elsewhere matter.
 */
import ts from "@pure-program/typescript";

const isScope = (node: ts.Node): boolean =>
  ts.isBlock(node) || ts.isFunctionLike(node) || ts.isSourceFile(node) || ts.isModuleBlock(node) || ts.isCaseBlock(node) || ts.isCatchClause(node) || ts.isForStatement(node) || ts.isForInStatement(node) || ts.isForOfStatement(node) || ts.isClassLike(node);

/** Where the variables, parameters, functions and classes with each name are. For `var`, that can be less than where they exist. */
const scopesIn = (file: ts.SourceFile): ReadonlyMap<string, ReadonlySet<ts.Node>> => {
  let found = known.get(file);
  if (!found) {
    const scopes = (found = new Map<string, Set<ts.Node>>());
    const visit = (node: ts.Node, scope: ts.Node): void => {
      const isDeclared = ts.isVariableDeclaration(node) || ts.isBindingElement(node) || ts.isParameter(node) || ts.isFunctionDeclaration(node) || ts.isClassDeclaration(node);
      if (isDeclared && node.name && ts.isIdentifier(node.name)) scopes.set(node.name.text, (scopes.get(node.name.text) ?? new Set()).add(scope));
      const inner = isScope(node) ? node : scope;
      ts.forEachChild(node, (child) => visit(child, inner));
    };
    visit(file, file);
    known.set(file, found);
  }
  return found;
};

const known = new WeakMap<ts.SourceFile, ReadonlyMap<string, ReadonlySet<ts.Node>>>();

/**
 * Whether a variable is certainly declared in its own file, and nowhere else. In a
 * file without imports and exports, other files can declare the same variable.
 */
export const isOfFile = (name: ts.Identifier): boolean => {
  const file = name.getSourceFile();
  const scopes = scopesIn(file).get(name.text);
  if (!scopes) return false;
  const found = ts.findAncestor(name, (node) => scopes.has(node));
  return found !== undefined && (found !== file || ts.isExternalModule(file));
};
