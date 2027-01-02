/** Writes the effects of libraries from npm. */
import { readForCommand, rootOf } from "@pure-program/analysis/config";
import { runGenerator } from "@pure-program/checker";
import { findOut, finish, schemaFor, writeIndex } from "./effects-package.js";
import { VERSION } from "./version.js";
import { foldersOf, readPackage, type Print } from "./workspace.js";

interface Task {
  /** Where the command runs. */
  folder: string;
  /** Libraries, or import paths. */
  names: readonly string[];
  /** Whether to renew everything else that is out of date. */
  isAll: boolean;
  /** Where to write. */
  out?: string;
  /** Whether the official TypeScript answers. */
  usesOfficial: boolean;
}

/** Without `given`, what it says goes to the terminal. */
export const generateLibraries = ({ folder: start, names, isAll, out: givenOut, usesOfficial }: Task, given?: Print): void => {
  const print = given ?? console.log;
  const folder = start.replaceAll("\\", "/");
  const root = rootOf(folder);
  if (!readPackage(root)) throw new Error(`There is no package.json in ${root}`);
  const { fileName: config, files, target } = readForCommand(folder);
  const [found, ...others] = findOut(files);
  const out = (givenOut ?? (others.length === 0 ? found : undefined))?.replaceAll("\\", "/");
  if (out === undefined) throw new Error(`Say where the files go, such as --out ${foldersOf(root).length > 1 ? "packages/effects" : "effects"}`);

  // An app can have files of its own, for instance because it has other versions.
  const all = foldersOf(root).filter((folder) => folder !== out);
  const scope = all.filter((folder) => out.startsWith(`${folder}/`)).reduce((a, b) => (a.length > b.length ? a : b), root);
  const folders = all.filter((folder) => folder === scope || folder.startsWith(`${scope}/`));

  const task = { root, folders, names, isAll, out, schema: schemaFor(out) };
  const { hasEntries, hasChanged, failed } = runGenerator({ libraries: task }, { folder, target, version: VERSION, usesOfficial }, given);
  const isIndexNew = writeIndex(out);
  if (hasEntries) finish({ root, scope, out, ...(config?.replaceAll("\\", "/").startsWith(`${scope}/`) && { config }) }, print);
  // The others are ready to use.
  if (failed.length > 0) throw new Error(`There are no new effects for ${failed.join(", ")}`);
  if (hasEntries && !hasChanged && !isIndexNew) print("Every effect file is up to date.");
};
