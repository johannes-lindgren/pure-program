/** Where the effects of libraries go that a command or a linter works out itself, and the results of checks. */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { cacheFolderFor, type Config, type Input } from "./run.js";

/** All packages of a release have the same version. */
const VERSION = (JSON.parse(readFileSync(join(import.meta.dirname, "../package.json"), "utf8")) as { version: string }).version;

/** What was found goes here, also if the config names a folder for the effects: that one can be under version control. */
export const resultsFolderFor = (folder: string): string => `${cacheFolderFor(folder)}/results`;

/** `folder` is where the command runs, or what the linter checks. */
export const cacheFor = (folder: string, config: Config | { error: string }): NonNullable<Input["cache"]> => {
  const chosen = "error" in config ? undefined : config.effectsFolder;
  return { folder: chosen?.replaceAll("\\", "/") ?? cacheFolderFor(folder), ownFolder: cacheFolderFor(folder), version: VERSION, isChosen: chosen !== undefined };
};
