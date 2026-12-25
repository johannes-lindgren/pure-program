/** What TypeScript 6 has as `ts.sys`, which version 7 leaves to others. */
import { createRequire } from "node:module";
import { readdirSync, readFileSync, realpathSync, statSync } from "node:fs";
import { dirname, resolve } from "node:path";
import type ts from "typescript";

const kindOf = (path: string): "file" | "directory" | undefined => {
  const found = statSync(path, { throwIfNoEntry: false });
  return found?.isFile() ? "file" : found?.isDirectory() ? "directory" : undefined;
};

const isKind = (path: string, kind: "file" | "directory"): boolean => {
  try {
    return kindOf(path) === kind;
  } catch {
    return false;
  }
};

const toSlashes = (path: string): string => path.replaceAll("\\", "/");

/** `**` stands for any folders, and `*` for a part of a name. */
const toPattern = (glob: string): RegExp => {
  const parts = glob.split("/").map((part) => (part === "**" ? undefined : part.replace(/[.+^${}()|[\]\\]/g, "\\$&").replaceAll("*", "[^/]*").replaceAll("?", "[^/]")));
  const text = parts.reduce<string>((all, part, index) => all + (part === undefined ? "(?:[^/]+/)*" : part + (index < parts.length - 1 ? "/" : "")), "");
  return new RegExp(`^${text}$`, "u");
};

const readDirectory = (root: string, extensions: readonly string[] = [], excludes: readonly string[] = [], includes: readonly string[] = ["**/*"]): string[] => {
  const folder = toSlashes(resolve(root));
  const absolute = (glob: string): RegExp => toPattern(glob.startsWith("/") || /^[a-z]:/i.test(glob) ? glob : `${folder}/${glob.replace(/^\.\//, "")}`);
  const excluded = excludes.map(absolute);
  const included = includes.map(absolute);
  const visit = (path: string): string[] =>
    readdirSync(path, { withFileTypes: true })
      .sort((a, b) => (a.name < b.name ? -1 : 1))
      .flatMap((entry) => {
        const name = `${path}/${entry.name}`;
        if (excluded.some((pattern) => pattern.test(name))) return [];
        const kind = entry.isSymbolicLink() ? (isKind(name, "file") ? "file" : undefined) : entry.isDirectory() ? "directory" : "file";
        if (kind === "directory") return visit(name);
        const isWanted = extensions.length === 0 || extensions.some((extension) => name.endsWith(extension));
        return kind === "file" && isWanted && included.some((pattern) => pattern.test(name)) ? [name] : [];
      });
  return isKind(folder, "directory") ? visit(folder) : [];
};

const fileExists = (path: string): boolean => isKind(path, "file");

const readFile = (path: string): string | undefined => {
  try {
    const text = readFileSync(path, "utf8");
    return text.startsWith("\uFEFF") ? text.slice(1) : text;
  } catch {
    return undefined;
  }
};

/** Only what the analysis uses. */
export const system = {
  fileExists,
  readFile,
  directoryExists: (path: string) => isKind(path, "directory"),
  getDirectories: (path: string) => (isKind(path, "directory") ? readdirSync(path).filter((name) => isKind(`${path}/${name}`, "directory")) : []),
  realpath: (path: string) => {
    try {
      return toSlashes(realpathSync(path));
    } catch {
      return path;
    }
  },
  getCurrentDirectory: () => toSlashes(process.cwd()),
  resolvePath: (path: string) => toSlashes(resolve(path)),
  useCaseSensitiveFileNames: process.platform !== "win32" && process.platform !== "darwin",
  newLine: "\n",
  readDirectory,
} satisfies Partial<ts.System>;

/** Looks in a folder and those around it. */
export const findConfigFile = (folder: string, isFile: (name: string) => boolean, name = "tsconfig.json"): string | undefined => {
  for (let current = toSlashes(folder); ; current = dirname(current)) {
    const path = `${current.replace(/\/$/, "")}/${name}`;
    if (isFile(path)) return path;
    if (dirname(current) === current) return undefined;
  }
};

/** The standard library is next to the executable, which is in a package for each platform. */
export const getDefaultLibFilePath = (): string => {
  const typescript = createRequire(import.meta.url).resolve("typescript7/package.json");
  const executable = createRequire(typescript).resolve(`@typescript/typescript-${process.platform}-${process.arch}/package.json`);
  return `${dirname(executable).replaceAll("\\", "/")}/lib/lib.d.ts`;
};
