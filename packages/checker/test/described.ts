/** What `pure-program generate` writes for libraries, for a test that does not run the whole command. */
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { findLibrary, libraryOptions, readEffectFolder, targetOf, type MadeEffects, type Target } from "@pure-program/analysis";
import { runGenerator } from "../src/index.js";

/** Leaves out what is not installed in the folder, or has no JavaScript. */
export const describedIn = (folder: string, specifiers: readonly string[], settings: Partial<Target> = {}): Record<string, MadeEffects> => {
  const target = targetOf(settings);
  const names = specifiers.filter((specifier) => {
    const library = findLibrary(specifier, join(folder, "index.ts"), libraryOptions(target));
    return library?.isExternalLibraryImport === true && /\.[cm]?js$/.test(library.resolvedFileName);
  });
  if (names.length === 0) return {};
  const out = realpathSync.native(mkdtempSync(join(tmpdir(), "described-")));
  try {
    const lines: string[] = [];
    const task = { root: folder, folders: [folder], names, isAll: false, out: out.replaceAll("\\", "/"), schema: "" };
    const { failed } = runGenerator({ libraries: task }, { folder, target, version: "test" }, (line) => lines.push(line));
    if (failed.length > 0) throw new Error(lines.join("\n"));
    return Object.fromEntries(Object.entries(readEffectFolder(out)).map(([specifier, { versions }]) => [specifier, versions[0] as MadeEffects]));
  } finally {
    rmSync(out, { recursive: true });
  }
};
