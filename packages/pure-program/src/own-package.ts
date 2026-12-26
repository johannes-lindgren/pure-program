/** Writes the effect files that a package of the repository names in its `exports`. */
import ts from "@pure-program/typescript";
import { readConfig, runGenerator, type OwnTask } from "@pure-program/checker";
import { cacheFor } from "./cache.js";
import { VERSION } from "./version.js";
import { isRecord, readPackage, type Print } from "./workspace.js";

const declaredEffects = (folder: string): OwnTask["files"] => {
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

interface Task {
  /** The folder of the package. */
  folder: string;
  /** Whether the official TypeScript answers. */
  usesOfficial: boolean;
}

/** Without `print`, what it says goes to the terminal. */
export const generateOwn = ({ folder: given, usesOfficial }: Task, print?: Print): void => {
  const folder = given.replaceAll("\\", "/");
  if (!readPackage(folder)) throw new Error(`There is no package.json in ${folder}`);
  const files = declaredEffects(folder);
  if (files.length === 0) throw new Error(`The exports in the package.json of ${folder} have no "effects", such as { ".": { "effects": "./dist/index.effects.json", "default": "./dist/index.js" } }`);
  const configFile = ts.findConfigFile(folder, ts.sys.fileExists);
  if (!configFile) throw new Error(`There is no tsconfig.json in ${folder}`);
  const config = readConfig(folder);
  if ("error" in config) throw new Error(config.error);
  runGenerator({ own: { package: folder, configFile, files } }, { folder, config, cache: cacheFor(folder, config), version: VERSION, usesOfficial }, print);
};
