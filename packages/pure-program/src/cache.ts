/** Where the effects of libraries go that a command works out itself. */
import { cacheFolderFor, type Config, type Input } from "@pure-program/checker";
import { VERSION } from "./version.js";

/** What was found goes here, also if the config names a folder for the effects: that one can be under version control. */
export const resultsFolderFor = (folder: string): string => `${cacheFolderFor(folder)}/results`;

/** `folder` is where the command runs. */
export const cacheFor = (folder: string, config: Config | { error: string }): NonNullable<Input["cache"]> => {
  const chosen = "error" in config ? undefined : config.effectsFolder;
  return { folder: chosen?.replaceAll("\\", "/") ?? cacheFolderFor(folder), version: VERSION, isChosen: chosen !== undefined };
};
