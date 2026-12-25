/**
 * Files of Vue, as far as needed to know what importing them does.
 *
 * TypeScript cannot read these files. So ESLint has no types here, and the
 * command gives TypeScript the scripts as files of their own, `Button.vue.ts`.
 * Most of them only have a `<script setup>`. That runs for each component that
 * is created, and only its imports run when the file is imported.
 */
import { dirname, resolve } from "node:path";
import ts from "@pure-program/typescript";
import { isFunctionLiteral, unwrap } from "./syntax.js";

export const isVueFile = (fileName: string): boolean => fileName.endsWith(".vue");

/** Finds the file for `import Button from "./Button.vue"`, also with an alias from the tsconfig. */
export const resolveVueFile = (specifier: string, fromFile: string, options: ts.CompilerOptions): string | undefined => {
  const { fileExists } = ts.sys;
  const path = resolve(dirname(fromFile), specifier);
  if (specifier.startsWith(".")) return fileExists(path) ? path : undefined;
  // TypeScript looks for `Button.vue.ts`, so pretend that this is its name.
  const host: ts.ModuleResolutionHost = {
    ...ts.sys,
    fileExists: (name) => (name.endsWith(".vue.ts") ? fileExists(name.slice(0, -".ts".length)) : fileExists(name)),
  };
  const found = ts.resolveModuleName(specifier, fromFile, options, host).resolvedModule?.resolvedFileName;
  return found?.endsWith(".vue.ts") ? found.slice(0, -".ts".length) : undefined;
};

/** The whole text of each file that was read, by its scripts. */
const texts = new WeakMap<ts.SourceFile, string>();

/** Whether this was made by `readVueFile`, and so has no types. */
export const isUntyped = (file: ts.SourceFile): boolean => texts.has(file);

/** The scripts in a file. Everything else becomes white space, to keep the positions. */
const onlyScripts = (text: string): string => {
  const script = scriptsIn(text).reduce((before, { start, end }) => before + blank(text.slice(before.length, start)) + text.slice(start, end), "");
  return script + blank(text.slice(script.length));
};

const blank = (text: string): string => text.replace(/[^\r\n]/g, " ");

/** Scripts that TypeScript was given as files of their own. */
export interface VueScript {
  /** The `.vue` file, with all of its text. */
  fileName: string;
  text: string;
  /** Without `lang="ts"`, nobody wrote types. */
  isTypeScript: boolean;
}

/** By the name that TypeScript knows them by. The programs of one process have the same. */
const scripts = new Map<string, VueScript>();

export const vueScriptOf = (fileName: string): VueScript | undefined => scripts.get(fileName);

/** The name of the file that somebody wrote. */
export const writtenName = (fileName: string): string => scripts.get(fileName)?.fileName ?? fileName;

/** What TypeScript should read for a `.vue` file: its scripts, and the component that others can import. */
export const vueScriptFor = (fileName: string): { fileName: string; text: string } => {
  const text = ts.sys.readFile(fileName) ?? "";
  const found = scriptsIn(text);
  const languages = found.map(({ language }) => language);
  const name = `${fileName}.${languages.some((language) => language === "tsx" || language === "jsx") ? "tsx" : "ts"}`;
  scripts.set(name, { fileName, text, isTypeScript: languages.every((language) => language === "ts" || language === "tsx") });
  const hasDefault = found.some(({ start, end, isSetup }) => !isSetup && /^\s*export\s+(?:default\b|\{[^}]*\bas\s+default\b)/m.test(text.slice(start, end)));
  // What the component is depends on the template too, which TypeScript cannot read.
  return { fileName: name, text: `${onlyScripts(text)}${hasDefault ? "" : `\nexport default {} as import("vue").DefineComponent<{}, {}, any>;\n`}` };
};

export const readVueFile = (fileName: string): ts.SourceFile => {
  const text = ts.sys.readFile(fileName) ?? "";
  const file = ts.createSourceFile(fileName, onlyScripts(text), ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  texts.set(file, text);
  return file;
};

/** Whether a statement in the scripts of a `.vue` file runs for each component. */
export const isSetupCode = (statement: ts.Statement): boolean => {
  const file = statement.getSourceFile();
  const text = texts.get(file) ?? scripts.get(file.fileName)?.text;
  return text !== undefined && !ts.isImportDeclaration(statement) && isInSetup(text, statement.getStart());
};

/** Whether the code at this position runs for each component, and not on import. */
export const isInSetup = (text: string, position: number): boolean =>
  scriptsIn(text).some(({ start, end, isSetup }) => isSetup && position >= start && position < end);

const scriptsIn = (text: string): { start: number; end: number; isSetup: boolean; language: string | undefined }[] =>
  [...text.matchAll(/^<script\b((?:"[^"]*"|'[^']*'|[^>"'])*)>([^]*?)<\/script\s*>/gm)].map(({ index, 1: attributes = "", 2: code = "" }) => {
    const start = index + `<script${attributes}>`.length;
    return { start, end: start + code.length, isSetup: /\ssetup(?:\s|=|$)/.test(attributes), language: /\slang\s*=\s*["']?(\w+)/.exec(attributes)?.[1] };
  });

/** Whether a function that is imported is listed as pure in the settings. */
type IsTrusted = (specifier: string, name: string) => boolean;

/** Whether a statement without types can be seen to do nothing, such as `export default { ... }`. */
export const isPlainDefinition = (statement: ts.Statement, isTrusted: IsTrusted): boolean => {
  const isPlainValue = (expression: ts.Expression): boolean => isPlain(expression, isTrusted);
  if (ts.isExportAssignment(statement)) return isPlainValue(statement.expression);
  return (
    ts.isVariableStatement(statement) &&
    statement.declarationList.declarations.every(({ initializer }) => !initializer || isPlainValue(initializer))
  );
};

const isPlain = (expression: ts.Expression, isTrusted: IsTrusted): boolean => {
  const isPlainValue = (value: ts.Expression): boolean => isPlain(value, isTrusted);
  const node = unwrap(expression);
  if (isFunctionLiteral(node) || ts.isIdentifier(node) || ts.isLiteralExpression(node)) return true;
  if (ts.isArrayLiteralExpression(node)) return node.elements.every(isPlainValue);
  if (ts.isObjectLiteralExpression(node)) {
    return node.properties.every((property) => !ts.isPropertyAssignment(property) || isPlainValue(property.initializer));
  }
  const isKeyword = [ts.SyntaxKind.TrueKeyword, ts.SyntaxKind.FalseKeyword, ts.SyntaxKind.NullKeyword].includes(node.kind);
  if (isKeyword || !ts.isCallExpression(node)) return isKeyword;
  const imported = ts.isIdentifier(node.expression) ? importedName(node.getSourceFile(), node.expression.text) : undefined;
  return imported !== undefined && isTrusted(imported.specifier, imported.name) && node.arguments.every(isPlainValue);
};

/** Where a name in a file comes from, if that is `import { name } from "module"`. */
const importedName = (file: ts.SourceFile, local: string): { specifier: string; name: string } | undefined => {
  for (const statement of file.statements) {
    if (!ts.isImportDeclaration(statement) || !ts.isStringLiteral(statement.moduleSpecifier)) continue;
    const bindings = statement.importClause?.namedBindings;
    const element = bindings && ts.isNamedImports(bindings) ? bindings.elements.find(({ name }) => name.text === local) : undefined;
    if (element) return { specifier: statement.moduleSpecifier.text, name: (element.propertyName ?? element.name).text };
  }
  return undefined;
};
