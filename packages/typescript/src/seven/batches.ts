/**
 * Asks about all nodes of a file at once. A question takes about 0.1 ms by
 * itself, and a tenth of that together with others.
 */
import * as ast from "typescript7/ast";
import { forEachChild } from "./syntax.js";

/** Whether rules commonly ask about such a node, so that it is worth to ask before they do. */
type IsCommon = (node: ast.Node) => boolean;

/** Answers that are remembered. They can also be given before anyone asks. */
export interface Remembered<Key, Answer> {
  (key: Key): Answer;
  know(key: Key, answer: Answer): void;
  isKnown(key: Key): boolean;
}

export const remember = <Key, Answer>(ask: (key: Key) => Answer): Remembered<Key, Answer> => {
  const answers = new Map<Key, Answer>();
  const get = (key: Key): Answer => {
    const known = answers.get(key);
    if (known !== undefined || answers.has(key)) return known as Answer;
    const answer = ask(key);
    answers.set(key, answer);
    return answer;
  };
  return Object.assign(get, { know: (key: Key, answer: Answer) => void answers.set(key, answer), isKnown: (key: Key) => answers.has(key) });
};

/** Some files are only searched for a few names. Those are asked for one by one. */
const FEW = 12;

/**
 * The same for nodes. Once more than a few of a file were asked about, `prepare`
 * gets all of its nodes that are common, to ask about them together.
 */
export const rememberByFile = <Answer>(isCommon: IsCommon, ask: (node: ast.Node) => Answer, prepare: (nodes: readonly ast.Node[]) => void): Remembered<ast.Node, Answer> => {
  const counts = new Map<ast.SourceFile, number>();
  const answers = remember(ask);
  const get = (node: ast.Node): Answer => {
    if (answers.isKnown(node)) return answers(node);
    const file = node.getSourceFile();
    // Of declarations, only a few are ever needed.
    const count = (counts.get(file) ?? 0) + 1;
    counts.set(file, count);
    if (count === FEW && !file.isDeclarationFile) {
      const nodes: ast.Node[] = [];
      const visit = (child: ast.Node): void => {
        if (isCommon(child) && !answers.isKnown(child)) nodes.push(child);
        forEachChild(child, visit);
      };
      visit(file);
      prepare(nodes);
    }
    return answers(node);
  };
  return Object.assign(get, { know: answers.know, isKnown: answers.isKnown });
};

/** The things that are not known yet, each once. */
export const unknownOf = <Key>({ isKnown }: Remembered<Key, unknown>, all: Iterable<Key | undefined>, isMeant: (key: Key) => boolean): Key[] => [
  ...new Set([...all].filter((key): key is Key => key !== undefined && !isKnown(key) && isMeant(key))),
];

const { Identifier, PropertyAccessExpression } = ast.SyntaxKind;

export const hasSymbol: IsCommon = ({ kind }) => kind === Identifier || kind === PropertyAccessExpression;

const VALUES = new Set<ast.SyntaxKind>([
  ast.SyntaxKind.ArrayLiteralExpression,
  ast.SyntaxKind.ArrowFunction,
  ast.SyntaxKind.AwaitExpression,
  ast.SyntaxKind.BinaryExpression,
  ast.SyntaxKind.CallExpression,
  ast.SyntaxKind.ConditionalExpression,
  ast.SyntaxKind.ElementAccessExpression,
  ast.SyntaxKind.FunctionExpression,
  ast.SyntaxKind.NewExpression,
  ast.SyntaxKind.NumericLiteral,
  ast.SyntaxKind.ObjectBindingPattern,
  ast.SyntaxKind.ObjectLiteralExpression,
  ast.SyntaxKind.StringLiteral,
  PropertyAccessExpression,
]);

/** Names of types are not asked about, and those of properties rarely. */
export const hasType: IsCommon = (node) => {
  if (node.kind !== Identifier) return VALUES.has(node.kind);
  const { parent } = node;
  return !ast.isTypeNode(parent) && !(ast.isPropertyAccessExpression(parent) && parent.name === node) && !ast.isPropertyAssignment(parent) && !ast.isImportSpecifier(parent) && !ast.isPropertySignatureDeclaration(parent);
};

const CALLS = new Set<ast.SyntaxKind>([ast.SyntaxKind.CallExpression, ast.SyntaxKind.NewExpression, ast.SyntaxKind.TaggedTemplateExpression]);

export const isCall: IsCommon = ({ kind }) => CALLS.has(kind);
