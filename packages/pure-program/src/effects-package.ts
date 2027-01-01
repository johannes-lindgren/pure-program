/** The package that has the effects of all libraries, in a folder for each. */
import { existsSync, mkdirSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { readForCommand } from "@pure-program/analysis/config";
import { VERSION } from "./version.js";
import { addDependencies, addToWorkspace, foldersOf, managerOf, readPackage, type Print } from "./workspace.js";

const NAME = "@repo/effects";
const SCHEMA = "library.schema.json";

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
    writeJson(out, "package.json", { name: NAME, version: "0.0.0", private: true, type: "module", exports: { "./*": "./*" } });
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
    print(`Now run \`${manager.split(" ")[0]} install\`, so that your packages can find ${name}.`);
  }
  const isUsed = config !== undefined && readForCommand(dirname(config)).effectFolders.some((folder) => existsSync(folder) && realpathSync(folder) === realpathSync(out));
  if (!isUsed) {
    const where = relative(root, config ?? join(scope, "pure-program.config.ts")).replaceAll("\\", "/");
    print(`Then name ${isInWorkspace ? "the package" : "the folder"} in ${where}:\n\nexport default defineConfig({ effects: { …, packages: "${isInWorkspace ? name : `./${path}`}" } });`);
  }
};

const writeJson = (folder: string, name: string, content: object): void => writeFileSync(join(folder, name), `${JSON.stringify(content, null, 2)}\n`);
