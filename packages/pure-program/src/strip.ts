/** Writes ordinary TypeScript next to each `.pts` file. */
import { existsSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { relative, resolve } from "node:path";
import { STRIPPED, stripPts } from "@pure-program/analysis";
import ts from "@pure-program/typescript";
import type { Print } from "./workspace.js";

const isMade = (text: string): boolean => text.trimEnd().split("\n").at(-1)!.startsWith(STRIPPED);

/** Each path is a file, or a folder with files. */
export const strip = (folder: string, paths: readonly string[], print: Print): void => {
  const nameOf = (fileName: string): string => relative(folder, fileName).replaceAll("\\", "/");
  const files = paths.flatMap((path) => {
    const full = resolve(folder, path);
    if (!existsSync(full)) throw new Error(`${path} does not exist`);
    if (statSync(full).isDirectory()) return filesIn(full, ".pts").filter((name) => !name.endsWith(".d.pts"));
    if (!full.endsWith(".pts") || full.endsWith(".d.pts")) throw new Error(`${path} is not a .pts file`);
    return [full];
  });
  const results = [...new Set(files)].map((fileName) => {
    const target = fileName.replace(/\.pts$/, ".ts");
    const old = existsSync(target) ? readFileSync(target, "utf8") : undefined;
    if (old !== undefined && !isMade(old)) throw new Error(`${nameOf(target)} was not made by this command, so it is left as it is. Delete it if ${nameOf(fileName)} replaces it`);
    return { target, old, text: stripPts(readFileSync(fileName, "utf8").replace(/^\uFEFF/, ""), nameOf(fileName)) };
  });
  // Nothing is written if there is a mistake somewhere. What did not change is left, so that nothing runs again because of it.
  const changed = results.filter(({ old, text }) => old !== text);
  for (const { target, text } of changed) {
    writeFileSync(target, text);
    print(`Wrote ${nameOf(target)}`);
  }
  if (changed.length === 0) print(files.length === 0 ? "There are no .pts files here." : "Every file is up to date.");

  for (const full of paths.map((path) => resolve(folder, path)).filter((full) => statSync(full).isDirectory())) {
    for (const fileName of filesIn(full, ".ts")) {
      if (!existsSync(fileName.replace(/\.ts$/, ".pts")) && isMade(readFileSync(fileName, "utf8"))) print(`${nameOf(fileName)} was made from a .pts file that is gone, so you can delete it`);
    }
  }
};

const filesIn = (folder: string, extension: string): string[] => ts.sys.readDirectory(folder, [extension], ["**/node_modules", "**/.*"], ["**/*"]);
