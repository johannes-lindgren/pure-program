// Fails when TypeScript declares a function that the catalog does not have.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { test } from "node:test";
import ts from "typescript";

const { functions } = JSON.parse(readFileSync(new URL("../catalog.json", import.meta.url), "utf8"));

const directory = dirname(ts.getDefaultLibFilePath({}));
const program = ts.createProgram([join(directory, "lib.esnext.d.ts")], {
  lib: ["lib.esnext.d.ts"],
  types: [],
  noLib: false,
});
const checker = program.getTypeChecker();

/** The same as `nameOf` in packages/eslint-utils/src/typescript-host.ts. */
const nameOf = (declaration) => {
  const symbol = checker.getSymbolAtLocation(declaration.name ?? declaration);
  if (symbol) return checker.getFullyQualifiedName(symbol).replace(/^global\./, "");
  const name = declaration.parent.name?.text ?? "";
  return ts.isConstructSignatureDeclaration(declaration) || ts.isConstructorDeclaration(declaration)
    ? `new ${name}`
    : name;
};

const isMember = (node) => ts.isInterfaceDeclaration(node.parent) || ts.isClassDeclaration(node.parent);

/** Name → position of the rest parameter, if any. */
const declared = new Map();
for (const file of program.getSourceFiles()) {
  if (!basename(file.fileName).startsWith("lib.")) continue;
  const visit = (node) => {
    const isFunction =
      ts.isFunctionDeclaration(node) ||
      (isMember(node) &&
        (ts.isMethodSignature(node) ||
          ts.isMethodDeclaration(node) ||
          ts.isCallSignatureDeclaration(node) ||
          ts.isConstructSignatureDeclaration(node) ||
          ts.isConstructorDeclaration(node)));
    if (isFunction) {
      const parameters = node.parameters.filter((parameter) => parameter.name.getText() !== "this");
      const rest = parameters.findIndex((parameter) => parameter.dotDotDotToken);
      declared.set(nameOf(node), Math.max(rest, declared.get(nameOf(node)) ?? -1));
    }
    ts.forEachChild(node, visit);
  };
  ts.forEachChild(file, visit);
}

test("the catalog has every function that TypeScript declares for JavaScript itself", () => {
  assert.ok(declared.size > 1000);
  assert.deepEqual(
    [...declared.keys()].filter((name) => !(name in functions)),
    [],
  );
});

/** The checker uses TypeScript 7.1, which declares these. TypeScript 6.0 does not. */
const newer = new Set(["IteratorConstructor.concat", "IteratorObject.chunks", "IteratorObject.includes", "IteratorObject.join"]);

test("the catalog has no names that TypeScript does not declare", () => {
  const accessor = /^get /;
  assert.deepEqual(
    Object.entries(functions)
      .filter(([name, entry]) => !declared.has(name) && !newer.has(name) && !accessor.test(entry.js ?? ""))
      .map(([name]) => name),
    [],
  );
});

test("rest parameters are where the catalog says", () => {
  const wrong = [...declared].filter(
    ([name, rest]) =>
      functions[name]?.js && (functions[name].rest ?? -1) !== rest && !functions[name].js.startsWith("get "),
  );
  assert.deepEqual(wrong, []);
});

test("entries only use known fields and words", () => {
  const position = (value) => value === "this" || Number.isInteger(value);
  const lists = (value) => Array.isArray(value) && value.every(position);
  const words = (allowed) => (value) => Array.isArray(value) && value.every((word) => allowed.includes(word));
  const text = (value) => typeof value === "string";
  const returns = (value) => position(value) || ["new", "inside", "primitive", "callback"].includes(value);
  const fields = {
    js: text,
    spec: text,
    note: text,
    throws: text,
    throwsUnless: text,
    returns,
    rest: Number.isInteger,
    contract: (value) => value === true,
    cautious: (value) => value === true,
    effects: words(["sideEffect", "unknown"]),
    touches: words(["clock", "random", "garbageCollection", "sharedMemory", "globalState", "code"]),
    environment: words(["locale", "timeZone", "dateParsing"]),
    engine: words(["localeData", "timeZoneData", "math", "output"]),
    mutates: lists,
    stores: lists,
    shares: lists,
    calls: lists,
    later: lists,
    implicit: (value) =>
      Object.entries(value).every(
        ([kind, at]) =>
          ["convert", "getters", "iterate", "then", "toJSON", "species", "symbols", "traps"].includes(kind) && lists(at),
      ),
    unless: (value) => value.every(({ when }) => text(when)),
  };
  const wrong = [];
  for (const [name, entry] of Object.entries(functions)) {
    if (entry.throwsUnless && !entry.throws) wrong.push(`${name}.throwsUnless`);
    for (const [field, value] of Object.entries(entry)) if (!fields[field]?.(value)) wrong.push(`${name}.${field}`);
    if (!entry.effects) wrong.push(`${name} has no effects`);
  }
  assert.deepEqual(wrong, []);
});
