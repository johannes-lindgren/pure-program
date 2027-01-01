/**
 * Effects of libraries in files of their own, one for each version and its code, such as
 * `clsx/2.1.1-5e6ab53b.json`. They are only read if something needs them.
 */
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { isRecord, parseLibraryEffects, type LibraryEffects } from "./effects.js";

/** What files say about one import path. */
export class EffectsInFiles {
  #known: { read: { versions: readonly LibraryEffects[] } | { mistake: string }; changed: string } | undefined;

  constructor(readonly files: readonly string[]) {}

  /** A mistake is reported where the library is used. */
  get read(): { versions: readonly LibraryEffects[] } | { mistake: string } {
    this.#known ??= { changed: changesOf(this.files), read: readAll(this.files) };
    return this.#known.read;
  }

  get versions(): readonly LibraryEffects[] {
    return "versions" in this.read ? this.read.versions : [];
  }

  /** Whether what was read is not what the files have now. */
  get isOutdated(): boolean {
    return this.#known !== undefined && this.#known.changed !== changesOf(this.files);
  }

  /** The checker reads the files itself. */
  toJSON(): object {
    return { inFiles: this.files };
  }
}

/** An editor stays open while files change. */
export const changesOf = (files: readonly string[]): string => files.map((name) => statSync(name, { throwIfNoEntry: false })?.mtimeMs).join();

const readAll = (files: readonly string[]): EffectsInFiles["read"] => {
  try {
    return { versions: files.map(readLibraryFile) };
  } catch (error) {
    return { mistake: (error as Error).message };
  }
};

/** Reads a file about one version of a library. */
export const readLibraryFile = (fileName: string): LibraryEffects => parseLibraryEffects(readContent(fileName), fileName);

/** An editor uses `$schema`. */
const readContent = (fileName: string): unknown => {
  const text = readFileSync(fileName, "utf8").replace(/^\uFEFF/, "");
  let content: unknown;
  try {
    content = JSON.parse(text);
  } catch (error) {
    throw new Error(`${fileName} cannot be read: ${(error as Error).message}`);
  }
  if (!isRecord(content)) return content;
  const { $schema: _, ...library } = content;
  return library;
};

/** The names of folders have some characters as `%3A`. */
const decode = (name: string): string => {
  try {
    return decodeURIComponent(name);
  } catch {
    return name;
  }
};

/** The folders that are in an effects folder, such as `react-dom/client` or `@scope/name`. */
const foldersIn = function* (folder: string, path = ""): Generator<{ path: string; files: readonly string[] }> {
  const entries = readdirSync(join(folder, path), { withFileTypes: true });
  // Next to the folders can be other files, such as `package.json`.
  yield { path, files: path === "" ? [] : entries.filter((entry) => !entry.isDirectory() && entry.name.endsWith(".json")).map(({ name }) => name).sort() };
  for (const entry of entries) {
    if (entry.isDirectory() && entry.name !== "node_modules" && !entry.name.startsWith(".")) yield* foldersIn(folder, path === "" ? entry.name : `${path}/${entry.name}`);
  }
};

const folders = new WeakMap<object, readonly string[]>();

/** All folders that these effects were found in, since those change when a file is added. */
export const foldersOfEffects = (libraries: object): readonly string[] => folders.get(libraries) ?? [];

/** Finds the files in a folder, by import path. */
export const readEffectFolder = (folder: string): Readonly<Record<string, EffectsInFiles>> => {
  const found = [...foldersIn(folder)];
  const libraries = Object.fromEntries(found.flatMap(({ path, files }): [string, EffectsInFiles][] =>
    files.length === 0 ? [] : [[path.split("/").map(decode).join("/"), new EffectsInFiles(files.map((name) => join(folder, path, name).replaceAll("\\", "/")))]],
  ));
  folders.set(libraries, found.map(({ path }) => join(folder, path)));
  return libraries;
};
