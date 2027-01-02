/** The package that has the effects of all libraries, in a folder for each, and a module that names the files. */
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { findEffectFiles } from "@pure-program/analysis";
import { readForCommand } from "@pure-program/analysis/config";
import { VERSION } from "./version.js";
import { addDependencies, addToWorkspace, foldersOf, managerOf, readPackage, type Print } from "./workspace.js";

const NAME = "@repo/effects";
const INDEX = "index.js";
const TYPES = "index.d.ts";
const SCHEMA = "library.schema.json";
const HEADER = "/* eslint-disable */\n// Made by `pure-program generate`, which replaces it.\n";

const TYPES_TEXT = `${HEADER}import type { EffectsByVersion } from "pure-program";

declare const effects: { readonly [path: string]: EffectsByVersion };
export default effects;
`;

const readText = (path: string): string | undefined => (existsSync(path) ? readFileSync(path, "utf8").replaceAll("\r\n", "\n") : undefined);

/** The folders of the effects packages among the files that a config is made of. */
export const findOut = (files: readonly string[]): string[] =>
  files.filter((name) => /[\\/]index\.js$/.test(name) && readText(name)?.startsWith(HEADER)).map((name) => dirname(name).replaceAll("\\", "/"));

/** A file is called `2.1.1-85cac341.json`. A person can have given one another name. */
const versionIn = (file: string): string => file.slice(file.lastIndexOf("/") + 1).replace(/(?:-[0-9a-f]{8})?\.json$/, "");

/** Writes the module that names all effect files, by library and version. Returns whether it changed. */
export const writeIndex = (out: string): boolean => {
  if (!existsSync(out)) return false;
  const libraries = Object.entries(findEffectFiles(out)).sort(([a], [b]) => (a < b ? -1 : 1));
  const lines = libraries.flatMap(([specifier, files]) => {
    const places = [...new Set(files.map(versionIn))].map((version) => {
      const all = files.filter((file) => versionIn(file) === version).map((file) => `{ kind: "file", url: new URL(${JSON.stringify(`./${encodeURI(file).replace(/[?#]/g, encodeURIComponent)}`)}, import.meta.url) }`);
      return `    ${JSON.stringify(version)}: ${all.length === 1 ? all[0] : `[${all.join(", ")}]`},`;
    });
    return [`  ${JSON.stringify(specifier)}: {`, ...places, "  },"];
  });
  const text = `${HEADER}export default {\n${lines.map((line) => `${line}\n`).join("")}};\n`;
  return [[INDEX, text], [TYPES, TYPES_TEXT]].map(([name, text]) => {
    const path = join(out, name!);
    const old = readText(path);
    if (old === text) return false;
    if (old !== undefined && !old.startsWith(HEADER)) throw new Error(`${path} exists already, and this command did not write it. Delete it first, or choose another folder with --out`);
    writeFileSync(path, text!);
    return true;
  }).includes(true);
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

/** Makes the folder a package of the repository. Says what is left to do. */
export const finish = ({ root, scope, out, config }: { root: string; scope: string; out: string; config?: string }, print: Print): void => {
  const manager = managerOf(root);
  const isNew = readPackage(out) === undefined;
  if (isNew) {
    writeJson(out, "package.json", { name: NAME, version: "0.0.0", private: true, type: "module", exports: `./${INDEX}` });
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
    print(`Then import them in ${where}:\n\nimport effects from "${isInWorkspace ? name : `./${path}/${INDEX}`}";\n\nexport default defineConfig({ effects: { …, packages: effects } });`);
  }
};

const writeJson = (folder: string, name: string, content: object): void => writeFileSync(join(folder, name), `${JSON.stringify(content, null, 2)}\n`);
