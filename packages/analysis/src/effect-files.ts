/**
 * Finds what an import leads to in `effects` of the config.
 *
 * What a person wrote there goes before what `pure-program generate` made, and only
 * the latter has to fit what is installed. A package of the repository that has a
 * build step names its own files in `exports`.
 */
import { realpathSync } from "node:fs";
import { dirname, relative } from "node:path";
import { isAction, type Effect } from "@pure-program/core";
import ts from "typescript";
import { complete, effectsOfEntry, FORMAT, isMade, parseLibraryEffects, type EntryPoint, type Libraries, type FunctionEffects, type ImportEffects, type LibraryEffects, type MadeEffects, type WrittenEffects } from "./effects.js";
import type { Target } from "./resolve.js";
import { findLibrary, installedAt, libraryOptions, packageIdOf, type Reference } from "./library-source.js";

/** The name of the package in an import such as `@scope/name/part`. */
export const packageNameOf = (specifier: string): string | undefined => /^(?:@[^/]+\/)?[^/.][^/]*/.exec(specifier)?.[0];

/** Whether a file belongs to the repository itself, and was not installed. */
export const isInRepo = (fileName: string, root: string): boolean => {
  const path = relative(realpathSync(root), fileName);
  return installedAt(fileName.replaceAll("\\", "/")) === undefined && !/^\.\.(?:[\\/]|$)|^[a-z]:/i.test(path);
};

const readJson = (fileName: string): unknown => {
  try {
    return JSON.parse(ts.sys.readFile(fileName) ?? "");
  } catch (error) {
    throw new Error(`${fileName} cannot be read: ${(error as Error).message}`);
  }
};

/** Why the way a declaration was made does not fit. Undefined if it does. */
const otherWay = ({ format, productionOnly, platform }: LibraryEffects, wanted: Target): string | undefined => {
  if (format !== FORMAT) return "was described by another version of pure-program";
  if (productionOnly !== wanted.productionOnly) return `was described with \`productionOnly: ${String(productionOnly)}\``;
  if (platform !== wanted.platform) return `was described with \`platform: "${platform}"\``;
  return undefined;
};

/** Why a declaration that was made does not fit what is installed. Undefined if it does. */
export const staleness = (made: MadeEffects, library: ts.ResolvedModuleFull, options: ts.CompilerOptions, target: Target): string | undefined => {
  const other = otherWay(made, target);
  if (other) return other;
  const { name, version = "" } = packageIdOf(library);
  if (name !== made.package || version !== made.version) return `was described for \`${made.package}\` ${made.version} instead of ${version}`;
  for (const [path, version] of Object.entries(made.dependencies)) {
    let found: ts.ResolvedModuleFull | undefined = library;
    for (const specifier of path.split(" > ")) found = found && findLibrary(specifier, found.resolvedFileName, options);
    const installed = (found && packageIdOf(found).version) ?? "";
    if (!found || installed !== version) return `was described with \`${path}\` ${version} instead of ${installed || "none"}`;
  }
  return undefined;
};

/** What a declaration that was made has for an import. */
type Found =
  | { kind: "described"; library: EntryPoint }
  /** The text goes after "which". */
  | { kind: "problem"; problem: string; isUnbuilt?: boolean; isBroken?: boolean };

/** An entry that a person wrote. One for another version makes the function unknown. */
export interface Written<Entry> {
  entry: Entry;
  /** The version that is installed, if the entry is for another one. */
  installed?: string;
  /** What it does not say, if that is not known either. */
  missing?: readonly string[];
  /** The import path for which `pure-program generate` can find that. */
  toGenerate?: string | undefined;
}

export interface EffectFiles {
  /** What people wrote about a function that is imported, by one of these names, with what counts most first. */
  writtenFor(reference: Reference, names: readonly string[]): readonly Written<WrittenEffects>[];
  /**
   * The same by where a function is declared: in a file of the project, or in a
   * package. For another import path than that of the package itself, `isIn` has
   * to tell whether the function comes from there.
   */
  writtenAt(place: { fileName?: string; packageName?: string }, names: readonly string[], fromFile: string, isIn: (specifier: string) => boolean): readonly Written<WrittenEffects>[];
  /** What a person wrote about an import, which leads to this file if it is one of the project. */
  writtenForImport(specifier: string, fromFile: string, fileName?: string): Written<ImportEffects> | undefined;
  /** What was made for a function that is imported. */
  find(reference: Reference): FunctionEffects | undefined;
  /** What was made for an import. */
  findImport(specifier: string, fromFile: string): readonly Effect[] | undefined;
  /** The hidden functions with an effect in what an import creates. */
  hiddenIn(specifier: string, fromFile: string): readonly string[];
  /** What was made for all import paths of a package, for `methodOf` in the context. */
  entryPointsOf(packageName: string, fromFile: string): { specifier: string; library: EntryPoint }[];
  /** Why it is not known what is behind an import, in words that go after "which". */
  problemOf(specifier: string, fromFile: string, path?: readonly string[]): string | undefined;
  /** Whether the effect file of a package is needed but cannot be used: its build did not create it, or it has a mistake. */
  isUnusable(specifier: string, fromFile: string): boolean;
}

/** Whether a path fits a key, where `*` stands for any text. */
export const fits = (key: string, specifier: string): boolean => {
  const parts = key.split("*").map((part) => part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
  return new RegExp(`^${parts.join(".*")}$`, "s").test(specifier);
};

const withoutNode = (specifier: string): string => specifier.replace(/^node:/, "");

/** The declarations in the settings, with the ones that count most first. */
const createDeclarations = (layers: readonly Libraries[]) => {
  const all = layers.toReversed().map((layer) => {
    const keys = Object.keys(layer);
    return { layer, byName: new Map(keys.map((key) => [withoutNode(key), key])), patterns: keys.filter((key) => key.includes("*")).reverse(), paths: keys.filter((key) => !key.includes("*")) };
  });
  const listed = new Map<string, readonly LibraryEffects[]>();
  const find = (keysIn: (layer: (typeof all)[number]) => readonly string[]): LibraryEffects[] => {
    const found: LibraryEffects[] = [];
    for (const layer of all) {
      for (const key of keysIn(layer)) {
        const library = layer.layer[key]!;
        if (library === false) return found;
        found.push(library);
      }
    }
    return found;
  };
  return {
    isEmpty: all.every(({ byName }) => byName.size === 0),
    /** Those for an import path. */
    for: (specifier: string): readonly LibraryEffects[] => {
      const known = listed.get(specifier);
      if (known) return known;
      const name = withoutNode(specifier);
      const found = find(({ byName, patterns }) => [...(byName.has(name) && !name.includes("*") ? [byName.get(name)!] : []), ...patterns.filter((key) => fits(key, specifier))]);
      listed.set(specifier, found);
      return found;
    },
    /** Those for a file of the project. */
    forFile: (fileName: string): readonly LibraryEffects[] => find(({ layer }) => (Object.hasOwn(layer, fileName) ? [fileName] : [])),
    /** The other import paths of a package that have one. */
    pathsOf: (packageName: string): string[] => [...new Set(all.flatMap(({ paths }) => paths.filter((key) => key.startsWith(`${packageName}/`))))],
  };
};

const UNKNOWN: FunctionEffects & ImportEffects = { effects: ["unknown"] };

/** With `isAnalyzed`, the code of packages without a declaration is analyzed, so that those are no problem. */
export const createEffectFiles = (main: ts.CompilerOptions, root: string, layers: readonly Libraries[], isAnalyzed: boolean, target: Target): EffectFiles => {
  const options = libraryOptions(target, main);
  const withEffects: ts.CompilerOptions = { ...options, resolveJsonModule: true, customConditions: [...options.customConditions!, "effects"] };
  const declarations = createDeclarations(layers);
  const found = new Map<string, Found | undefined>();

  /** The entry if a person wrote it, and for this version. */
  const writtenIn = <T extends WrittenEffects | ImportEffects>(library: LibraryEffects, entry: T | undefined, specifier: string, fromFile: string): Written<T | typeof UNKNOWN> | undefined => {
    if (entry === undefined) return undefined;
    const reviewed = entry.reviewed || (isMade(library) ? undefined : (library.version ?? "*"));
    if (reviewed === undefined) return undefined;
    const isAnyVersion = reviewed === "*";
    const found = isAnyVersion ? undefined : findLibrary(specifier, fromFile, options);
    const installed = (found && packageIdOf(found).version) ?? "none";
    return isAnyVersion || reviewed === installed ? { entry } : { entry: UNKNOWN, installed };
  };

  /** What people wrote about a function, with what counts most first. The next one tells what that leaves out. */
  const writtenFunction = (libraries: readonly LibraryEffects[], names: readonly string[], specifier: string, fromFile: string): readonly Written<WrittenEffects>[] =>
    libraries.flatMap((library) => {
      const functions = library.functions ?? {};
      for (const name of [...names, "*"]) {
        const written = Object.hasOwn(functions, name) ? writtenIn(library, functions[name], specifier, fromFile) : undefined;
        if (written) return [written];
      }
      return [];
    });

  const find = (specifier: string, fromFile: string): Found | undefined => {
    const packageName = packageNameOf(specifier);
    if (packageName === undefined) return undefined;
    const library = findLibrary(specifier, fromFile, options);
    // It can be code of the project, such as a path alias.
    if (library && !library.isExternalLibraryImport) return undefined;
    if (library && isInRepo(library.resolvedFileName, root)) return findInExports(specifier, fromFile, library);

    const made = declarations.for(specifier).find(isMade);
    if (!made) return { kind: "problem", problem: `is not in \`effects\` of the config: run \`pure-program generate ${specifier}\`` };
    // Without the JavaScript, there is no telling which version this is.
    const stale = library ? staleness(made, library, options, target) : "is in `effects` of the config, but its JavaScript cannot be found";
    return stale ? { kind: "problem", problem: `${stale}: run \`pure-program generate ${specifier}\`` } : { kind: "described", library: made };
  };

  const findInExports = (specifier: string, fromFile: string, library: ts.ResolvedModuleFull): Found | undefined => {
    const file = findLibrary(specifier, fromFile, withEffects)?.resolvedFileName;
    if (file?.endsWith(".json") && file !== library.resolvedFileName) {
      const made = parseLibraryEffects({ package: "", version: "", dependencies: {}, ...(readJson(file) as object) }, file);
      const other = otherWay(made, target);
      return other ? { kind: "problem", problem: `${other}: build \`${packageNameOf(specifier)}\` again`, isUnbuilt: true } : { kind: "described", library: made };
    }
    // Without the file, TypeScript goes on to the next condition.
    const packageFile = ts.findConfigFile(dirname(library.resolvedFileName), ts.sys.fileExists, "package.json");
    const isDeclared = packageFile !== undefined && /"effects"\s*:/.test(JSON.stringify((readJson(packageFile) as { exports?: unknown }).exports) ?? "");
    return isDeclared && /\.[cm]?js$/.test(library.resolvedFileName) ? { kind: "problem", problem: `has no effect file yet: build \`${packageNameOf(specifier)}\` first`, isUnbuilt: true } : undefined;
  };

  /** A mistake in a file is reported where it is used, since an error that is thrown could be taken for one of TypeScript. */
  const findOrFail = (specifier: string, fromFile: string): Found | undefined => {
    try {
      return find(specifier, fromFile);
    } catch (error) {
      return { kind: "problem", problem: `has an effect file with a mistake: ${(error as Error).message}`, isBroken: true };
    }
  };

  const lookUp = (specifier: string, fromFile: string): Found | undefined => {
    const key = `${dirname(fromFile)}\n${specifier}`;
    if (!found.has(key)) found.set(key, findOrFail(specifier, fromFile));
    return found.get(key);
  };

  return {
    writtenFor: ({ specifier, fromFile }, names) => (declarations.isEmpty ? [] : writtenFunction(declarations.for(specifier), names, specifier, fromFile)),
    writtenAt: ({ fileName, packageName }, names, fromFile, isIn) => {
      if (declarations.isEmpty) return [];
      const own = fileName === undefined ? [] : writtenFunction(declarations.forFile(fileName), names, fileName, fromFile);
      if (own.length > 0 || packageName === undefined) return own;
      const direct = writtenFunction(declarations.for(packageName), names, packageName, fromFile);
      if (direct.length > 0) return direct;
      for (const path of declarations.pathsOf(packageName)) {
        const written = writtenFunction(declarations.for(path), names, path, fromFile);
        if (written.length > 0 && isIn(path)) return written;
      }
      return [];
    },
    writtenForImport: (specifier, fromFile, fileName) => {
      for (const library of [...declarations.for(specifier), ...(fileName === undefined ? [] : declarations.forFile(fileName))]) {
        const written = writtenIn(library, library.import, specifier, fromFile);
        if (written) return written;
      }
      return undefined;
    },
    find: ({ specifier, fromFile, path }) => {
      const found = lookUp(specifier, fromFile);
      return found?.kind === "described" ? entryIn(found.library, path) : undefined;
    },
    findImport: (specifier, fromFile) => {
      const found = lookUp(specifier, fromFile);
      return found?.kind === "described" ? effectsOfEntry(found.library.import ?? UNKNOWN) : undefined;
    },
    hiddenIn: (specifier, fromFile) => {
      const found = lookUp(specifier, fromFile);
      return found?.kind === "described" ? hiddenOf(found.library) : [];
    },
    entryPointsOf: (packageName, fromFile) =>
      // An internal package has a file for each entry point, and only the main one is looked at.
      [packageName, ...declarations.pathsOf(packageName)].flatMap((specifier) => {
        const found = lookUp(specifier, fromFile);
        return found?.kind === "described" ? [{ library: found.library, specifier }] : [];
      }),
    problemOf: (specifier, fromFile, path) => {
      const found = lookUp(specifier, fromFile);
      if (found?.kind === "problem" && isAnalyzed && !found.isUnbuilt && !found.isBroken) return undefined;
      if (found?.kind !== "described") return found?.problem;
      const { library } = found;
      const hidden = hiddenOf(library);
      if (path && hidden.length > 0 && !entryIn(library, path)) return `can run ${hidden.map((name) => `\`${name}\``).join(", ")} in \`${specifier}\`, which has an effect or is unknown`;
      const entry = path ? entryIn(library, path) : (library.import ?? UNKNOWN);
      if (!entry) return `is not among the functions of \`${specifier}\` in its effect file`;
      const effects = effectsOfEntry(entry);
      if (!path && effects.some((effect) => effect !== "unknown" && isAction(effect))) return `has side effects, according to the effect file of \`${specifier}\``;
      return effects.includes("unknown") ? `is marked as unknown in the effect file of \`${specifier}\`` : undefined;
    },
    isUnusable: (specifier, fromFile) => {
      const found = lookUp(specifier, fromFile);
      return found?.kind === "problem" && (found.isUnbuilt === true || found.isBroken === true);
    },
  };
};

const hiddenOf = ({ import: imported }: EntryPoint): readonly string[] => imported?.hidden ?? [];

/** The entry for a function among those that were made. */
export const entryIn = ({ functions = {}, commonJs }: EntryPoint, path: readonly string[]): FunctionEffects | undefined => {
  const names = [path.join(".") || "default", ...(commonJs && path[0] === "default" && path.length > 1 ? [path.slice(1).join(".")] : [])];
  const name = names.find((name) => Object.hasOwn(functions, name) && name !== "*");
  const entry = name === undefined ? undefined : functions[name];
  // One that a person changed can leave something out.
  return entry && (entry.reviewed === undefined ? (entry as FunctionEffects) : complete(entry, entry.generated).entry);
};
