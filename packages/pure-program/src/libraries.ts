/** Writes the effects of libraries from npm. */
import { join, relative } from "node:path";
import {
  describeLibrary,
  digestFiles,
  findLibrary,
  generatedIn,
  importOf,
  installedAt,
  isInRepo,
  isVueFile,
  libraryOptions,
  madeWith,
  packageIdOf,
  packageNameOf,
  readForCommand,
  readVueFile,
  rootOf,
  staleness,
  type EntryPoint,
  type FunctionEffects,
  type MadeEffects,
  type Target,
} from "@pure-program/analysis";
import ts from "@pure-program/typescript";
import { describedIn, entriesFor, findOut, finish, INDEX, readIndex, writeIndex } from "./effects-package.js";
import { foldersOf, isRecord, readPackage, TIME_LIMIT, VERSION, type Print } from "./workspace.js";

interface Task {
  /** Where the command runs. */
  folder: string;
  /** Libraries, or import paths. */
  names: readonly string[];
  /** Whether to renew everything else that is out of date. */
  isAll: boolean;
  /** Where to write. */
  out?: string;
}

/** What is installed in one place. A repository can have several versions of a library, and copies that use other versions of something else. */
interface Installed {
  name: string;
  version: string;
  /** The import paths, such as `react-dom/client`, with the file that each leads to. */
  specifiers: Map<string, Module>;
}

type Module = NonNullable<ReturnType<typeof findLibrary>>;

export const generateLibraries = ({ folder: start, names, isAll, out: given }: Task, print: Print): void => {
  const folder = start.replaceAll("\\", "/");
  const root = rootOf(folder);
  if (!readPackage(root)) throw new Error(`There is no package.json in ${root}`);
  const { fileName: config, files, target } = readForCommand(folder);
  const [found, ...others] = findOut(files);
  const out = (given ?? (others.length === 0 ? found : undefined))?.replaceAll("\\", "/");
  if (out === undefined) throw new Error(`Say where the files go, such as --out ${foldersOf(root).length > 1 ? "packages/effects" : "effects"}`);

  // An app can have files of its own, for instance because it has other versions.
  const all = foldersOf(root).filter((folder) => folder !== out);
  const scope = all.filter((folder) => out.startsWith(`${folder}/`)).reduce((a, b) => (a.length > b.length ? a : b), root);
  const folders = all.filter((folder) => folder === scope || folder.startsWith(`${scope}/`));
  const options = libraryOptions(target);
  const installed = new Map<string, Installed>();
  const add = (specifier: string, library: Module): void => {
    const name = packageNameOf(specifier)!;
    const place = `${name}\n${installedAt(library.resolvedFileName) ?? library.resolvedFileName}`;
    const known = installed.get(place) ?? { name, version: packageIdOf(library).version ?? "", specifiers: new Map<string, Module>() };
    known.specifiers.set(specifier, library);
    installed.set(place, known);
  };
  /** What each package that lists the library has. If none does, that is what the first one finds. */
  const installedFor = (specifier: string): Module[] => {
    const name = packageNameOf(specifier);
    if (name === undefined) return [];
    const found = [...new Set([folder, ...folders])].flatMap((folder) => {
      const library = findLibrary(specifier, join(folder, "index.ts"), options);
      return library?.isExternalLibraryImport ? [{ library, isListed: isListed(folder, name) }] : [];
    });
    const listed = found.filter(({ isListed }) => isListed);
    return (listed.length > 0 ? listed : found.slice(0, 1)).map(({ library }) => library);
  };

  const index = readIndex(out);
  for (const specifier of names) {
    const found = installedFor(specifier);
    if (found.length === 0) throw new Error(`The JavaScript of ${specifier} was not found. Is it installed?`);
    for (const library of found) add(specifier, library);
  }
  if (isAll) {
    const used = usedIn(folders, root, options);
    for (const [specifier, libraries] of used) for (const library of libraries) add(specifier, library);
    for (const specifier of describedIn(index)) {
      const found = installedFor(specifier);
      // A version that was asked for by name can be for tests, which do not count as use.
      const versions = entriesFor(index, specifier, out).map(({ version }) => version);
      for (const library of found) if (!used.has(specifier) || versions.includes(packageIdOf(library).version ?? "")) add(specifier, library);
      if (found.length === 0) print(`${specifier} is not installed any more, so you can delete its entry in ${relative(root, join(out, INDEX)).replaceAll("\\", "/")}`);
    }
  }
  if (installed.size === 0) {
    print("Your code imports no libraries from npm that are listed in dependencies.");
    return;
  }

  /** The entries to write, with those for the newest version first. */
  const entries = new Map<string, MadeEffects[]>();
  const failed = new Set<string>();
  let hasChanged = false;
  const places = [...installed.values()].sort((a, b) => (a.name === b.name ? compareVersions(b.version, a.version) : a.name < b.name ? -1 : 1));
  for (const [position, library] of places.entries()) {
    const { name, specifiers } = library;
    try {
      const old = new Map([...specifiers.keys()].map((specifier) => [specifier, entriesFor(index, specifier, out)]));
      const isForced = names.some((other) => packageNameOf(other) === name);
      for (const [specifier, entry] of generate(root, out, library, { old, entries, isForced, target }, print)) {
        entries.set(specifier, [...(entries.get(specifier) ?? []), entry]);
        hasChanged ||= !old.get(specifier)!.includes(entry);
      }
    } catch (error) {
      failed.add(name);
      print(`${name}: ${(error as Error).message}`);
    }
    // Each library can take long, so what is done is written before the next one starts.
    if (places[position + 1]?.name === name) continue;
    if (failed.has(name)) keepOthers(index, entries, name);
    hasChanged = writeIndex(out, index, entries) || hasChanged;
  }
  if (entries.size > 0) finish({ root, scope, out, ...(config?.replaceAll("\\", "/").startsWith(`${scope}/`) && { config }) }, print);
  // The others are ready to use.
  if (failed.size > 0) throw new Error(`There are no new effects for ${[...failed].join(", ")}`);
  if (!hasChanged) print("Every effect file is up to date.");
};

/** If a version of a library failed, what the file already has for that stays. */
const keepOthers = (index: Readonly<Record<string, unknown>>, entries: Map<string, MadeEffects[]>, name: string): void => {
  for (const [specifier, made] of entries) {
    if (packageNameOf(specifier) !== name) continue;
    const others = ([index[specifier] ?? []].flat() as MadeEffects[]).filter(({ version }) => made.every((one) => one.version !== version));
    entries.set(specifier, [...made, ...others]);
  }
};

const compareVersions = (a: string, b: string): number => a.localeCompare(b, "en", { numeric: true });

const isListed = (folder: string, name: string): boolean =>
  Object.entries(readPackage(folder) ?? {}).some(([field, listed]) => /^(?:d|devD|peerD|optionalD)ependencies$/.test(field) && isRecord(listed) && Object.hasOwn(listed, name));

/** The libraries that the code imports, by import path. What is only in `devDependencies` is for tools and tests. */
const usedIn = (folders: readonly string[], root: string, options: ts.CompilerOptions): Map<string, Module[]> => {
  const used = new Map<string, Module[]>();
  for (const folder of folders) {
    const { dependencies = {} } = readPackage(folder) as { dependencies?: Record<string, string> };
    const listed = new Set(Object.keys(dependencies));
    if (listed.size === 0) continue;
    // The folders of other packages are looked at on their own.
    const others = folders.filter((other) => other !== folder && other.startsWith(`${folder}/`)).map((other) => other.slice(folder.length + 1));
    const files = ts.sys.readDirectory(folder, [".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".vue"], ["**/node_modules", "**/dist", "**/build", "**/.*", ...others]);
    for (const fileName of files) {
      for (const specifier of importsIn(fileName)) {
        const name = packageNameOf(specifier);
        if (name === undefined || !listed.has(name)) continue;
        const library = findLibrary(specifier, fileName, options);
        if (!library || !/\.[cm]?js$/.test(library.resolvedFileName) || isInRepo(library.resolvedFileName, root)) continue;
        const known = used.get(specifier) ?? [];
        if (known.some(({ resolvedFileName }) => resolvedFileName === library.resolvedFileName)) continue;
        used.set(specifier, [...known, library]);
      }
    }
  }
  return used;
};

const importsIn = (fileName: string): string[] => {
  const file = isVueFile(fileName) ? readVueFile(fileName) : ts.createSourceFile(fileName, ts.sys.readFile(fileName) ?? "", ts.ScriptTarget.Latest, true);
  return file.statements.flatMap((statement) => importOf({ options: {} }, statement)?.specifier.text ?? []);
};

interface GenerateOptions {
  /** What the file has, by import path. */
  old: ReadonlyMap<string, readonly MadeEffects[]>;
  /** What it gets from other places where the library is installed. */
  entries: ReadonlyMap<string, readonly MadeEffects[]>;
  isForced: boolean;
  target: Target;
}

/** The entries to add, by import path. Those that are up to date stay as they are. */
const generate = (root: string, out: string, { name, specifiers }: Installed, { old, entries, isForced, target }: GenerateOptions, print: Print): Map<string, MadeEffects> => {
  const options = libraryOptions(target);
  const added = new Map<string, MadeEffects>();
  const outdated: { specifier: string; library: Module; old: MadeEffects | undefined }[] = [];
  for (const [specifier, library] of specifiers) {
    const fits = (entry: MadeEffects): boolean => entry.checker === VERSION && staleness(entry, library, options, target) === undefined;
    if (entries.get(specifier)?.some(fits)) continue;
    const known = old.get(specifier) ?? [];
    const current = isForced ? undefined : known.find(fits);
    if (current) added.set(specifier, current);
    // What a person wrote about another version is kept, but it does not count until they look again.
    else outdated.push({ specifier, library, old: known.find(({ version }) => version === packageIdOf(library).version) ?? known[0] });
  }
  if (outdated.length === 0) return added;

  const start = performance.now();
  const { entryPoints, dependencies, files, isComplete } = describeLibrary(outdated.map(({ library }) => library.resolvedFileName), TIME_LIMIT, target);
  const { name: packageName = name, version = "" } = packageIdOf(outdated[0]!.library);
  const libraries = outdated.map(({ library, old }, index): MadeEffects => ({ package: packageName, version, ...madeWith(VERSION, target), dependencies, files: digestFiles(library, files, options), ...withReviewed(entryPoints[index]!, old) }));
  for (const [index, { specifier }] of outdated.entries()) added.set(specifier, libraries[index]!);

  const all = libraries.flatMap(({ functions }) => Object.entries(functions)).map(([name, entry]) => ({ name, entry }));
  const unknown = all.filter(({ entry }) => generatedIn(entry)?.effects.includes("unknown")).length;
  const paths = outdated.map(({ specifier }) => specifier).join(", ");
  print(`${relative(root, out).replaceAll("\\", "/")}: ${paths} ${version}, ${all.length} functions, of which ${unknown} unknown (${((performance.now() - start) / 1000).toFixed(1)} s)`);
  if (!isComplete) print("  This took too long, so the functions that were left are marked as unknown.");
  const expired = all.filter(({ entry }) => "reviewed" in entry && entry.reviewed !== "*" && entry.reviewed !== version).map(({ name }) => name);
  if (expired.length > 0) print(`  Written by hand for another version, so check and change "reviewed": ${expired.join(", ")}`);
  return added;
};

/** Keeps what a person wrote, next to what was found, which is for what they left out. */
const withReviewed = (made: EntryPoint, old: MadeEffects | undefined): Pick<MadeEffects, "commonJs" | "functions" | "import"> => {
  const isReviewed = (entry: object | undefined): boolean => entry !== undefined && "reviewed" in entry;
  const kept = Object.entries(old?.functions ?? {}).flatMap(([name, entry]) => {
    if (!isReviewed(entry)) return [];
    const generated = made.functions?.[name] as FunctionEffects | undefined;
    const { generated: _, ...own } = entry;
    return [[name, { ...own, ...(generated && { generated }) }] as const];
  });
  const functions = { ...(made.functions as MadeEffects["functions"]), ...Object.fromEntries(kept) };
  return {
    import: old && isReviewed(old.import) ? old.import : made.import!,
    ...(made.commonJs && { commonJs: true }),
    functions: Object.fromEntries(Object.entries(functions).sort(([a], [b]) => (a < b ? -1 : 1))),
  };
};
