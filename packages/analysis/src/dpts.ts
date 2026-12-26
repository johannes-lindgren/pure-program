/**
 * Writes `.d.pts` files, which say what `Effects` say, but with signatures as in
 * TypeScript. They are only for people to read:
 *
 *     module "my-lib" ⊨ { import: { effects: [] } } {
 *       load(url, onDone: (user) ⊨ { runs: "later" }) ⊨ { effects: ["network"] } => () ⊨ { effects: [] }
 *     }
 *
 * After `⊨` comes one block of JSON5 with facts. The signature says where they
 * belong: what a function gets is in `params`, what comes after `=>` in `returns`,
 * and what is between `{}` in `inside`. This does not know what the facts mean, so
 * a new kind of fact needs no change here.
 */
import { isRecord, spaced, versionsOf, type Effects, type LibraryEffects, type VersionedEffects } from "./effects.js";
import { SATISFIES } from "./facts.js";

type Fields = Record<string, unknown>;

/** Whether the library gives a value, such as what a function returns, or gets it from its caller. */
type Side = "given" | "passed";
const otherSide = (side: Side): Side => (side === "given" ? "passed" : "given");

/** The parameters of the function of the library around a value. A value can be one of these. */
type Scope = readonly string[] | undefined;

/** Before the facts about a promise: `load() => Promise ⊨ { effects: ["throws"] }`. */
const PROMISE = "Promise";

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

/** Writes a file, with each function on a line of its own. Only what `pure-program generate` needs for itself is left out. */
export const writeDpts = (effects: Effects, namesOf: (path: string, name: string) => Names | undefined = () => undefined): string => {
  const isList = (path: string, library: Effects[string]): library is VersionedEffects => path !== "globals" && Array.isArray(library);
  const all = Object.entries(effects).flatMap(([path, library]): [string, Effects[string]][] => (isList(path, library) ? versionsOf(library).map((version) => [path, version]) : [[path, library]]));
  const blocks = all.flatMap(([path, library]) => {
    if (library === undefined) return [];
    if (library === false) return [`module ${JSON.stringify(path)} ${SATISFIES} false`];
    const isGlobals = path === "globals";
    const { functions, ...facts } = (isGlobals ? { functions: library } : withoutOrigin(library as LibraryEffects, effects[path] as VersionedEffects)) as { functions?: Record<string, Fields> };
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

/** What a library does, and its version, without how that was found out. */
const withoutOrigin = (library: LibraryEffects, all: VersionedEffects): LibraryEffects => {
  const { package: _, checker: __, format: ___, productionOnly: ____, environment: _____, files: ______, dependencies, ...others } = library;
  // One version can be there twice, with other versions of what it uses. Only those tell them apart.
  const isTwice = versionsOf(all).filter(({ version }) => version === library.version).length > 1;
  return { ...others, ...(isTwice && dependencies && { dependencies }) };
};

const factsOf = (facts: Fields): string[] => {
  const text = spaced(facts, keyOf, true);
  return text === "{}" ? [] : [SATISFIES, text];
};

const writeNode = (value: unknown, side: Side, scope: Scope, names: Names | undefined, isEntry = false): string => {
  if (!isRecord(value)) return String(value);
  if (isRecord(value.promise) && !isEntry) {
    const { promise, ...others } = value;
    const text = `${PROMISE} ${SATISFIES} ${spaced(promise, keyOf, true)}`;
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
