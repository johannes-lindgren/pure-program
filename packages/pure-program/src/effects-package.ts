/** Reads and writes the package that has a file for each library, and an index with all of them. */
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { entryOf, isMade, loadConfig, parseLibraryEffects, writeLines, type MadeEffects } from "@pure-program/analysis";
import ts from "typescript";
import { addDependencies, addToWorkspace, foldersOf, managerOf, readPackage, setImports, VERSION, type Print } from "./workspace.js";

const MARK = "// Made by `pure-program generate`";
const NAME = "@repo/effects";
/** Node.js and TypeScript both read this, so that the index needs no paths with an extension, on which they do not agree. */
const IMPORTS = { "#*": "./*.ts" };

/** The folder of the index among these files. */
export const findOut = (files: readonly string[]): string[] => files.filter((name) => /[\\/]index\.ts$/.test(name) && ts.sys.readFile(name)?.startsWith(MARK)).map((name) => dirname(name).replaceAll("\\", "/"));

const fileOf = (out: string, specifier: string): string => join(out, `${specifier}.ts`);

/** The import paths that have a file. */
export const describedIn = (out: string): string[] =>
  (existsSync(out) ? ts.sys.readDirectory(out, [".ts"], ["**/node_modules"], ["**/*"]) : [])
    .filter((name) => ts.sys.readFile(name)?.startsWith(MARK))
    .map((name) => relative(out, name).replaceAll("\\", "/").slice(0, -".ts".length))
    .filter((name) => name !== "index")
    .sort();

export const readFile = (out: string, specifier: string): MadeEffects | undefined => {
  const fileName = fileOf(out, specifier);
  if (!existsSync(fileName)) return undefined;
  let value: unknown;
  try {
    ({ value } = loadConfig(fileName));
  } catch (error) {
    throw new Error(`${fileName} cannot be read: ${(error as Error).message}`);
  }
  const library = parseLibraryEffects(value, fileName);
  if (!isMade(library)) throw new Error(`${fileName} was not made by this command, so it is left as it is`);
  return library;
};

export const writeFile = (out: string, specifier: string, library: MadeEffects): void => {
  const fileName = fileOf(out, specifier);
  const functions = Object.fromEntries(Object.entries(library.functions).map(([name, entry]) => [name, isPlainlyPure(entryOf(entry)) ? "pure" : entry]));
  const code = writeLines({ ...library, ...(isPlainlyPure(entryOf(library.import)) && { import: "pure" }), functions }, { keyOf, end: "," });
  mkdirSync(dirname(fileName), { recursive: true });
  writeFileSync(fileName, `${MARK}. An entry that you change needs \`reviewed\`, or it is written over.\nimport type { LibraryEffects } from "pure-program";\n\nexport default ${code} satisfies LibraryEffects;\n`);
};

const isPlainlyPure = (entry: object): boolean => Object.entries(entry).every(([key, value]) => value === undefined || (key === "effects" && (value as unknown[]).length === 0));

const isName = (key: string): boolean => /^[a-z_$][\w$]*$/i.test(key);
const keyOf = (key: string): string => (isName(key) && key !== "__proto__" ? key : JSON.stringify(key));

const writeIndex = (out: string): void => {
  const specifiers = describedIn(out);
  const names = new Set<string>();
  const imported = specifiers.map((specifier) => {
    const words = specifier.split(/[^a-z0-9]+/i).filter(Boolean);
    const start = words.map((word, index) => (index === 0 ? word : word[0]!.toUpperCase() + word.slice(1))).join("");
    let name = isName(start) && ts.identifierToKeywordKind(ts.factory.createIdentifier(start)) === undefined ? start : `_${start}`;
    while (names.has(name)) name += "_";
    names.add(name);
    return { specifier, name };
  });
  const lines = [
    `${MARK}, which writes over it. Your own changes go in pure-program.config.ts.`,
    `import type { Effects } from "pure-program";`,
    ...imported.map(({ specifier, name }) => `import ${name} from ${JSON.stringify(`#${specifier}`)};`),
    "",
    "export default {",
    ...imported.map(({ specifier, name }) => `  ${specifier === name ? name : `${keyOf(specifier)}: ${name}`},`),
    "} satisfies Effects;",
  ];
  writeFileSync(join(out, "index.ts"), `${lines.join("\n")}\n`);
};

/** Writes the index, and makes the folder a package of the repository. Says what is left to do. */
export const finish = ({ root, scope, out, config }: { root: string; scope: string; out: string; config?: string }, print: Print): void => {
  writeIndex(out);
  const manager = managerOf(root);
  const isNew = readPackage(out) === undefined;
  if (isNew) {
    writeJson(out, "package.json", { name: NAME, version: "0.0.0", private: true, type: "module", exports: "./index.ts", imports: IMPORTS });
    writeJson(out, "tsconfig.json", { compilerOptions: { module: "NodeNext", noEmit: true, strict: true, skipLibCheck: true, types: [] } });
  }
  setImports(out, IMPORTS);

  const { name = NAME } = readPackage(out) as { name?: string };
  // Files for one package stay a part of it.
  const isInWorkspace = scope === root && (foldersOf(root).includes(out) || addToWorkspace(root, relative(root, out).replaceAll("\\", "/")) !== "no workspace");
  const user = config === undefined ? scope : dirname(config);
  const path = relative(user, out).replaceAll("\\", "/");
  if (isInWorkspace && isNew) {
    const own = foldersOf(root).flatMap((folder) => Object.entries({ ...readPackage(folder)?.dependencies as object, ...readPackage(folder)?.devDependencies as object }));
    const [, version = `^${VERSION}`] = own.find(([name]) => name === "pure-program") ?? [];
    addDependencies(out, { "pure-program": version as string });
    addDependencies(user, { [name]: manager === "npm" || manager === "yarn 1" ? "*" : "workspace:*" });
    print(`Now run \`${manager.split(" ")[0]} install\`, so that your packages can import ${name}.`);
  }
  const isUsed = config !== undefined && findOut(loadConfig(config, true).files).includes(out);
  if (!isUsed) {
    print(`Then import them in ${relative(root, config ?? join(scope, "pure-program.config.ts")).replaceAll("\\", "/")}:

import effects from "${isInWorkspace ? name : `./${path}/index.js`}";
import { defineConfig } from "pure-program";

export default defineConfig({ effects });`);
  }
};

const writeJson = (folder: string, name: string, content: object): void => writeFileSync(join(folder, name), `${JSON.stringify(content, null, 2)}\n`);
