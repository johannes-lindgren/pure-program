/** Writes effect files for libraries from npm. */
import { join, relative } from "node:path";
import {
  describeLibrary,
  digestFiles,
  findLibrary,
  generatedIn,
  importOf,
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
import { describedIn, findOut, finish, readFile, writeFile } from "./effects-package.js";
import { foldersOf, readPackage, TIME_LIMIT, VERSION, type Print } from "./workspace.js";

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

interface Library {
  name: string;
  /** The import paths, such as `react-dom/client`, with a file that each can be imported from. */
  specifiers: Map<string, string>;
}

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
  const libraries = new Map<string, Library>();
  const add = (specifier: string, fromFile: string): void => {
    const name = packageNameOf(specifier)!;
    const library = libraries.get(name) ?? { name, specifiers: new Map() };
    if (!library.specifiers.has(specifier)) library.specifiers.set(specifier, fromFile);
    libraries.set(name, library);
  };
  const importedFrom = (specifier: string): string | undefined =>
    [folder, ...folders].map((folder) => join(folder, "index.ts")).find((fromFile) => packageNameOf(specifier) !== undefined && findLibrary(specifier, fromFile, options)?.isExternalLibraryImport);

  for (const specifier of names) {
    const fromFile = importedFrom(specifier);
    if (fromFile === undefined) throw new Error(`The JavaScript of ${specifier} was not found. Is it installed?`);
    add(specifier, fromFile);
  }
  if (isAll) {
    for (const [specifier, fromFile] of usedIn(folders, root, options, print)) add(specifier, fromFile);
    for (const specifier of describedIn(out)) {
      const fromFile = importedFrom(specifier);
      if (fromFile !== undefined) add(specifier, fromFile);
      else print(`${specifier} is not installed any more, so you can delete ${relative(root, join(out, `${specifier}.ts`))}`);
    }
  }
  if (libraries.size === 0) {
    print("Your code imports no libraries from npm that are listed in dependencies.");
    return;
  }

  const failed: string[] = [];
  let written = 0;
  for (const library of [...libraries.values()].sort((a, b) => (a.name < b.name ? -1 : 1))) {
    try {
      const isNamed = names.some((name) => packageNameOf(name) === library.name);
      if (generate(root, out, library, { isForced: isNamed, target }, print)) written++;
    } catch (error) {
      failed.push(library.name);
      print(`${library.name}: ${(error as Error).message}`);
    }
  }
  if (written > 0) finish({ root, scope, out, ...(config?.replaceAll("\\", "/").startsWith(`${scope}/`) && { config }) }, print);
  // The others are ready to use.
  if (failed.length > 0) throw new Error(`There is no new effect file for ${failed.join(", ")}`);
  if (written === 0) print("Every effect file is up to date.");
};

/** The libraries that the code imports, with the file that does. What is only in `devDependencies` is for tools and tests. */
const usedIn = (folders: readonly string[], root: string, options: ts.CompilerOptions, print: Print): Map<string, string> => {
  /** By library and version, a folder that has it, and the import paths with a file. */
  const used = new Map<string, Map<string, { folder: string; specifiers: Map<string, string> }>>();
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
        const { version = "" } = packageIdOf(library);
        const versions = used.get(name) ?? new Map<string, { folder: string; specifiers: Map<string, string> }>();
        const known = versions.get(version) ?? { folder: relative(root, folder) || "the root", specifiers: new Map<string, string>() };
        if (!known.specifiers.has(specifier)) known.specifiers.set(specifier, fileName);
        used.set(name, versions.set(version, known));
      }
    }
  }
  return new Map(
    [...used].flatMap(([name, versions]) => {
      const [[version, { specifiers }], ...others] = [...versions].sort(([a], [b]) => b.localeCompare(a, "en", { numeric: true })) as [[string, { folder: string; specifiers: Map<string, string> }], ...[string, { folder: string }][]];
      for (const [other, { folder }] of others) print(`${name}: the file is for version ${version}. ${folder} has ${other}, so it needs a config and files of its own: run the command there with --out.`);
      return [...specifiers];
    }),
  );
};

const importsIn = (fileName: string): string[] => {
  const file = isVueFile(fileName) ? readVueFile(fileName) : ts.createSourceFile(fileName, ts.sys.readFile(fileName) ?? "", ts.ScriptTarget.Latest, true);
  return file.statements.flatMap((statement) => importOf({ options: {} }, statement)?.specifier.text ?? []);
};

/** Writes the files, unless they are up to date. Returns whether it did. */
const generate = (root: string, out: string, { name, specifiers }: Library, { isForced, target }: { isForced: boolean; target: Target }, print: Print): boolean => {
  const options = libraryOptions(target);
  const found = [...specifiers].map(([specifier, fromFile]) => ({ specifier, library: findLibrary(specifier, fromFile, options)!, old: readFile(out, specifier) }));
  const isCurrent = ({ library, old }: (typeof found)[number]): boolean => old?.checker === VERSION && staleness(old, library, options, target) === undefined;
  const outdated = isForced ? found : found.filter((entry) => !isCurrent(entry));
  if (outdated.length === 0) return false;

  const start = performance.now();
  const { entryPoints, dependencies, files, isComplete } = describeLibrary(outdated.map(({ library }) => library.resolvedFileName), TIME_LIMIT, target);
  const { name: packageName = name, version = "" } = packageIdOf(outdated[0]!.library);
  const libraries = outdated.map(({ library, old }, index): MadeEffects => ({ package: packageName, version, ...madeWith(VERSION, target), dependencies, files: digestFiles(library, files, options), ...withReviewed(entryPoints[index]!, old) }));
  for (const [index, { specifier }] of outdated.entries()) writeFile(out, specifier, libraries[index]!);

  const all = libraries.flatMap(({ functions }) => Object.entries(functions)).map(([name, entry]) => ({ name, entry }));
  const unknown = all.filter(({ entry }) => generatedIn(entry)?.effects.includes("unknown")).length;
  const paths = outdated.map(({ specifier }) => specifier).join(", ");
  print(`${relative(root, out).replaceAll("\\", "/")}: ${paths} ${version}, ${all.length} functions, of which ${unknown} unknown (${((performance.now() - start) / 1000).toFixed(1)} s)`);
  if (!isComplete) print("  This took too long, so the functions that were left are marked as unknown.");
  const expired = all.filter(({ entry }) => "reviewed" in entry && entry.reviewed !== "*" && entry.reviewed !== version).map(({ name }) => name);
  if (expired.length > 0) print(`  Written by hand for another version, so check and change "reviewed": ${expired.join(", ")}`);
  return true;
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
