/**
 * Effects of libraries in files of their own, one for each version and its code, such as
 * `clsx/2.1.1-5e6ab53b.json`. They are only read if something needs them.
 */
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { isRecord, isSource, parseLibraryEffects, type EffectsByVersion, type LibraryEffects } from "./effects.js";

/** What is known about one import path, of which at least a part is in files. */
export class EffectsInFiles {
  #known: { read: { versions: readonly LibraryEffects[] } | { mistake: string }; changed: string } | undefined;

  /** The paths of the files, and what is known without one. */
  constructor(readonly sources: readonly (string | LibraryEffects)[]) {}

  get files(): readonly string[] {
    return this.sources.filter((source) => typeof source === "string");
  }

  get inline(): readonly LibraryEffects[] {
    return this.sources.filter((source) => typeof source !== "string");
  }

  /** A mistake is reported where the library is used. */
  get read(): { versions: readonly LibraryEffects[] } | { mistake: string } {
    this.#known ??= { changed: changesOf(this.files), read: readAll(this.sources) };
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
    return { inFiles: this.sources };
  }
}

/** An editor stays open while files change. */
export const changesOf = (files: readonly string[]): string => files.map((name) => statSync(name, { throwIfNoEntry: false })?.mtimeMs).join();

const readAll = (sources: readonly (string | LibraryEffects)[]): EffectsInFiles["read"] => {
  try {
    return { versions: sources.map((source) => (typeof source === "string" ? readLibraryFile(source) : source)) };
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

/** The paths of the effect files in a folder, by import path. */
export const findEffectFiles = (folder: string): Readonly<Record<string, readonly string[]>> =>
  Object.fromEntries([...foldersIn(folder)].filter(({ files }) => files.length > 0).map(({ path, files }) => [path.split("/").map(decode).join("/"), files.map((name) => `${path}/${name}`)]));

/** The same, to read them. */
export const readEffectFolder = (folder: string): Readonly<Record<string, EffectsInFiles>> =>
  Object.fromEntries(Object.entries(findEffectFiles(folder)).map(([specifier, files]) => [specifier, new EffectsInFiles(files.map((name) => join(folder, name).replaceAll("\\", "/")))]));

/** Checks the sources, without reading the files. */
export const readByVersion = (library: EffectsByVersion, name: string): EffectsInFiles | readonly LibraryEffects[] => {
  const readSource = (source: unknown, version: string, name: string): string | LibraryEffects => {
    if (!isSource(source)) throw new Error(`${name} must be { kind: "file", url } or { kind: "inline", effects }`);
    const { kind, ...others } = source as { kind: string } & Record<string, unknown>;
    const field = kind === "file" ? "url" : kind === "inline" ? "effects" : undefined;
    if (field === undefined) throw new Error(`${name}.kind must be "file" or "inline"`);
    const unknown = Object.keys(others).find((key) => key !== field);
    if (unknown !== undefined) throw new Error(`${name} has no option "${unknown}"`);
    const value = others[field];
    if (kind === "inline") return parseLibraryEffects(isRecord(value) ? { version, ...value } : value, `${name}.effects`);
    // The config can run in another context, which has a `URL` of its own.
    const href = typeof value === "object" && value !== null && "href" in value ? value.href : undefined;
    if (typeof href !== "string" || !href.startsWith("file:")) throw new Error(`${name}.url must be the URL of a file, such as new URL("./file.json", import.meta.url)`);
    return fileURLToPath(href).replaceAll("\\", "/");
  };
  const sources = Object.entries(library).flatMap(([version, source]) => {
    const place = `${name}["${version}"]`;
    return Array.isArray(source) ? source.map((each, index) => readSource(each, version, `${place}[${index}]`)) : [readSource(source, version, place)];
  });
  const inline = sources.filter((source) => typeof source !== "string");
  return inline.length === sources.length ? inline : new EffectsInFiles(sources);
};
