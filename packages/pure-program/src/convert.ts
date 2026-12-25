/** Converts between `.d.pts` files and the same content in JSON. */
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { checkEffects, createNames, findConfig, isMade, loadConfig, readDpts, rootOf, writeDpts, writeLines, type Effects, type LibraryEffects } from "@pure-program/analysis";
import { schemaFor } from "./effects-package.js";
import { foldersOf, type Print } from "./workspace.js";

/** Writes a `.d.pts` file as JSON, and anything else as a `.d.pts` file. */
export const convert = (folder: string, path: string, out: string | undefined, print: Print): void => {
  const fileName = resolve(folder, path);
  if (!existsSync(fileName)) throw new Error(`${path} does not exist`);
  const isDpts = fileName.endsWith(".d.pts");
  const target = out === undefined ? fileName.replace(isDpts ? /\.d\.pts$/ : /\.[^./\\]+$/, isDpts ? ".json" : ".d.pts") : resolve(folder, out);
  if (!isDpts && !target.endsWith(".d.pts")) throw new Error(`${path} can only be converted to a .d.pts file`);
  if (isDpts && !target.endsWith(".json")) throw new Error(`${path} can only be converted to a .json file`);

  const effects = read(fileName);
  if (isMade(effects as LibraryEffects)) throw new Error(`${path} is about one import path, but does not say which one. Convert the file that has all of them, such as index.json`);
  // Paths of the project start there.
  const root = dirname(findConfig(folder) ?? resolve(folder, "_"));
  checkEffects(effects, path, root);

  const text = isDpts ? `${writeLines({ $schema: schemaFor(dirname(target)), ...effects })}\n` : writeDpts(effects, createNames(Object.keys(effects), [root, dirname(fileName), ...foldersOf(rootOf(root))]));
  const shown = relative(folder, target).replaceAll("\\", "/");
  if (existsSync(target) && readFileSync(target, "utf8") !== text) throw new Error(`${shown} exists already, with other content. Delete it first, or choose another file with --out`);
  writeFileSync(target, text);
  print(`Wrote ${shown}`);
};

const read = (fileName: string): Effects => {
  const text = readFileSync(fileName, "utf8").replace(/^\uFEFF/, "");
  if (fileName.endsWith(".d.pts")) return readDpts(text, fileName);
  const value = fileName.endsWith(".json") ? (JSON.parse(text) as unknown) : loadConfig(fileName).value;
  if (typeof value !== "object" || value === null) throw new Error(`${fileName} must have a default export with the effects by import path`);
  const { $schema: _, ...effects } = value as Record<string, unknown>;
  return effects as Effects;
};
