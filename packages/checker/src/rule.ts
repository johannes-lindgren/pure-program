/** What a rule is. Each looks at one thing, and knows nothing about the others or about who asked. */
import type ts from "@pure-program/typescript";
import type { Purity } from "./purity.js";

/** Part of a file, as positions in its text. */
export interface Range {
  start: number;
  end: number;
}

export interface Problem extends Range {
  rule: string;
  message: string;
  fileName: string;
  /** The import path of a library, if the problem is that nothing says what it does. One command solves all of those. */
  library?: string;
}

export interface Comment extends Range {
  text: string;
}

/** What a rule can use while it looks at a file. */
export interface FileContext {
  readonly program: ts.Program;
  readonly file: ts.SourceFile;
  /** Answers questions about effects. */
  readonly purity: Purity;
  /** All comments, in the order of the file. */
  comments(): readonly Comment[];
  /** With `reason`, the part of the message that came from `purity`. */
  report(place: ts.Node | Range, message: string, reason?: string): void;
}

/** Functions to call for each node of a kind, and for the file as a whole before that. */
export interface Visitor {
  file?(): void;
  nodes?: ReadonlyMap<ts.SyntaxKind, (node: ts.Node) => void>;
}

export interface Rule<Options = undefined> {
  readonly name: string;
  /** Says what is wrong with the options. They come from a config, which can have anything. */
  readonly mistakeIn?: (options: unknown, purity: Purity) => string | undefined;
  /** Runs for each file. */
  create(context: FileContext, options: Options): Visitor;
}

/** A rule with the options that it got from a config. */
export type ActiveRule = (context: FileContext) => Visitor;

type NodeOf<Kind extends ts.SyntaxKind> = Extract<KnownNode, { kind: Kind }>;
type KnownNode =
  | ts.ArrowFunction
  | ts.AsExpression
  | ts.BinaryExpression
  | ts.CallExpression
  | ts.ElementAccessExpression
  | ts.ConstructorDeclaration
  | ts.FunctionDeclaration
  | ts.GetAccessorDeclaration
  | ts.MethodDeclaration
  | ts.SetAccessorDeclaration
  | ts.FunctionExpression
  | ts.Identifier
  | ts.JsxOpeningElement
  | ts.JsxSelfClosingElement
  | ts.JsxSpreadAttribute
  | ts.JsxAttribute
  | ts.KeywordTypeNode
  | ts.NewExpression
  | ts.NonNullExpression
  | ts.ParameterDeclaration
  | ts.PropertyAccessExpression
  | ts.PropertyAssignment
  | ts.PropertyDeclaration
  | ts.ReturnStatement
  | ts.TaggedTemplateExpression
  | ts.TypeAssertion
  | ts.VariableDeclaration;

/** For a list of these, TypeScript knows which node each function gets. */
export const on = <const Kinds extends readonly ts.SyntaxKind[]>(kinds: Kinds, visit: (node: NodeOf<Kinds[number]>) => void): [ts.SyntaxKind, (node: ts.Node) => void][] =>
  kinds.map((kind) => [kind, visit as unknown as (node: ts.Node) => void]);

/** Combines what `on` gives. More than one function can be about the same kind. */
export const visitor = (...entries: [ts.SyntaxKind, (node: ts.Node) => void][][]): Visitor => {
  const nodes = new Map<ts.SyntaxKind, (node: ts.Node) => void>();
  for (const [kind, visit] of entries.flat()) {
    const first = nodes.get(kind);
    nodes.set(kind, first ? (node) => (first(node), visit(node)) : visit);
  }
  return { nodes };
};
