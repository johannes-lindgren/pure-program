/** What `pure-program generate` would write for libraries, for a test that does not run the command. */
import { join } from "node:path";
import { describeLibrary, digestFiles, findLibrary, libraryOptions, madeWith, packageIdOf, targetOf, type MadeEffects, type Target } from "../src/index.js";

/** Leaves out what is not installed in the folder, or has no JavaScript. */
export const describedIn = (folder: string, specifiers: readonly string[], settings: Partial<Target> = {}): Record<string, MadeEffects> => {
  const target = targetOf(settings);
  const options = libraryOptions(target);
  return Object.fromEntries(
    specifiers.flatMap((specifier) => {
      const library = findLibrary(specifier, join(folder, "index.ts"), options);
      if (!library?.isExternalLibraryImport || !/\.[cm]?js$/.test(library.resolvedFileName)) return [];
      const { entryPoints, dependencies, files } = describeLibrary([library.resolvedFileName], 60_000, target);
      const { name = "", version = "" } = packageIdOf(library);
      return [[specifier, { package: name, version, ...madeWith("test", target), dependencies, files: digestFiles(library, files, options), ...entryPoints[0] } as MadeEffects]];
    }),
  );
};
