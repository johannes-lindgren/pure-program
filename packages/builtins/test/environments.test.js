// Fails when a list has a name that no type declares, since nothing would ever look that up.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import ts from "typescript";

const pathOf = (name) => fileURLToPath(new URL(name, import.meta.url));
const listOf = (name) => JSON.parse(readFileSync(pathOf(`../${name}.json`), "utf8"));

/** The module around a declaration, as in `crates/analysis/src/environment.rs`. */
const moduleAround = (node) => {
  const around = ts.findAncestor(node, (each) => ts.isModuleDeclaration(each) && (ts.isStringLiteral(each.name) || each.name.text === "global"));
  return around && ts.isStringLiteral(around.name) ? around.name.text.replace(/^node:/, "") : undefined;
};

/** The names of all functions in some types, as `with_module` in `crates/analysis/src/builtins.rs` makes them. */
const namesIn = (files, isOwn) => {
  const program = ts.createProgram(files.map(pathOf), { lib: ["lib.esnext.d.ts", "lib.dom.d.ts", "lib.dom.iterable.d.ts"], types: [], skipLibCheck: true });
  const checker = program.getTypeChecker();
  const names = new Set();
  const nameOf = (node) => {
    const symbol = checker.getSymbolAtLocation(node.name ?? node);
    if (symbol) return checker.getFullyQualifiedName(symbol).replace(/^global\./, "");
    const { parent } = node;
    const isVariable = ts.isTypeLiteralNode(parent) && ts.isVariableDeclaration(parent.parent);
    const name = (isVariable ? checker.getFullyQualifiedName(checker.getSymbolAtLocation(parent.parent.name)) : parent.name?.text) ?? "";
    return ts.isConstructSignatureDeclaration(node) || ts.isConstructorDeclaration(node) ? `new ${name}` : name;
  };
  const visit = (node) => {
    if (ts.isFunctionLike(node)) {
      const [, start = "", quoted, rest = ""] = /^(new )?("[^"]*"\.?)?(.*)$/s.exec(nameOf(node));
      const module = moduleAround(node);
      const own = quoted !== undefined && rest === "" ? module : rest;
      names.add(start + (module === undefined || own === module || own.startsWith(`${module}.`) ? own : `${module}.${own}`));
    }
    ts.forEachChild(node, visit);
  };
  for (const file of program.getSourceFiles()) if (isOwn(file.fileName)) visit(file);
  return names;
};

const isStandard = (name) => /\/typescript\/lib\/lib\.[^/]*$/.test(name);
const isDeclaredIn = (...lists) => (name) => lists.some((names) => names.has(name));

const libraries = namesIn(["../cloudflare.d.ts", "../node.d.ts"], (name) => !isStandard(name));
const browser = namesIn(["../node.d.ts"], isStandard);

/** Only newer versions of `@types/node` than the one that is installed here declare these. They were compared with 26.6.12. */
const IS_NEWER = /^(path\.\w+|events\.EventEmitter\.InternalEventEmitter\.\w+|new util\.TextEncoder)$/;

test("every name in the list of Node.js is declared", () => {
  const node = namesIn(["../node_modules/@types/node/index.d.ts"], (name) => !isStandard(name));
  assert.deepEqual(Object.keys(listOf("node")).filter((name) => !isDeclaredIn(libraries, node)(name) && !IS_NEWER.test(name)), []);
});

test("every name in the list of Cloudflare Workers is declared", () => {
  const workers = namesIn(["../node_modules/@cloudflare/workers-types/index.d.ts"], (name) => !isStandard(name));
  assert.deepEqual(Object.keys(listOf("cloudflare")).filter((name) => !isDeclaredIn(libraries, workers)(name)), []);
});

test("every name in the lists for browsers is declared", () => {
  assert.deepEqual([...Object.keys(listOf("browser")), ...Object.keys(listOf("platform"))].filter((name) => !browser.has(name)), []);
});

test("no name is in two lists that could both be used", () => {
  const all = ["node", "cloudflare", "platform"].flatMap((name) => Object.keys(listOf(name)));
  assert.deepEqual(all.filter((name, index) => all.indexOf(name) !== index), []);
});
