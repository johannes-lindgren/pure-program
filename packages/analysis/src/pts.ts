/**
 * Turns a `.pts` file into ordinary TypeScript. Such a file has facts after the
 * parameters of a function:
 *
 *     function load(id: string) ⊨ { effects: ["network"] }: Promise<User> { ... }
 *
 * What is left has a tag that asks for the same, so the rules check it as in any
 * other file. Nothing here is taken on trust. Each line stays where it is.
 */
import ts from "typescript";
import { isRecord } from "./effects.js";
import { createReader, failAt, lookAlike, SATISFIES } from "./facts.js";

/** What the last line of a file starts with, if this made it. */
export const STRIPPED = "// Made by `pure-program strip` from ";

type Facts = Record<string, unknown>;

interface Block {
  /** Where `⊨` is. */
  start: number;
  end: number;
  /** Where the `)` before it ends. */
  after: number;
  facts: Facts;
}

/** A change to the text. */
interface Edit {
  start: number;
  end: number;
  text: string;
}

export const stripPts = (text: string, fileName: string): string => {
  const reject = (position: number, message: string): never => failAt(fileName, text, position, message);
  const { blocks, plain } = findBlocks(text, fileName);
  const file = parse(plain);
  // Also between quotes and in comments, there can be this character.
  for (let index = plain.indexOf(SATISFIES); index >= 0; index = plain.indexOf(SATISFIES, index + 1)) {
    if (!isText(file, index, index + 1)) reject(index, `${SATISFIES} comes right after the parentheses with the parameters of a function`);
  }
  const functions = functionsIn(file);
  const own = blocks.filter((block) => {
    if (functions.has(block.after)) return true;
    return isText(file, block.start, block.end) ? false : reject(block.start, `${SATISFIES} comes right after the parentheses with the parameters of a function`);
  });
  const [mistake] = (file as unknown as { parseDiagnostics: readonly ts.Diagnostic[] }).parseDiagnostics;
  if (mistake) reject(mistake.start ?? 0, lookAlike(text[mistake.start ?? 0] ?? "") ?? ts.flattenDiagnosticMessageText(mistake.messageText, "\n").replace(/\.$/, ""));

  const described = new Set<ts.Node>();
  const edits = own.flatMap(({ start, end, after, facts }): Edit[] => {
    const { node, target, field } = targetOf(functions.get(after)!) ?? reject(start, "Only a function with code can have facts, or a parameter that takes a function. For another type, nothing would check them");
    if (described.has(target)) reject(start, "There are facts about this parameter already");
    described.add(target);
    const tag = tagFor(facts, field, (message) => reject(start, message));
    return [{ start: placeOf(file, target), end: placeOf(file, target), text: `/** ${tag} */ ` }, removalOf(file, plain, node, after, end)];
  });

  let result = text;
  // From the end, so that what comes before stays where it is.
  for (const { start, end, text } of edits.sort((a, b) => b.start - a.start)) result = result.slice(0, start) + text + result.slice(end);
  return `${result.replace(/\s*$/, "")}\n${STRIPPED}${fileName.split(/[\\/]/).at(-1)}\n`;
};

const parse = (text: string): ts.SourceFile => ts.createSourceFile("file.ts", text, ts.ScriptTarget.ESNext, true, ts.ScriptKind.TS);

const blank = (text: string): string => text.replace(/[^\r\n]/g, " ");

/** Everything that looks like a block of facts, and the file without those, in which all else has the same position. */
const findBlocks = (text: string, fileName: string): { blocks: Block[]; plain: string } => {
  const blocks: Block[] = [];
  let plain = text;
  for (let start = text.indexOf(SATISFIES); start >= 0; start = text.indexOf(SATISFIES, start + 1)) {
    const after = text.slice(0, start).trimEnd().length;
    if (text[after - 1] !== ")") continue;
    const reader = createReader(text, fileName, start);
    try {
      reader.take(SATISFIES);
      const facts = reader.object();
      const end = reader.end();
      blocks.push({ start, end, after, facts });
      plain = plain.slice(0, start) + blank(plain.slice(start, end)) + plain.slice(end);
      start = end - 1;
    } catch (error) {
      // This could be in a text or a comment, which only what comes before it tells.
      const token = tokenAt(parse(plain.slice(0, start)), after - 1);
      if (token?.kind === ts.SyntaxKind.CloseParenToken && token.getStart() === after - 1) throw error;
    }
  }
  return { blocks, plain };
};

/** The smallest part of the file that has this position, with the comments in front of it. */
const tokenAt = (file: ts.SourceFile, position: number): ts.Node | undefined => {
  let node: ts.Node = file;
  for (;;) {
    const inner: ts.Node | undefined = node.getChildren(file).find(({ pos, end }) => pos <= position && position < end);
    if (!inner) return node === file ? undefined : node;
    node = inner;
  }
};

/** Whether all of this is in the same text or comment. */
const isText = (file: ts.SourceFile, start: number, end: number): boolean => {
  const token = tokenAt(file, start);
  if (!token) return false;
  if (start >= token.getStart(file)) return end <= token.end && (ts.isStringLiteralLike(token) || ts.isRegularExpressionLiteral(token) || ts.isTemplateLiteralToken(token) || isInJsDoc(token));
  const comments = [...(ts.getLeadingCommentRanges(file.text, token.pos) ?? []), ...(ts.getTrailingCommentRanges(file.text, token.pos) ?? [])];
  return isInJsDoc(token) || comments.some((comment) => comment.pos <= start && end <= comment.end);
};

const isInJsDoc = (node: ts.Node): boolean => ts.findAncestor(node, ts.isJSDoc) !== undefined;

/** All functions and types of functions, by where the parentheses with their parameters end. */
const functionsIn = (file: ts.SourceFile): ReadonlyMap<number, ts.SignatureDeclaration> => {
  const found = new Map<number, ts.SignatureDeclaration>();
  const visit = (node: ts.Node): void => {
    if (ts.isFunctionLike(node)) {
      const children = node.getChildren(file);
      const list = children.findIndex(({ kind, pos }) => kind === ts.SyntaxKind.SyntaxList && pos === node.parameters.pos);
      const close = children.slice(list + 1).find(({ kind }) => kind === ts.SyntaxKind.CloseParenToken);
      if (close) found.set(close.end, node as ts.SignatureDeclaration);
    }
    ts.forEachChild(node, visit);
  };
  visit(file);
  return found;
};

interface Target {
  /** The function or type that the facts are written in. */
  node: ts.SignatureDeclaration;
  /** What the tag goes before. */
  target: ts.Node;
  /** For a function, what it does. For one that is passed, what it may do. */
  field: "effects" | "allow";
}

const targetOf = (node: ts.SignatureDeclaration): Target | undefined => {
  if ("body" in node && node.body) return { node, target: node, field: "effects" };
  if (!ts.isFunctionTypeNode(node)) return undefined;
  // `(f: (() => void) | undefined) => ...`
  let type: ts.Node = node;
  while (ts.isParenthesizedTypeNode(type.parent) || ts.isUnionTypeNode(type.parent)) type = type.parent;
  const { parent } = type;
  return ts.isParameter(parent) && parent.type === type && !ts.isTypeNode(parent.parent) && !ts.isTypeElement(parent.parent) ? { node, target: parent, field: "allow" } : undefined;
};

/** The tag goes before the text about a function, because editors show the comment that is closest. */
const placeOf = (file: ts.SourceFile, node: ts.Node): number => {
  const comment = ts.getLeadingCommentRanges(file.text, node.getFullStart())?.findLast(({ pos }) => file.text.startsWith("/**", pos));
  return comment?.pos ?? node.getStart(file);
};

/** Takes the facts out. Lines stay, but `=>` has to be on the same line as what comes before it. */
const removalOf = (file: ts.SourceFile, plain: string, node: ts.SignatureDeclaration, after: number, end: number): Edit => {
  const lines = plain.slice(after, end).replace(/[^\r\n]/g, "");
  const arrow = ts.isArrowFunction(node) && !node.type ? node.equalsGreaterThanToken : undefined;
  if (!arrow) return { start: after, end, text: lines };
  const start = arrow.getStart(file);
  const between = plain.slice(end, start);
  return /\S/.test(between) || !/[\r\n]/.test(lines + between) ? { start: after, end, text: lines } : { start: after, end: arrow.end, text: ` =>${lines}${between.replace(/[^\r\n]/g, "")}` };
};

const tagFor = (facts: Facts, field: Target["field"], reject: (message: string) => never): string => {
  const { [field]: effects, ...others } = facts;
  for (const key of Object.keys(others)) {
    if (key === "allow") reject('"allow" is for a function that is passed. What a function does itself is in "effects"');
    if (key === "effects") reject('What a function that is passed may do is in "allow", and not in "effects"');
    if (key === "runs") reject('"runs" is found out from the code, so it cannot be written here');
    reject(`"${key}" is not a kind of fact that can be checked in source code`);
  }
  if (!Array.isArray(effects)) return reject(`"${field}" is missing, or is not a list. It is empty for a pure function`);
  return effects.length === 0 ? "@pure" : `@effects ${effects.map((effect) => nameOf(effect, reject)).join(", ")}`;
};

/** In a tag, `{ mutates: 0 }` is `mutates(0)`. */
const nameOf = (effect: unknown, reject: (message: string) => never): string => {
  // Nothing in it may end the comment.
  if (typeof effect === "string" && /^[\w:.-]+$/.test(effect)) return effect;
  const [[key, place] = ["", undefined], ...others] = isRecord(effect) ? Object.entries(effect) : [];
  const isPlace = place === "this" || (Number.isInteger(place) && (place as number) >= 0);
  return /^\w+$/.test(key) && isPlace && others.length === 0 ? `${key}(${String(place)})` : reject(`${JSON.stringify(effect)} is not an effect. It is a name such as "network", or a place such as { mutates: 0 }`);
};
