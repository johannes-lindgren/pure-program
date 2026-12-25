/** What happens when a module is imported. */
import ts from "@pure-program/typescript";
import { isJavaScript } from "./syntax.js";

/** What an import leads to, other than a module that can be followed. */
export type ImportEffect = "none" | "sideEffect" | "unknown";

const STYLE = /\.(?:css|less|pcss|sass|scss|styl|stylus)$/;
const ASSET =
  /\.(?:avif|bmp|eot|gif|html|ico|jpe?g|json|json5|md|mp3|mp4|ogg|otf|pdf|png|svg|ttf|txt|wav|webm|webp|woff2?|ya?ml)$/;

/**
 * The effect of importing something that is not code. A bundler turns an asset
 * into a value. A style sheet does more if nothing is taken from it: then it is
 * there to change how the page looks.
 */
export const assetEffect = (specifier: string, hasNames: boolean): ImportEffect => {
  const [path = "", query] = specifier.split("?");
  if (query !== undefined && /(?:^|&)(?:inline|raw|url)\b/.test(query)) return "none";
  if (STYLE.test(path)) return hasNames ? "none" : "sideEffect";
  return ASSET.test(path) ? "none" : "unknown";
};

export interface Import {
  specifier: ts.StringLiteral;
  /** Whether it takes something from the module. */
  hasNames: boolean;
}

/** The import that a statement makes, unless it is left out of the JavaScript. */
export const importOf = (
  { checker, options }: { checker?: ts.TypeChecker; options: ts.CompilerOptions },
  statement: ts.Statement,
): Import | undefined => {
  if (ts.isImportEqualsDeclaration(statement)) {
    const { moduleReference } = statement;
    if (statement.isTypeOnly || !ts.isExternalModuleReference(moduleReference)) return undefined;
    return ts.isStringLiteral(moduleReference.expression)
      ? { specifier: moduleReference.expression, hasNames: true }
      : undefined;
  }
  if (!ts.isImportDeclaration(statement) && !ts.isExportDeclaration(statement)) return undefined;
  const { moduleSpecifier: specifier } = statement;
  if (!specifier || !ts.isStringLiteral(specifier)) return undefined;

  const names = namesIn(statement);
  if (names === "all") return { specifier, hasNames: true };
  if (names === "none") return { specifier, hasNames: false };
  if (names === "types") return undefined;
  const isKept =
    options.verbatimModuleSyntax === true ||
    isJavaScript(statement.getSourceFile()) ||
    // Without types, every name could be a value.
    names.some((name) => !checker || isValue(checker, name));
  return isKept ? { specifier, hasNames: true } : undefined;
};

/** The names that an import or export takes, or `"types"` if it is marked as only types. */
const namesIn = (statement: ts.ImportDeclaration | ts.ExportDeclaration): "all" | "none" | "types" | ts.Identifier[] => {
  if (ts.isExportDeclaration(statement)) {
    if (statement.isTypeOnly) return "types";
    const { exportClause } = statement;
    if (!exportClause || ts.isNamespaceExport(exportClause)) return "all";
    return exportClause.elements.filter(({ isTypeOnly }) => !isTypeOnly).map(({ name }) => name as ts.Identifier);
  }
  const { importClause } = statement;
  if (!importClause) return "none";
  if (importClause.isTypeOnly) return "types";
  const { name, namedBindings } = importClause;
  if (namedBindings && ts.isNamespaceImport(namedBindings)) return "all";
  const elements = namedBindings?.elements.filter(({ isTypeOnly }) => !isTypeOnly).map(({ name }) => name) ?? [];
  return name ? [name, ...elements] : elements;
};

const isValue = (checker: ts.TypeChecker, name: ts.Identifier): boolean => {
  const symbol = checker.getSymbolAtLocation(name);
  const target = symbol && symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol;
  // Something that cannot be found could be a value.
  return !target || (target.flags & ts.SymbolFlags.Value) !== 0;
};

/** Whether nothing happens where a statement stands: it defines a function, or only exists for the type checker. */
export const isInert = (statement: ts.Statement): boolean =>
  ts.isFunctionDeclaration(statement) ||
  ts.isInterfaceDeclaration(statement) ||
  ts.isTypeAliasDeclaration(statement) ||
  (ts.canHaveModifiers(statement) &&
    ts.getModifiers(statement)?.some(({ kind }) => kind === ts.SyntaxKind.DeclareKeyword) === true);

/** The statement at the top level of a file that a node is in. */
export const topLevelStatement = (node: ts.Node): ts.Statement | undefined =>
  ts.findAncestor(node, ({ parent }) => parent !== undefined && ts.isSourceFile(parent)) as ts.Statement | undefined;
