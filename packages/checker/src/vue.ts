/** Gives TypeScript the scripts of `.vue` files, which it cannot read itself. */
import { existsSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { isVueFile, vueScriptFor } from "@pure-program/analysis";

const parentsOf = (folder: string): string[] => (dirname(folder) === folder ? [folder] : [folder, ...parentsOf(dirname(folder))]);

const vueFilesIn = (folder: string): string[] =>
  readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) return entry.name === "node_modules" || entry.name.startsWith(".") ? [] : vueFilesIn(path);
    return entry.isFile() && isVueFile(entry.name) ? [path] : [];
  });

/** The scripts that a project can import, by the name that TypeScript finds them by. */
export const vueScripts = (configFile: string): Record<string, string> => {
  const parents = parentsOf(dirname(configFile));
  if (!parents.some((folder) => existsSync(join(folder, "node_modules/vue")))) return {};
  // A project can import components from the others in its repository.
  const root = parents.find((folder) => [".git", "pnpm-workspace.yaml"].some((name) => existsSync(join(folder, name)))) ?? dirname(configFile);
  const files = vueFilesIn(root).map(vueScriptFor);
  return Object.fromEntries(files.filter(({ fileName }) => !existsSync(fileName)).map(({ fileName, text }) => [fileName, text]));
};
