/**
 * Works around a crash of TypeScript 7.1. It writes numbers out, `1e20` as
 * `100000000000000000000`, and fails to give the syntax tree of a file if that is longer than all of the
 * text up to there. So this can only happen at the start of a file.
 */
import { closeSync, openSync, readSync } from "node:fs";
import * as ast from "typescript7/ast";

/** A written-out number has up to 25 characters. A `bigint` can have more, but is only a fifth longer than in the code. */
const START = 256;

const { BigIntLiteral, CloseBracketToken, CloseParenToken, EndOfFile, Identifier, NumericLiteral, SlashEqualsToken, SlashToken } = ast.SyntaxKind;

/** What can be divided. */
const VALUES: ReadonlySet<ast.SyntaxKind> = new Set([BigIntLiteral, CloseBracketToken, CloseParenToken, Identifier, NumericLiteral]);

/** Code with mistakes can have half a number, such as `0x`. */
const IS_WHOLE = /^(?:(?:\d[\d_]*|0[box][\da-f_]+)n|[^n]+)$/i;

const writtenOut = (literal: string): string => {
  const text = literal.replaceAll("_", "");
  return text.endsWith("n") ? `${BigInt(text.slice(0, -1))}n` : String(Number(text));
};

/** Digits only, and not a zero first, which would make it an octal number. */
const withoutExponent = (literal: string): string => {
  const isBig = literal.endsWith("n");
  const digits = (isBig ? literal.slice(0, -1) : literal).replace(/\D/g, "1").replace(/^0/, "1");
  return isBig ? `${digits}n` : digits;
};

/** Gives such numbers another value of the same length, so that all positions stay the same. What a number is does not matter for effects. */
export const withShortNumbers = (text: string): string => {
  if (!/\d/.test(text.slice(0, START))) return text;
  const scanner = ast.createScanner(true, undefined, text);
  let safe = text;
  let last = 0;
  for (let kind = scanner.scan(), before: ast.SyntaxKind | undefined; kind !== EndOfFile && scanner.getTokenStart() < START; before = kind, kind = scanner.scan()) {
    // `/1e20/` has no number. After a value, it would be a division.
    if ((kind === SlashToken || kind === SlashEqualsToken) && (before === undefined || !VALUES.has(before))) kind = scanner.reScanSlashToken();
    const [start, end] = [scanner.getTokenStart(), scanner.getTokenEnd()];
    // The scanner stands still at what it does not expect. Without knowing the syntax, that can also happen in good code.
    if (end <= last) break;
    last = end;
    if (kind !== NumericLiteral && kind !== BigIntLiteral) continue;
    const literal = text.slice(start, end);
    if (IS_WHOLE.test(literal) && writtenOut(literal).length > end) safe = safe.slice(0, start) + withoutExponent(literal) + safe.slice(end);
  }
  return safe;
};

/** Whether a file has to be looked at as a whole. This only reads its start, because there can be thousands. */
export const mayHaveLongNumber = (fileName: string): boolean => {
  let file: number | undefined;
  try {
    file = openSync(fileName, "r");
    const start = Buffer.alloc(START);
    const text = start.toString("latin1", 0, readSync(file, start, 0, START, 0));
    return /\d[\d_]*\.?\d*e\+?\d|0x[\da-f_]{9}|\d{17}/i.test(text);
  } catch {
    // Not every file of a program is on the disk.
    return false;
  } finally {
    if (file !== undefined) closeSync(file);
  }
};
