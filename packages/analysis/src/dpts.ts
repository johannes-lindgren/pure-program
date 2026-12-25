/**
 * Reads and writes `.d.pts` files, which have the same content as `Effects`, but
 * with signatures as in TypeScript:
 *
 *     module "my-lib" ⊨ { import: { effects: [] } } {
 *       load(url, onDone: (user) ⊨ { runs: "later" }) ⊨ { effects: ["network"] } => () ⊨ { effects: [] }
 *     }
 *
 * After `⊨` comes one block of JSON5 with facts. The signature says where they
 * belong: what a function gets is in `params`, what comes after `=>` in `returns`,
 * and what is between `{}` in `inside`. This does not know what the facts mean, so
 * a new kind of fact needs no change here. `parseLibraryEffects` checks them.
 */
import { isRecord, spaced, versionsOf, type Effects, type VersionedEffects } from "./effects.js";
import { createReader, SATISFIES, type Reader } from "./facts.js";

type Fields = Record<string, unknown>;

/** Whether the library gives a value, such as what a function returns, or gets it from its caller. */
type Side = "given" | "passed";

/** The parameters of the function of the library around a value. A value can be one of these. */
type Scope = readonly string[] | undefined;

/** Before the facts about a promise: `load() => Promise ⊨ { effects: ["throws"] }`. */
const PROMISE = "Promise";

/** These have a place in the signature, and are not allowed in the block, so that there is one way to write something. */
const IN_SIGNATURE: Readonly<Record<string, string>> = {
  params: "in the parentheses, as in f(callback: (value) ⊨ { ... })",
  returns: "after =>, as in f() => () ⊨ { ... }",
  promise: "in front of facts of its own, as in f() => Promise ⊨ { effects: [\"throws\"] }",
  inside: "between {}, as in f() => { stop: () ⊨ { ... } }",
  generated: "on a line of its own, as in generated f() ⊨ { ... }",
};

/** Reads a file. What the facts say is not checked yet. An error starts with the file and the line. */
export const readDpts = (text: string, fileName: string): Effects => {
  const reader = createReader(text, fileName);
  const { fail, is, take, tryTake } = reader;
  const all = new Map<string, unknown>();

  while (!is("end")) {
    const start = reader.token();
    const isGlobals = tryTake("globals");
    if (!isGlobals) take("module", 'A file has blocks such as module "react" { ... }');
    const path = isGlobals ? "globals" : reader.string('After "module" comes an import path, such as "react"');
    if (!isGlobals && path === "globals") fail("the functions of JavaScript itself are in globals { ... }, without module", start);
    const add = (value: unknown): void => {
      if (!all.has(path)) return void all.set(path, value);
      // Each version of a library has a block of its own.
      const others = [all.get(path)].flat();
      const versions = [...others, value].map((one) => (isRecord(one) && !isGlobals ? one.version : undefined));
      // `pure-program generate` can have a version twice, with other versions of what it uses.
      const isMade = isRecord(value) && value.checker !== undefined;
      if (versions.includes(undefined) || (!isMade && new Set(versions).size < versions.length)) fail(`${path} is described twice${isGlobals ? "" : ". That is only for several versions, each with its own `version`"}`, start);
      all.set(path, [...others, value]);
    };
    if (isGlobals) add(readFunctions(reader));
    else if (is(SATISFIES) && reader.peek(1).text === "false") {
      take(SATISFIES);
      take("false");
      add(false);
    } else {
      const facts = is(SATISFIES) ? readFacts(reader, { functions: "between {} after the block" }) : {};
      add(is("{") ? { ...facts, functions: readFunctions(reader) } : facts);
    }
  }
  return Object.fromEntries(all) as Effects;
};

const readFacts = (reader: Reader, elsewhere = IN_SIGNATURE): Fields => {
  reader.take(SATISFIES);
  const start = reader.token();
  const facts = reader.object();
  for (const [key, place] of Object.entries(elsewhere)) if (Object.hasOwn(facts, key)) reader.fail(`"${key}" does not go in the block. Write it ${place}`, start);
  return facts;
};

const readFunctions = (reader: Reader): Fields => {
  const { fail, is, take } = reader;
  const functions = new Map<string, Fields>();
  const generated = new Map<string, { entry: Fields; start: ReturnType<Reader["token"]> }>();
  take("{");
  while (!is("}")) {
    const start = reader.token();
    // A function can have this name too: `generated()`.
    const isGenerated = is("generated") && !["(", "."].includes(reader.peek(1).text);
    if (isGenerated) take("generated");
    const name = reader.name();
    if ((isGenerated ? generated : functions).has(name)) fail(`${name} is described twice`, start);
    if (!is("(")) fail(`After the name ${name} come its parameters, as in ${name}()`);
    const entry = readNode(reader, "given", undefined) as Fields;
    if (isGenerated) generated.set(name, { entry, start });
    else functions.set(name, entry);
  }
  take("}");
  for (const [name, { entry, start }] of generated) {
    const own = functions.get(name) ?? fail(`there is no entry for ${name} that this was generated for`, start);
    functions.set(name, { ...own, generated: entry });
  }
  return Object.fromEntries(functions);
};

/** A value, with everything that is said about it. */
const readNode = (reader: Reader, side: Side, scope: Scope): unknown => {
  const { fail, is, take, tryTake } = reader;
  if (is(PROMISE)) {
    take(PROMISE);
    const promise = readFacts(reader);
    if (!tryTake("&")) return { promise };
    const inside = readNode(reader, side, scope);
    return { ...(isRecord(inside) ? inside : inside === "new" ? { new: true } : fail("A promise is not a primitive value")), promise };
  }
  if (!is("(") && !is("{") && !is(SATISFIES)) return readWord(reader, side, scope);

  const signature = is("(") ? readParameters(reader, side, scope) : undefined;
  if (signature && is("{")) fail("Between a signature and what is inside of the same value comes &");
  const inside = (signature ? tryTake("&") : is("{")) ? readInside(reader, side, scope) : undefined;
  const facts: Fields = is(SATISFIES) ? readFacts(reader) : {};
  const { params, rest } = signature ?? {};
  if (rest !== undefined && Object.hasOwn(facts, "rest")) fail('"rest" is there twice, since the signature has ...');
  if (!signature && is("=>")) fail("Only a function can return something. Write its parameters first, as in () => ...");
  const isReturning = signature !== undefined && tryTake("=>");
  const returns = isReturning ? readNode(reader, side, side === "given" ? signature.names : scope) : undefined;
  return {
    ...facts,
    ...(params && Object.keys(params).length > 0 && { params }),
    ...(rest !== undefined && { rest }),
    ...(inside && { inside }),
    ...(isReturning && { returns }),
  };
};

/** `new`, `primitive`, or the name of a parameter. */
const readWord = (reader: Reader, side: Side, scope: Scope): unknown => {
  const token = reader.token();
  const { text } = token;
  if (token.kind !== "word") return reader.fail(`A description was expected, such as () ⊨ { effects: [] }, but this is ${text || "the end of the file"}`);
  reader.take(text);
  if (side === "given" && (text === "new" || text === "primitive")) return text;
  if (side === "given" && text === "this") return { param: text };
  const position = scope?.indexOf(text) ?? -1;
  if (side === "given" && position >= 0) return { param: position };
  return reader.fail(
    side === "given"
      ? `"${text}" is not "new", "primitive", "this", or a parameter of the function that gives this value. Types cannot be written here yet, so leave them out`
      : `"${text}" does not say what happens to a function that is passed. Types cannot be written here yet, so leave them out`,
    token,
  );
};

const readParameters = (reader: Reader, side: Side, scope: Scope): { names: string[]; params: Fields; rest?: number } => {
  const { fail, is, take, tryTake } = reader;
  const names = namesAhead(reader);
  const params: Fields = {};
  let index = 0;
  let rest: number | undefined;
  take("(");
  while (!is(")")) {
    const start = reader.token();
    if (Object.hasOwn(params, "*")) fail("* stands for all other parameters, so it is the last one");
    if (tryTake("*")) {
      params["*"] = readItem(reader, otherSide(side), innerScope(side, names, scope)) ?? fail("* needs a description, as in * ⊨ { runs: \"later\" }", start);
    } else {
      if (rest !== undefined) fail("Only * can come after the parameter with ...");
      if (tryTake("...")) {
        if (side === "passed") fail("... is only for functions of the library", start);
        rest = index;
      }
      const name = reader.word("The name of a parameter was expected");
      if (name === "new" || name === "primitive" || name === "this" || name === PROMISE) fail(`A parameter cannot be called "${name}", because that has a meaning of its own`, start);
      if (names.indexOf(name) !== index) fail(`There are two parameters with the name ${name}`, start);
      const item = readItem(reader, otherSide(side), innerScope(side, names, scope));
      if (item !== undefined) params[index] = item;
      index++;
    }
    if (!is(")")) take(",", "Between parameters comes a comma");
  }
  take(")");
  return { names, params, ...(rest !== undefined && { rest }) };
};

const otherSide = (side: Side): Side => (side === "given" ? "passed" : "given");

/** The names of all parameters, since what is said about one can mention those after it. */
const namesAhead = (reader: Reader): string[] => {
  const names: string[] = [];
  let depth = 0;
  for (let offset = 0; ; offset++) {
    const { text, kind } = reader.peek(offset);
    if (kind === "end") return names;
    if (kind !== "other") continue;
    if ("({[".includes(text)) depth++;
    if (")}]".includes(text)) depth--;
    if (depth === 0) return names;
    if (depth !== 1 || (text !== "(" && text !== ",")) continue;
    const next = reader.peek(offset + 1);
    const { kind: nextKind, value } = next.text === "..." ? reader.peek(offset + 2) : next;
    if (nextKind === "word") names.push(value);
  }
};

const innerScope = (side: Side, names: readonly string[], scope: Scope): Scope => (side === "given" ? names : scope);

const readInside = (reader: Reader, side: Side, scope: Scope): Fields => {
  const { fail, is, take } = reader;
  const members = new Map<string, unknown>();
  take("{");
  while (!is("}")) {
    const start = reader.token();
    const name = reader.key();
    if (members.has(name)) fail(`${name} is described twice`, start);
    members.set(name, readItem(reader, side, scope) ?? fail(`${name} needs a description, as in ${name}: () ⊨ { ... }`, start));
    if (!is("}")) take(",", "Between the parts of an object comes a comma");
  }
  take("}");
  return Object.fromEntries(members);
};

/** What comes after a name: `: () ⊨ { ... }`, or `⊨ { ... }`. Undefined if there is nothing. */
const readItem = (reader: Reader, side: Side, scope: Scope): unknown => {
  if (reader.is(SATISFIES)) return readNode(reader, side, scope);
  if (!reader.tryTake(":")) return undefined;
  if (reader.is(SATISFIES)) reader.fail("Before ⊨ comes a name or a signature, and no colon");
  return readNode(reader, side, scope);
};

/** The names that the parameters of a function have, for a file that is easier to read. */
export interface Names {
  parameters: readonly string[];
  parameter(index: number): Names | undefined;
  returned(): Names | undefined;
  inside(name: string): Names | undefined;
}

const IS_NAME = /^[a-z_$][\w$]*$/i;
const isWord = (name: string): boolean => IS_NAME.test(name) && !["new", "primitive", "this", PROMISE].includes(name);
const isPosition = (key: string): boolean => /^(?:0|[1-9]\d*)$/.test(key);
const keyOf = (key: string): string => (IS_NAME.test(key) ? key : JSON.stringify(key));
const memberOf = (key: string): string => (key === "*" || isPosition(key) ? key : keyOf(key));
const nameOf = (name: string): string => (name === "*" || (/^[a-z_$][\w$]*(?:\.[a-z_$][\w$]*)*$/i.test(name)) ? name : JSON.stringify(name));

/** More parameters than this are not written out. */
const MAX_PARAMETERS = 255;

/** Writes a file, with each function on a line of its own. Reading it gives the same again. */
export const writeDpts = (effects: Effects, namesOf: (path: string, name: string) => Names | undefined = () => undefined): string => {
  const isList = (path: string, library: Effects[string]): library is VersionedEffects => path !== "globals" && Array.isArray(library);
  const all = Object.entries(effects).flatMap(([path, library]): [string, Effects[string]][] => (isList(path, library) ? versionsOf(library).map((version) => [path, version]) : [[path, library]]));
  const blocks = all.flatMap(([path, library]) => {
    if (library === undefined) return [];
    if (library === false) return [`module ${JSON.stringify(path)} ${SATISFIES} false`];
    const isGlobals = path === "globals";
    const { functions, ...facts } = (isGlobals ? { functions: library } : library) as { functions?: Record<string, Fields> };
    const head = [...(isGlobals ? ["globals"] : ["module", JSON.stringify(path)]), ...factsOf(facts)].join(" ");
    if (!functions) return [head];
    const lines = Object.entries(functions).flatMap(([name, { generated, ...entry }]) => {
      const names = namesOf(path, name);
      const write = (entry: Fields): string => `${nameOf(name)}${writeNode(entry, "given", undefined, names, true)}`;
      return [write(entry), ...(isRecord(generated) ? [`generated ${write(generated)}`] : [])];
    });
    return [lines.length > 0 ? `${head} {\n${lines.map((line) => `  ${line}\n`).join("")}}` : `${head} {}`];
  });
  return `${blocks.join("\n\n")}\n`;
};

const factsOf = (facts: Fields): string[] => {
  const text = spaced(facts, keyOf);
  return text === "{}" ? [] : [SATISFIES, text];
};

const writeNode = (value: unknown, side: Side, scope: Scope, names: Names | undefined, isEntry = false): string => {
  if (!isRecord(value)) return String(value);
  if (isRecord(value.promise) && !isEntry) {
    const { promise, ...others } = value;
    const text = `${PROMISE} ${SATISFIES} ${spaced(promise, keyOf)}`;
    return Object.values(others).some((field) => field !== undefined) ? `${text} & ${writeNode(others, side, scope, names)}` : text;
  }
  const { params, returns, inside, ...others } = value;
  const isOnly = Object.values(value).filter((field) => field !== undefined).length === 1;
  if (isOnly && side === "given" && !isEntry && value.param !== undefined) {
    const name = value.param === "this" ? "this" : scope?.[value.param as number];
    if (name !== undefined) return name;
  }
  const given = (params ?? {}) as Fields;
  const own = parametersOf(value, side, names);
  const last = own.length - 1;
  const isSpread = side === "given" && others.rest !== undefined && others.rest === last;
  if (isSpread) delete others.rest;
  const isFunction = isEntry || isSpread || params !== undefined || returns !== undefined || others.effects !== undefined || (names?.parameters.length ?? 0) > 0;
  const facts = factsOf(others);
  if (!isFunction && !inside && facts.length > 0) return facts.join(" ");

  const inner = side === "given" ? own : scope;
  const parameters = [
    ...own.map((name, index) => `${isSpread && index === last ? "..." : ""}${name}${writeItem(given[index], otherSide(side), inner, names?.parameter(index))}`),
    ...(given["*"] === undefined ? [] : [`*${writeItem(given["*"], otherSide(side), inner, undefined)}`]),
  ];
  const members = isRecord(inside) && Object.entries(inside).filter(([, item]) => item !== undefined).map(([key, item]) => `${memberOf(key)}${writeItem(item, side, scope, names?.inside(key))}`);
  const object = members && (members.length > 0 ? `{ ${members.join(", ")} }` : "{}");
  const signature = isFunction || !object ? [`(${parameters.join(", ")})`] : [];
  return [...signature, ...(object ? [...(signature.length > 0 ? ["&"] : []), object] : []), ...facts, ...(returns === undefined ? [] : ["=>", writeNode(returns, side, side === "given" ? own : scope, names?.returned())])].join(" ");
};

const writeItem = (item: unknown, side: Side, scope: Scope, names: Names | undefined): string => {
  if (item === undefined) return "";
  const text = writeNode(item, side, scope, names);
  return text.startsWith(SATISFIES) ? ` ${text}` : `: ${text}`;
};

/** A name for each parameter that something is said about, and for all that are known. */
const parametersOf = (value: Fields, side: Side, names: Names | undefined): readonly string[] => {
  const described = Object.keys((value.params ?? {}) as Fields).filter(isPosition).map(Number);
  if (described.some((index) => index >= MAX_PARAMETERS)) throw new Error(`A .d.pts file cannot describe more than ${MAX_PARAMETERS} parameters`);
  const mentioned = side === "given" ? placesIn(value).filter((index) => index < MAX_PARAMETERS) : [];
  const count = Math.max(names?.parameters.length ?? 0, ...[...described, ...mentioned].map((index) => index + 1));
  const found: string[] = [];
  for (let index = 0; index < count; index++) {
    const known = names?.parameters[index];
    let name = known !== undefined && isWord(known) ? known : (LETTERS[index] ?? `p${index}`);
    while (found.includes(name)) name += "_";
    found.push(name);
  }
  return found;
};

const LETTERS = "abcdefghijklmnopqrstuvwxyz";

/** The positions of parameters in the facts about a function, and in what it returns. */
const placesIn = (value: Fields): number[] => {
  const { params: _, returns, inside: __, param: ___, keeps: ____, keepsInside: _____, ...facts } = value;
  const inFact = (fact: unknown): number[] => (typeof fact === "number" ? [fact] : Array.isArray(fact) ? fact.flatMap(inFact) : isRecord(fact) ? Object.values(fact).flatMap(inFact) : []);
  const inResult = (result: unknown): number[] => (isRecord(result) ? [...inFact(result.param), ...Object.values((result.inside ?? {}) as Fields).flatMap(inResult)] : []);
  return [...inFact(facts), ...inResult(returns)];
};
