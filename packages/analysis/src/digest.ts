/**
 * Tells whether the files of a package are still those that were analyzed. The
 * version does not: a package can be patched, linked, or changed by hand, and a new
 * version can have the same code.
 */
import { createHash } from "node:crypto";
import { existsSync, readFileSync, statSync } from "node:fs";
import { dirname, relative } from "node:path";
import { isRecord } from "./effects.js";

/** The files of one package that were read. */
export interface ReadFiles {
  /** Of their contents, and of what decides which file an import leads to. */
  digest: string;
  /** From the folder of the package. */
  names: readonly string[];
}

/** By file. An editor stays open while files change, so an answer only counts for the same state of the file. */
const known = new Map<string, { state: string; digest: string }>();

const sha256 = (text: string): string => createHash("sha256").update(text).digest("base64url");

/** Package managers can change how lines end. */
const withoutReturns = (text: string): string => text.replaceAll("\r\n", "\n");

/** Undefined for a file that does not exist. */
const digestOfFile = (fileName: string, read: (text: string) => string = withoutReturns): string | undefined => {
  try {
    const { size, mtimeMs, ctimeMs } = statSync(fileName);
    const state = `${size} ${mtimeMs} ${ctimeMs}`;
    const old = known.get(fileName);
    if (old?.state === state) return old.digest;
    const digest = sha256(read(readFileSync(fileName, "utf8")));
    known.set(fileName, { state, digest });
    return digest;
  } catch {
    return undefined;
  }
};

/** What is in `package.json` and decides which file an import leads to. Package managers can add other fields. */
const RESOLUTION = ["type", "main", "module", "jsnext:main", "jsnext", "browser", "exports", "imports"];

const resolutionIn = (text: string): string => {
  const content: unknown = JSON.parse(text);
  return JSON.stringify(isRecord(content) ? RESOLUTION.map((name) => content[name] ?? null) : null);
};

const slashed = (path: string): string => path.replaceAll("\\", "/");

/** The folder of the package that a file is in, also if it is linked. */
export const packageFolderOf = (fileName: string): string => {
  const installed = /^.*\/node_modules\/(?:@[^/]+\/)?[^/]+/s.exec(slashed(fileName))?.[0];
  if (installed !== undefined) return installed;
  for (let folder = dirname(slashed(fileName)); ; folder = dirname(folder)) {
    if (existsSync(`${folder}/package.json`)) return folder;
    if (dirname(folder) === folder) return dirname(slashed(fileName));
  }
};

/** The path of a file from the folder of a package. It is the same on every computer. */
const nameIn = (folder: string, fileName: string): string => slashed(relative(folder, fileName));

/** One digest for a library and what it uses, by the imports that lead there. Of some dependencies, no file was read. */
export const digestOfAll = ({ files, dependencies }: { files: Readonly<Record<string, ReadFiles>>; dependencies: Readonly<Record<string, string>> }): string | undefined => {
  const digests = Object.entries(files).map(([path, { digest }]) => [path, digest] as const);
  if (digests.length === 0) return undefined;
  const all = [...digests, ...Object.entries(dependencies).filter(([path]) => !Object.hasOwn(files, path))];
  const text = JSON.stringify(all.sort(([a], [b]) => Buffer.compare(Buffer.from(a), Buffer.from(b))));
  return `sha256-${createHash("sha256").update(text).digest("hex")}`;
};

/** For the file that an import leads to, and the files that were read. Undefined if one of them does not exist. */
export const digestOf = (entry: string, names: readonly string[]): string | undefined => {
  const folder = packageFolderOf(entry);
  const parts = [nameIn(folder, entry), digestOfFile(`${folder}/package.json`, resolutionIn) ?? "none"];
  for (const name of names) {
    const digest = digestOfFile(`${folder}/${name}`);
    if (digest === undefined) return undefined;
    parts.push(name, digest);
  }
  return `sha256-${sha256(JSON.stringify(parts))}`;
};
