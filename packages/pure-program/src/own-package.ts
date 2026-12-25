/** Writes the effect files that a package of the repository names in its `exports`. */
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";
import { describeSource, madeWith, readSettings, targetOf, writeLines } from "@pure-program/analysis";
import ts from "@pure-program/typescript";
import { isRecord, readPackage, TIME_LIMIT, VERSION, type Print } from "./workspace.js";

interface Declared {
  /** Such as `"."` or `"./dates"`. */
  path: string;
  effects: string;
  /** The TypeScript file that it is about, if `exports` has that too. */
  source?: string;
}

const declaredEffects = (folder: string): Declared[] => {
  const { exports } = readPackage(folder) ?? {};
  if (!isRecord(exports)) return [];
  // Without paths, these are the conditions for the package itself.
  const paths = Object.keys(exports).some((key) => key.startsWith(".")) ? exports : { ".": exports };
  return Object.entries(paths).flatMap(([path, conditions]) => {
    const effects = find(conditions, "effects");
    const source = find(conditions, "source");
    return effects === undefined ? [] : [{ path, effects, ...(source !== undefined && { source }) }];
  });
};

/** Conditions can be inside each other. */
const find = (conditions: unknown, name: string): string | undefined => {
  if (!isRecord(conditions)) return undefined;
  const value = conditions[name];
  if (typeof value === "string") return value;
  for (const inner of Object.values(conditions)) {
    const found = find(inner, name);
    if (found !== undefined) return found;
  }
  return undefined;
};

export const generateOwn = (folder: string, print: Print): void => {
  if (!readPackage(folder)) throw new Error(`There is no package.json in ${folder}`);
  const declared = declaredEffects(folder);
  if (declared.length === 0) throw new Error(`The exports in the package.json of ${folder} have no "effects", such as { ".": { "effects": "./dist/index.effects.json", "default": "./dist/index.js" } }`);
  const configName = ts.findConfigFile(folder, ts.sys.fileExists);
  if (!configName) throw new Error(`There is no tsconfig.json in ${folder}`);
  const { config } = ts.readConfigFile(configName, ts.sys.readFile);
  const { options, fileNames } = ts.parseJsonConfigFileContent(config, ts.sys, dirname(configName));

  const sources = declared.map((entry) => sourceOf(folder, entry, options.rootDir));
  const settings = readSettings({}, folder);
  const { entryPoints, isComplete } = describeSource(sources, fileNames, options, settings, TIME_LIMIT);
  for (const [index, { effects }] of declared.entries()) {
    const fileName = resolve(folder, effects);
    mkdirSync(dirname(fileName), { recursive: true });
    writeFileSync(fileName, `${writeLines({ ...madeWith(VERSION, targetOf(settings)), ...entryPoints[index]! })}\n`);
    print(`Wrote ${effects}, from ${relative(folder, sources[index]!)}`);
  }
  if (!isComplete) print("This took too long, so the functions that were left are marked as unknown.");
};

/**
 * The source is easier to follow than what a bundler makes of it. For
 * `dist/dates/index.effects.json`, that is `src/dates/index.ts`.
 */
const sourceOf = (folder: string, { path, effects, source }: Declared, rootDir = join(folder, "src")): string => {
  const inOutput = effects.replace(/^\.\//, "").split("/").slice(1).join("/").replace(/(\.effects)?\.json$/, "");
  const candidates = source !== undefined ? [resolve(folder, source)] : [...new Set([rootDir, join(folder, "src")])].flatMap((root) => [".ts", ".tsx", ".mts"].map((extension) => join(root, inOutput + extension)));
  const found = candidates.find(ts.sys.fileExists);
  if (found) return found.replaceAll("\\", "/");
  throw new Error(
    `The source for "${path}" was not found. It is not ${candidates.map((name) => relative(folder, name)).join(" or ")}. Name it in the exports of package.json: "source": "./path/to/file.ts"`,
  );
};
