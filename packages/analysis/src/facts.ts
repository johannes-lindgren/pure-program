/** Reads blocks of facts, which are JSON5, and what is around them. Both `.d.pts` and `.pts` files have these. */
import ts from "@pure-program/typescript";

/** Stands between a signature and its facts. In logic, it means "satisfies". */
export const SATISFIES = "⊨";

const LOOK_ALIKES = "⊧⊢⊦⊩⊫⊬⊭⊮⊯╞╟├┠┝";

export interface Token {
  kind: "word" | "string" | "number" | "other" | "end";
  /** What is in the file. */
  text: string;
  /** For a string, what is between the quotes. */
  value: string;
  start: number;
  end: number;
}

export interface Reader {
  token(): Token;
  /** The one that comes this many tokens later. */
  peek(offset: number): Token;
  /** Whether the next token is this. `"end"` stands for the end of the file. */
  is(text: string): boolean;
  tryTake(text: string): boolean;
  take(text: string, hint?: string): void;
  word(hint: string): string;
  string(hint: string): string;
  /** The name of a function, such as `vec3.add`, `"#private"` or `*`. */
  name(): string;
  /** The name of something in an object. */
  key(): string;
  /** An object in JSON5. */
  object(): Record<string, unknown>;
  /** Where the last thing that was read ends. */
  end(): number;
  fail(message: string, token?: Token): never;
}

/** Why a character is not the right one, if it is easy to take for it. */
export const lookAlike = (character: string): string | undefined =>
  character !== "" && LOOK_ALIKES.includes(character) ? `This is ${character} (${codeOf(character)}), which only looks like ${SATISFIES} (${codeOf(SATISFIES)})` : undefined;

/** Throws an error that starts with the file and the line. */
export const failAt = (fileName: string, text: string, position: number, message: string): never => {
  const before = text.slice(0, position).split(/\r\n|\n|\r/);
  throw new Error(`${fileName}:${before.length}:${before.at(-1)!.length + 1}: ${message}`);
};

/** `start` is where in the text to begin. Nothing before that is read, and nothing after what is asked for. */
export const createReader = (text: string, fileName: string, start = 0): Reader => {
  const tokens: Token[] = [];
  let mistake: string | undefined;
  const scanner = ts.createScanner(ts.ScriptTarget.ESNext, true, ts.LanguageVariant.Standard, text, ({ message }, _, argument = "") => (mistake ??= message.replace("{0}", String(argument)).replace(/\.$/, "")), start);

  const reject = (message: string, position: number): never => failAt(fileName, text, position, message);

  const scan = (): Token => {
    const last = tokens.at(-1);
    if (last?.kind === "end") return last;
    mistake = undefined;
    const kind = scanner.scan();
    const [start, end] = [scanner.getTokenStart(), scanner.getTokenEnd()];
    const token = { text: text.slice(start, end), value: scanner.getTokenValue(), start, end };
    if (token.text === SATISFIES) return { ...token, kind: "other" };
    const problem = lookAlike(token.text) ?? mistake;
    if (problem !== undefined) return reject(problem, start);
    if (kind === ts.SyntaxKind.EndOfFileToken) return { ...token, kind: "end" };
    if (kind === ts.SyntaxKind.StringLiteral) return { ...token, kind: "string" };
    if (kind === ts.SyntaxKind.NumericLiteral) return { ...token, kind: "number" };
    if (kind === ts.SyntaxKind.Identifier || (kind >= ts.SyntaxKind.FirstKeyword && kind <= ts.SyntaxKind.LastKeyword)) return { ...token, kind: "word" };
    return { ...token, kind: "other" };
  };
  const at = (index: number): Token => {
    while (tokens.length <= index) tokens.push(scan());
    return tokens[index]!;
  };

  let index = 0;
  const token = (): Token => at(index);
  const next = (): Token => at(index++);
  const fail = (message: string, { start }: Token = token()): never => reject(message, start);
  const shown = ({ kind, text }: Token): string => (kind === "end" ? "the end of the file" : text);
  const is = (text: string): boolean => (text === "end" && token().kind === "end") || ((token().kind === "word" || token().kind === "other") && token().text === text);
  const tryTake = (text: string): boolean => {
    const isNext = is(text);
    if (isNext) index++;
    return isNext;
  };
  const take = (text: string, hint = `${text} was expected`): void => {
    if (!tryTake(text)) fail(`${hint}, but this is ${shown(token())}`);
  };
  const word = (hint: string): string => (token().kind === "word" ? next().value : fail(`${hint}, but this is ${shown(token())}`));
  const string = (hint: string): string => (token().kind === "string" ? next().value : fail(`${hint}, but this is ${shown(token())}`));

  const value = (): unknown => {
    const { kind, text, value } = token();
    if (kind === "string") return next().value;
    if (is("{")) return object();
    if (is("[")) return list();
    const sign = is("-") ? -1 : 1;
    if (is("-") || is("+")) index++;
    if (token().kind === "number") {
      const { text } = token();
      if (!/^(?:0x[\da-f]+|(?:(?:0|[1-9]\d*)(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?)$/i.test(text)) fail(`${text} is not a number in JSON5`);
      index++;
      return sign * Number(text);
    }
    if (kind === "word" && (value === "true" || value === "false" || value === "null")) {
      index++;
      return value === "null" ? null : value === "true";
    }
    return fail(`A value was expected, but this is ${text || "the end of the file"}${kind === "word" ? `. A text needs quotes: "${text}"` : ""}`);
  };
  const list = (): unknown[] => {
    const items: unknown[] = [];
    take("[");
    while (!is("]")) {
      items.push(value());
      if (!is("]")) take(",");
    }
    take("]");
    return items;
  };
  const object = (): Record<string, unknown> => {
    const fields = new Map<string, unknown>();
    take("{");
    while (!is("}")) {
      const start = token();
      const key = start.kind === "string" ? next().value : word("The name of a field was expected");
      // JSON5 takes the last one, which would hide the first.
      if (fields.has(key)) fail(`"${key}" is there twice`, start);
      take(":");
      fields.set(key, value());
      if (!is("}")) take(",");
    }
    take("}");
    // Unlike an assignment, this is safe for `__proto__`.
    return Object.fromEntries(fields);
  };

  const name = (): string => {
    if (tryTake("*")) return "*";
    if (token().kind === "string") return next().value;
    let found = word("The name of a function was expected");
    while (tryTake(".")) found += `.${word("A name was expected after the dot")}`;
    return found;
  };
  const key = (): string => {
    if (tryTake("*")) return "*";
    if (token().kind === "string" || (token().kind === "number" && /^(?:0|[1-9]\d*)$/.test(token().text))) return next().value;
    return word("A name was expected");
  };

  return { token, peek: (offset) => at(index + offset), is, tryTake, take, word, string, name, key, object, end: () => tokens[index - 1]?.end ?? start, fail };
};

const codeOf = (character: string): string => `U+${character.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}`;
