/** Reads and writes the package that has the effects of all libraries, in one JSON file. */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { isMade, parseLibraryEffects, readForCommand, writeLines, type LibraryEffects, type MadeEffects } from "@pure-program/analysis";
import { addDependencies, addToWorkspace, foldersOf, isRecord, managerOf, readPackage, VERSION, type Print } from "./workspace.js";

const NAME = "@repo/effects";
export const INDEX = "index.json";
const TYPES = "index.d.ts";
const SCHEMA = "effects.schema.json";

type Fields = Readonly<Record<string, unknown>>;

/** The folder of the index among these files. */
export const findOut = (files: readonly string[]): string[] =>
  files.filter((name) => /[\\/]index\.json$/.test(name) && existsSync(name) && /"checker"\s*:/.test(readFileSync(name, "utf8"))).map((name) => dirname(name).replaceAll("\\", "/"));

/** What the index has for each import path, which can also be something that a person wrote. */
export const readIndex = (out: string): Fields => {
  const fileName = join(out, INDEX);
  if (!existsSync(fileName)) return {};
  let content: unknown;
  try {
    content = JSON.parse(readFileSync(fileName, "utf8").replace(/^\uFEFF/, ""));
  } catch (error) {
    throw new Error(`${fileName} cannot be read: ${(error as Error).message}`);
  }
  if (!isRecord(content)) throw new Error(`${fileName} must have an object with the effects by import path`);
  return content;
};

const itemsOf = (entry: unknown): readonly unknown[] => (Array.isArray(entry) ? entry : [entry]);

/** The import paths that this command wrote an entry for. */
export const describedIn = (index: Fields): string[] => Object.keys(index).filter((specifier) => itemsOf(index[specifier]).some((item) => isRecord(item) && item.checker !== undefined)).sort();

/** The entries for an import path, one for each version. */
export const entriesFor = (index: Fields, specifier: string, out: string): MadeEffects[] => {
  if (!Object.hasOwn(index, specifier)) return [];
  const where = `${join(out, INDEX)}["${specifier}"]`;
  return itemsOf(index[specifier]).map((item) => {
    const library = item === false ? {} : parseLibraryEffects(item, where);
    if (!isMade(library)) throw new Error(`${where} was not made by this command, so it is left as it is`);
    return library;
  });
};

/** The path from a folder to the JSON Schema in the package `pure-program`, by which an editor explains and checks a file. */
export const schemaFor = (folder: string): string => {
  let up = ".";
  for (let current = folder; ; current = dirname(current), up = up === "." ? ".." : `${up}/..`) {
    const path = `node_modules/pure-program/${SCHEMA}`;
    if (existsSync(join(current, path))) return `${up}/${path}`;
    // The package gets it when it is installed.
    if (dirname(current) === current) return `./${path}`;
  }
};

/** Writes the index, with the types that go with it. Returns whether something changed. */
export const writeIndex = (out: string, { $schema = schemaFor(out), ...index }: Fields, changes: ReadonlyMap<string, readonly LibraryEffects[]>): boolean => {
  const changed = [...changes].flatMap(([specifier, versions]) => (versions.length === 0 ? [] : [[specifier, versions.length === 1 ? versions[0] : versions] as const]));
  const all = Object.entries({ ...index, ...Object.fromEntries(changed) }).sort(([a], [b]) => (a < b ? -1 : 1));
  mkdirSync(out, { recursive: true });
  const isNew = writeText(join(out, INDEX), `${writeLines({ $schema, ...Object.fromEntries(all) })}\n`);
  return writeText(join(out, TYPES), typesFor(all)) || isNew;
};

const writeText = (fileName: string, text: string): boolean => {
  if (existsSync(fileName) && readFileSync(fileName, "utf8").replaceAll("\r\n", "\n") === text) return false;
  writeFileSync(fileName, text);
  return true;
};

/** From JSON alone, TypeScript only knows that `"primitive"` is some text. */
const typesFor = (all: readonly (readonly [string, unknown])[]): string => {
  const typeOf = (specifier: string, entry: unknown): string => (entry === false ? "false" : specifier === "globals" ? "GlobalEffects" : Array.isArray(entry) ? "readonly LibraryEffects[]" : "LibraryEffects");
  const names = all.some(([specifier]) => specifier === "globals") ? "GlobalEffects, LibraryEffects" : "LibraryEffects";
  const fields = all.map(([specifier, entry]) => `  readonly ${JSON.stringify(specifier)}: ${typeOf(specifier, entry)};\n`);
  return `// Made by \`pure-program generate\`: the types of ${INDEX}.\nimport type { ${names} } from "pure-program";\n\ndeclare const effects: {\n${fields.join("")}};\nexport default effects;\n`;
};

/** Makes the folder a package of the repository. Says what is left to do. */
export const finish = ({ root, scope, out, config }: { root: string; scope: string; out: string; config?: string }, print: Print): void => {
  const manager = managerOf(root);
  const isNew = readPackage(out) === undefined;
  if (isNew) {
    writeJson(out, "package.json", { name: NAME, version: "0.0.0", private: true, type: "module", exports: { types: `./${TYPES}`, default: `./${INDEX}` } });
  }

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
  const isUsed = config !== undefined && findOut(readForCommand(dirname(config)).files).includes(out);
  if (!isUsed) {
    const where = relative(root, config ?? join(scope, "pure-program.config.ts")).replaceAll("\\", "/");
    print(
      isInWorkspace
        ? `Then import them in ${where}:\n\nimport effects from "${name}";\nimport { defineConfig } from "pure-program";\n\nexport default defineConfig({ effects });`
        : `Then name the file in ${where}:\n\nimport { defineConfig } from "pure-program";\n\nexport default defineConfig({ effects: "./${path}/${INDEX}" });`,
    );
  }
};

const writeJson = (folder: string, name: string, content: object): void => writeFileSync(join(folder, name), `${JSON.stringify(content, null, 2)}\n`);
