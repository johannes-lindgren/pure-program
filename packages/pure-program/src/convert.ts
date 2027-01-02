/** Writes effect files as `.d.pts` files, which are easier to read. */
import { existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { checkEffects, createNames, findConfig, isMade, loadConfig, readEffectFolder, rootOf, writeDpts, type PackageEffects, type LibraryEffects } from "@pure-program/analysis";
import { foldersOf, type Print } from "./workspace.js";

/** By its first line, a file from this command is told apart from one that a person wrote. */
const HEADER = "// Made by `pure-program convert`, for people to read. Nothing else reads this file.";

export const convert = (folder: string, path: string, out: string | undefined, print: Print): void => {
  const fileName = resolve(folder, path);
  if (!existsSync(fileName)) throw new Error(`${path} does not exist`);
  if (fileName.endsWith(".d.pts")) throw new Error(`${path} is only for people to read. Change the .json file that it was made from`);
  const isFolder = statSync(fileName).isDirectory();
  const target = out === undefined ? (isFolder ? join(fileName, "index.d.pts") : fileName.replace(/\.[^./\\]+$/, ".d.pts")) : resolve(folder, out);
  if (!target.endsWith(".d.pts")) throw new Error(`${path} can only be converted to a .d.pts file`);

  const effects = isFolder ? readFolder(fileName) : read(fileName);
  if (isMade(effects as LibraryEffects)) throw new Error(`${path} is about one import path, but does not say which one. Convert the folder that has all of them`);
  // Paths of the project start there.
  const root = dirname(findConfig(folder) ?? resolve(folder, "_"));
  checkEffects(effects, path, root);

  const text = `${HEADER}\n\n${writeDpts(effects, createNames(Object.keys(effects), [root, dirname(fileName), ...foldersOf(rootOf(root))]))}`;
  const shown = relative(folder, target).replaceAll("\\", "/");
  if (existsSync(target) && !readFileSync(target, "utf8").startsWith(HEADER)) throw new Error(`${shown} exists already, and this command did not write it. Delete it first, or choose another file with --out`);
  writeFileSync(target, text);
  print(`Wrote ${shown}`);
};

const readFolder = (folder: string): PackageEffects => {
  const libraries = Object.entries(readEffectFolder(folder)).sort(([a], [b]) => (a < b ? -1 : 1));
  if (libraries.length === 0) throw new Error(`There are no effect files in ${folder}`);
  return Object.fromEntries(
    libraries.map(([path, { read }]) => {
      if ("mistake" in read) throw new Error(read.mistake);
      const [first, ...others] = read.versions;
      return [path, others.length === 0 ? first : read.versions];
    }),
  ) as PackageEffects;
};

const read = (fileName: string): PackageEffects => {
  const text = readFileSync(fileName, "utf8").replace(/^\uFEFF/, "");
  const value = fileName.endsWith(".json") ? (JSON.parse(text) as unknown) : loadConfig(fileName).value;
  if (typeof value !== "object" || value === null) throw new Error(`${fileName} must have a default export with the effects by import path`);
  const { $schema: _, ...effects } = value as Record<string, unknown>;
  return effects as PackageEffects;
};
