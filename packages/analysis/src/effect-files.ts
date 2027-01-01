/**
 * Finds what an import leads to in `effects` of the config.
 *
 * What a person wrote there goes before what `pure-program generate` made. The latter
 * has to fit the code that is installed, whatever its version is. A package of the
 * repository that has a build step names its own files in `exports`.
 */
import { realpathSync } from "node:fs";
import { dirname, relative } from "node:path";
import { isAction, type Effect } from "@pure-program/core";
import ts from "@pure-program/typescript";
import { digestOf, digestOfAll } from "./digest.js";
import { EffectsInFiles } from "./effect-folder.js";
import { complete, effectsOfEntry, FORMAT, hasVersions, isMade, parseLibraryEffects, type EntryPoint, type Libraries, type FunctionEffects, type ImportEffects, type LibraryEffects, type MadeEffects, type VersionedEffects, type WrittenEffects } from "./effects.js";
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
  if (platform?.join() !== wanted.platform.join()) return `was described for the platform ${platform?.join(" and ")}`;
  return undefined;
};

/** Goes from a library to a package that it uses, such as `"other > package"`. */
const follow = (library: ts.ResolvedModuleFull, path: string, options: ts.CompilerOptions): ts.ResolvedModuleFull | undefined =>
  path === "." ? library : path.split(" > ").reduce<ts.ResolvedModuleFull | undefined>((found, specifier) => found && findLibrary(specifier, found.resolvedFileName, options), library);

/** Why a declaration that was made does not fit what is installed. Undefined if it does. */
export const staleness = (made: MadeEffects, library: ts.ResolvedModuleFull, options: ts.CompilerOptions, target: Target): string | undefined => {
  const other = otherWay(made, target);
  if (other) return other;
  const change = changes(made, library, options);
  return change && `was described ${change}`;
};

/** Why a package of the repository has to be built again. Undefined if it does not. */
const outdated = (made: MadeEffects, effectFile: string, library: ts.ResolvedModuleFull, options: ts.CompilerOptions, target: Target): string | undefined => {
  const other = otherWay(made, target);
  if (other) return other;
  const { ".": own, ...files } = made.files;
  if (!own || digestOf(effectFile, own.names) !== own.digest) return "was made from other source files";
  const change = changedCode({ ...made, files }, library, options, "");
  return change && `was described ${change}`;
};

/**
 * What is different from when a declaration was made, in the code of the library and of
 * what it uses. Their versions do not matter, but tell people what changed.
 */
const changes = (made: MadeEffects, library: ts.ResolvedModuleFull, options: ts.CompilerOptions): string | undefined => {
  const { name } = packageIdOf(library);
  return name === made.package ? changedCode(made, library, options, name) : `for \`${made.package}\` instead of \`${name}\``;
};

const changedCode = (made: MadeEffects, library: ts.ResolvedModuleFull, options: ts.CompilerOptions, own: string): string | undefined => {
  const versionAt = (path: string): string | undefined => {
    const found = follow(library, path, options);
    return found && (packageIdOf(found).version ?? "");
  };
  for (const [path, version] of Object.entries(made.dependencies)) {
    // If none of its files were read, only its version can tell that something changed.
    if (Object.hasOwn(made.files, path)) continue;
    const installed = versionAt(path);
    if (installed !== version) return `with \`${path}\` ${version} instead of ${installed || "none"}`;
  }
  for (const [path, { digest, names }] of Object.entries(made.files)) {
    const found = follow(library, path, options);
    if (found && digestOf(found.resolvedFileName, names) === digest) continue;
    const [name, version = ""] = path === "." ? [own, made.version] : [path, made.dependencies[path]];
    const installed = versionAt(path);
    if (installed === undefined) return `with \`${name}\` ${version} instead of none`;
    return installed === version ? `with other files of \`${name}\` than those that are installed` : `with the code of \`${name}\` ${version}, which is not the same in ${installed || "none"}`;
  }
  return undefined;
};

/** The declaration for the code that is installed. If there is none, it is the one for that version, or the first. */
export const installedOf = (declared: VersionedEffects, specifier: string, fromFile: string, options: ts.CompilerOptions, target: Target): LibraryEffects => {
  if (!hasVersions(declared)) return declared;
  const library = findLibrary(specifier, fromFile, options);
  if (!library) return declared[0]!;
  const { version: installed } = packageIdOf(library);
  return declared.find((one) => isMade(one) && staleness(one, library, options, target) === undefined) ?? declared.find(({ version }) => version === installed) ?? declared[0]!;
};

/** What a declaration that was made has for an import. */
type Found =
  | { kind: "described"; library: EntryPoint }
  /** The text goes after "which". */
  | { kind: "problem"; problem: Problem; isUnbuilt?: boolean; isBroken?: boolean };

/** Why it is not known what a function or an import does. */
export interface Problem {
  /** What goes after "which". */
  text: string;
  /** Whether that says where the effect of a library happens. */
  isPlaced?: true;
  /** If nothing is known about anything from an import path, which one command can solve for all code that uses it. */
  missing?: Missing;
}

export interface Missing {
  /** The import path. */
  library: string;
  /** What is wrong and what to do, in whole sentences. */
  message: string;
}

/** `what` goes after "which", and `todo` is what solves it. */
const missing = (library: string, what: string, todo: string, message = `The effect file of \`${library}\` is out of date: it ${what}.`): Problem => ({
  text: `${what}: ${todo}`,
  missing: { library, message: `${message} ${todo[0]!.toUpperCase()}${todo.slice(1)}.` },
});

/** An entry that a person wrote. One for other code makes the function unknown. */
export interface Written<Entry> {
  entry: Entry;
  /** What it was reviewed for, compared with what is installed, if that is something else. */
  outdated?: string;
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
  /** Why it is not known what is behind an import. */
  problemOf(specifier: string, fromFile: string, about?: { path?: readonly string[]; effect?: Effect | undefined }): Problem | undefined;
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
  const listed = new Map<string, readonly VersionedEffects[]>();
  const find = (keysIn: (layer: (typeof all)[number]) => readonly string[]): (VersionedEffects | EffectsInFiles)[] => {
    const found: (VersionedEffects | EffectsInFiles)[] = [];
    for (const layer of all) {
      for (const key of keysIn(layer)) {
        const library = layer.layer[key]!;
        if (library === false) return found;
        found.push(library);
      }
    }
    return found;
  };
  /** For one that has a mistake, there is nothing. */
  const read = (found: readonly (VersionedEffects | EffectsInFiles)[]): VersionedEffects[] =>
    found.flatMap((one): VersionedEffects[] => (!(one instanceof EffectsInFiles) ? [one] : one.versions.length > 0 ? [one.versions] : []));
  const findFor = (specifier: string) => {
    const name = withoutNode(specifier);
    return find(({ byName, patterns }) => [...(byName.has(name) && !name.includes("*") ? [byName.get(name)!] : []), ...patterns.filter((key) => fits(key, specifier))]);
  };
  return {
    isEmpty: all.every(({ byName }) => byName.size === 0),
    /** Those for an import path. */
    for: (specifier: string): readonly VersionedEffects[] => {
      const known = listed.get(specifier);
      if (known) return known;
      const found = read(findFor(specifier));
      listed.set(specifier, found);
      return found;
    },
    /** What is wrong with the files of one of them. */
    mistakeFor: (specifier: string): string | undefined => {
      for (const one of findFor(specifier)) if (one instanceof EffectsInFiles && "mistake" in one.read) return one.read.mistake;
      return undefined;
    },
    /** Those for a file of the project. */
    forFile: (fileName: string): readonly VersionedEffects[] => read(find(({ layer }) => (Object.hasOwn(layer, fileName) ? [fileName] : []))),
    /** The other import paths of a package that have one. */
    pathsOf: (packageName: string): string[] => [...new Set(all.flatMap(({ paths }) => paths.filter((key) => key.startsWith(`${packageName}/`))))],
  };
};

const remember = <Key extends object, Answer>(known: WeakMap<Key, Map<string, Answer>>, key: Key, place: string, find: () => Answer): Answer => {
  const answers = known.get(key) ?? new Map<string, Answer>();
  known.set(key, answers);
  if (!answers.has(place)) answers.set(place, find());
  return answers.get(place)!;
};

const UNKNOWN: FunctionEffects & ImportEffects = { effects: ["unknown"] };

export const createEffectFiles = (main: ts.CompilerOptions, root: string, layers: readonly Libraries[], target: Target): EffectFiles => {
  const options = libraryOptions(target, main);
  const withEffects: ts.CompilerOptions = { ...options, resolveJsonModule: true, customConditions: [...options.customConditions!, "effects"] };
  const declarations = createDeclarations(layers);
  const found = new Map<string, Found | undefined>();
  // Finding out which one fits takes a look at each file that was read.
  const installed = new WeakMap<VersionedEffects, Map<string, LibraryEffects>>();
  const installedIn = (declared: readonly VersionedEffects[], specifier: string, fromFile: string): LibraryEffects[] =>
    declared.map((one) => (hasVersions(one) ? remember(installed, one, `${dirname(fromFile)}\n${specifier}`, () => installedOf(one, specifier, fromFile, options, target)) : one));
  const changed = new WeakMap<LibraryEffects, Map<string, string | undefined>>();
  const changesIn = (made: MadeEffects, library: ts.ResolvedModuleFull): string | undefined => remember(changed, made, library.resolvedFileName, () => changes(made, library, options));

  /** The entry if a person wrote it, and for this code. */
  const writtenIn = <T extends WrittenEffects | ImportEffects>(library: LibraryEffects, entry: T | undefined, specifier: string, fromFile: string): Written<T | typeof UNKNOWN> | undefined => {
    if (entry === undefined) return undefined;
    const reviewed = entry.reviewed || (isMade(library) ? undefined : (library.version ?? "*"));
    if (reviewed === undefined) return undefined;
    if (reviewed === "*") return { entry };
    const found = findLibrary(specifier, fromFile, options);
    const installed = (found && packageIdOf(found).version) || "none";
    const isVersion = typeof reviewed === "string";
    const isAboutThis = isVersion ? reviewed === installed || (isMade(library) && reviewed === library.version) : isMade(library) && digestOfAll(library) === reviewed.digest;
    if (!isAboutThis && isVersion) return { entry: UNKNOWN, outdated: `another version than ${installed}` };
    // Without the files that were read, there is only the version.
    const isSameCode = !isMade(library) || (found !== undefined && changesIn(library, found) === undefined);
    return isAboutThis && isSameCode ? { entry } : { entry: UNKNOWN, outdated: `other code than that of ${installed}, which is installed` };
  };

  /** What people wrote about a function, with what counts most first. The next one tells what that leaves out. */
  const writtenFunction = (libraries: readonly VersionedEffects[], names: readonly string[], specifier: string, fromFile: string): readonly Written<WrittenEffects>[] =>
    installedIn(libraries, specifier, fromFile).flatMap((library) => {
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

    const mistake = declarations.mistakeFor(specifier);
    if (mistake !== undefined) throw new Error(mistake);
    const made = installedIn(declarations.for(specifier), specifier, fromFile).find(isMade);
    const command = `run \`pure-program generate ${specifier}\``;
    if (!made) {
      const { version = "" } = library ? packageIdOf(library) : {};
      return { kind: "problem", problem: missing(specifier, "is not in `effects` of the config", command, `No effects are known for \`${specifier}\`${version && ` ${version}`}.`) };
    }
    // Without the JavaScript, there is no telling which version this is.
    if (!library) {
      const what = "is in `effects` of the config, but its JavaScript cannot be found";
      return { kind: "problem", problem: missing(specifier, what, command, `\`${specifier}\` ${what}.`) };
    }
    const stale = staleness(made, library, options, target);
    return stale ? { kind: "problem", problem: missing(specifier, stale, command) } : { kind: "described", library: made };
  };

  const findInExports = (specifier: string, fromFile: string, library: ts.ResolvedModuleFull): Found | undefined => {
    const file = findLibrary(specifier, fromFile, withEffects)?.resolvedFileName;
    if (file?.endsWith(".json") && file !== library.resolvedFileName) {
      const made = parseLibraryEffects({ package: "", version: "", dependencies: {}, files: {}, ...(readJson(file) as object) }, file);
      const what = outdated(made as MadeEffects, file, library, options, target);
      return what ? { kind: "problem", problem: missing(specifier, what, `build \`${packageNameOf(specifier)}\` again`), isUnbuilt: true } : { kind: "described", library: made };
    }
    // Without the file, TypeScript goes on to the next condition.
    const packageFile = ts.findConfigFile(dirname(library.resolvedFileName), ts.sys.fileExists, "package.json");
    const isDeclared = packageFile !== undefined && /"effects"\s*:/.test(JSON.stringify((readJson(packageFile) as { exports?: unknown }).exports) ?? "");
    return isDeclared && /\.[cm]?js$/.test(library.resolvedFileName) ? { kind: "problem", problem: missing(specifier, "has no effect file yet", `build \`${packageNameOf(specifier)}\` first`, `\`${specifier}\` has no effect file yet.`), isUnbuilt: true } : undefined;
  };

  /** A mistake in a file is reported where it is used, since an error that is thrown could be taken for one of TypeScript. */
  const findOrFail = (specifier: string, fromFile: string): Found | undefined => {
    try {
      return find(specifier, fromFile);
    } catch (error) {
      return { kind: "problem", problem: { text: `has an effect file with a mistake: ${(error as Error).message}` }, isBroken: true };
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
      for (const library of installedIn([...declarations.for(specifier), ...(fileName === undefined ? [] : declarations.forFile(fileName))], specifier, fromFile)) {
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
    problemOf: (specifier, fromFile, { path, effect } = {}) => {
      const found = lookUp(specifier, fromFile);
      if (found?.kind !== "described") return found?.problem;
      const { library } = found;
      const hidden = hiddenOf(library);
      if (path && hidden.length > 0 && !entryIn(library, path)) return { text: `can run ${hidden.map((name) => `\`${name}\``).join(", ")} in \`${specifier}\`, which has an effect or is unknown` };
      const entry = path ? entryIn(library, path) : (library.import ?? UNKNOWN);
      if (!entry) return { text: `is not among the functions of \`${specifier}\` in its effect file` };
      const effects = effectsOfEntry(entry);
      // A change of a variable outside is a side effect here, see `effectsOfEntry`.
      const reason = path ? undefined : library.import?.reasons?.find((reason) => (typeof reason.effect === "string" ? reason.effect : "sideEffect") === effect);
      if (reason) return { text: `${reason.text} (${reason.file}:${reason.line})`, isPlaced: true };
      if (!path && effects.some((effect) => effect !== "unknown" && isAction(effect))) return { text: `has side effects, according to the effect file of \`${specifier}\`` };
      return effects.includes("unknown") ? { text: `is marked as unknown in the effect file of \`${specifier}\`` } : undefined;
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
