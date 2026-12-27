/**
 * Writes `src/generated.rs`: the kinds and flags of the installed TypeScript 7, and
 * where the parts of a node are in the syntax tree that it sends.
 *
 *     node crates/typescript/generate.mjs
 *
 * Run it again for another version of TypeScript.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { pathToFileURL } from "node:url";

const require = createRequire(new URL("../../packages/typescript/package.json", import.meta.url));
const root = dirname(require.resolve("typescript7/package.json"));
const load = (path) => import(pathToFileURL(join(root, path)));

const ast = await load("dist/ast/index.js");
const { childProperties } = await load("dist/api/node/protocol.generated.js");
const { PROTOCOL_VERSION } = await load("dist/api/node/protocol.js");
const { version } = JSON.parse(readFileSync(join(root, "package.json"), "utf8"));

const snake = (name) => name.replace(/([a-z\d])([A-Z])/g, "$1_$2").replace(/([A-Z])([A-Z][a-z])/g, "$1_$2").toLowerCase();
const capital = (name) => name[0].toUpperCase() + name.slice(1);

const { SyntaxKind } = ast;
const kinds = Object.entries(SyntaxKind).filter(([, value]) => typeof value === "number");
const names = [];
const aliases = [];
for (const [name, value] of kinds) {
  if (names[value] === undefined) names[value] = name;
  else aliases.push([name, names[value]]);
}

/** Questions that only depend on the kind of a node. */
const SETS = {
  isExpression: ast.isExpression,
  isStatement: ast.isStatement,
  isToken: ast.isToken,
  isTypeNode: ast.isTypeNode,
  isFunctionLike: ast.isFunctionLike,
  isClassElement: ast.isClassElement,
  isTypeElement: ast.isTypeElement,
  isLiteralExpression: ast.isLiteralExpression,
  isAssertionExpression: ast.isAssertionExpression,
  isObjectLiteralElementLike: ast.isObjectLiteralElementLike,
  isTemplateLiteralToken: ast.isTemplateLiteralToken,
  canHaveModifiers: ast.canHaveModifiers,
  canHaveDecorators: ast.canHaveDecorators,
};
const setOf = (test) => names.flatMap((name, kind) => (test({ kind }) ? [name] : []));

const properties = [...new Set(Object.values(childProperties).flat())].sort();

const flags = async (name) => {
  const { [name]: all } = await load(`enums/${name[0].toLowerCase()}${name.slice(1)}.js`);
  const constants = Object.entries(all).filter(([, value]) => typeof value === "number");
  return `pub mod ${snake(name)} {\n${constants.map(([key, value]) => `    pub const ${snake(key).toUpperCase()}: u32 = ${value >>> 0};`).join("\n")}\n}\n`;
};

const lines = [
  "// Made by generate.mjs. Do not edit.",
  "",
  `/// The version of TypeScript that this is about.`,
  `pub const VERSION: &str = ${JSON.stringify(version)};`,
  `pub const PROTOCOL_VERSION: u8 = ${PROTOCOL_VERSION};`,
  "",
  "#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]",
  "#[repr(u16)]",
  "pub enum SyntaxKind {",
  ...names.map((name) => `    ${name},`),
  "}",
  "",
  "#[allow(non_upper_case_globals)]",
  "impl SyntaxKind {",
  ...aliases.map(([name, same]) => `    pub const ${name}: SyntaxKind = SyntaxKind::${same};`),
  "",
  `    pub(crate) const ALL: [SyntaxKind; ${names.length}] = [`,
  ...names.map((name) => `        SyntaxKind::${name},`),
  "    ];",
  "",
  ...Object.entries(SETS).flatMap(([name, test]) => [`    pub fn ${snake(name)}(self) -> bool {`, `        matches!(self, ${setOf(test).map((kind) => `SyntaxKind::${kind}`).join(" | ")})`, "    }", ""]),
  "    /// The parts that a node can have, in the order in which they are sent.",
  "    pub(crate) const fn parts(self) -> &'static [Part] {",
  "        match self {",
  ...Object.entries(childProperties).map(([kind, parts]) => `            SyntaxKind::${names[kind]} => &[${parts.map((part) => `Part::${capital(part)}`).join(", ")}],`),
  "            _ => &[],",
  "        }",
  "    }",
  "}",
  "",
  "/// The name of a part of a node.",
  "#[derive(Clone, Copy, Debug, PartialEq, Eq)]",
  "pub enum Part {",
  ...properties.map((name) => `    ${capital(name)},`),
  "}",
  "",
];
for (const name of ["ElementFlags", "ModifierFlags", "NodeFlags", "ObjectFlags", "SymbolFlags", "TypeFlags"]) lines.push(await flags(name));
writeFileSync(new URL("src/generated.rs", import.meta.url), lines.join("\n"));
