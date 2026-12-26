/** Which folders the checker needs. */
import { existsSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { rootOf } from "@pure-program/analysis/config";
import type { Access } from "./program.js";

const repositoryAround = (folder: string): string | undefined => {
  if (existsSync(join(folder, ".git"))) return folder;
  const parent = dirname(folder);
  return parent === folder ? undefined : repositoryAround(parent);
};

/** The folder of the project that a package is installed in. A package imports those that are installed around it. */
const projectOf = (folder: string): string => /^(.*?)[\\/]node_modules(?=[\\/]|$)/.exec(folder)?.[1] || folder;

/** A folder, or that of a file. */
const folderOf = (path: string): string => (statSync(path, { throwIfNoEntry: false })?.isDirectory() ? path : dirname(path));

/** The whole repositories around some folders and files, because code can import from all of it. The paths start at the first one. */
export const accessTo = (folder: string, paths: readonly string[], write: readonly string[]): Access => {
  const folders = [folder, ...paths.map((path) => folderOf(resolve(folder, path)))];
  const read = folders.flatMap((folder) => [projectOf(folder), rootOf(folder), repositoryAround(folder) ?? folder]);
  return { read: [...new Set(read)], write };
};
