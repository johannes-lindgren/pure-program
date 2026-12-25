/** Reads and changes the files that say which packages a repository has. */
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import ts from "@pure-program/typescript";
import { isSeq, parseDocument } from "yaml";

export type Print = (line: string) => void;

/** Milliseconds for each library. This runs once, so it can take longer than a lint. */
export const TIME_LIMIT = 120_000;

export const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);

const readJson = (fileName: string): unknown => JSON.parse(readFileSync(fileName, "utf8"));

export const VERSION = (readJson(join(import.meta.dirname, "../package.json")) as { version: string }).version;

export const readPackage = (folder: string): Record<string, unknown> | undefined => {
  const fileName = join(folder, "package.json");
  const content = existsSync(fileName) ? readJson(fileName) : undefined;
  return isRecord(content) ? content : undefined;
};

export type Manager = "bun" | "npm" | "pnpm" | "yarn" | "yarn 1";

export const managerOf = (root: string): Manager => {
  const { packageManager } = readPackage(root) ?? {};
  const [, name, major] = /^(bun|npm|pnpm|yarn)@(\d+)/.exec(String(packageManager)) ?? [];
  if (name) return name === "yarn" && major === "1" ? "yarn 1" : (name as Manager);
  const has = (fileName: string): boolean => existsSync(join(root, fileName));
  if (has("pnpm-workspace.yaml") || has("pnpm-lock.yaml")) return "pnpm";
  if (has("yarn.lock")) return has(".yarnrc.yml") ? "yarn" : "yarn 1";
  return has("bun.lock") || has("bun.lockb") ? "bun" : "npm";
};

const listedIn = (root: string): string[] | undefined => {
  const file = join(root, "pnpm-workspace.yaml");
  if (existsSync(file)) {
    const { packages } = (parseDocument(readFileSync(file, "utf8")).toJS() ?? {}) as { packages?: string[] };
    if (packages) return packages;
  }
  const { workspaces } = readPackage(root) ?? {};
  const list = isRecord(workspaces) ? workspaces.packages : workspaces;
  return Array.isArray(list) ? (list as string[]) : undefined;
};

/** The folders of all packages in the repository, with that of the root first. */
export const foldersOf = (root: string): string[] => {
  const patterns = listedIn(root) ?? [];
  const [excluded, included] = [patterns.filter((pattern) => pattern.startsWith("!")), patterns.filter((pattern) => !pattern.startsWith("!"))];
  const toFile = (pattern: string): string => `${pattern.replace(/^!?(\.\/)?/, "").replace(/\/$/, "")}/package.json`;
  const found = included.length > 0 ? ts.sys.readDirectory(root, [".json"], ["**/node_modules", ...excluded.map(toFile)], included.map(toFile)) : [];
  return [...new Set([root, ...found.map((name) => name.slice(0, -"/package.json".length))])];
};

/** Adds a folder of packages to the workspace, if there is one. */
export const addToWorkspace = (root: string, pattern: string): "added" | "already there" | "no workspace" => {
  const patterns = listedIn(root);
  if (!patterns) return "no workspace";
  if (patterns.includes(pattern)) return "already there";
  const file = join(root, "pnpm-workspace.yaml");
  if (existsSync(file)) {
    const document = parseDocument(readFileSync(file, "utf8"));
    const packages = document.get("packages");
    if (isSeq(packages)) {
      packages.add(pattern);
      writeFileSync(file, document.toString());
      return "added";
    }
  }
  changePackage(root, (content) => {
    const { workspaces } = content;
    if (isRecord(workspaces)) (workspaces.packages as string[]).push(pattern);
    else (workspaces as string[]).push(pattern);
  });
  return "added";
};

/** Adds development dependencies to a package. Returns whether that changed anything. */
export const addDependencies = (folder: string, dependencies: Readonly<Record<string, string>>): boolean => {
  const { devDependencies = {} } = readPackage(folder) as { devDependencies?: Record<string, string> };
  if (Object.keys(dependencies).every((name) => Object.hasOwn(devDependencies, name))) return false;
  changePackage(folder, (content) => {
    const all = { ...dependencies, ...devDependencies };
    content.devDependencies = Object.fromEntries(Object.entries(all).sort(([a], [b]) => (a < b ? -1 : 1)));
  });
  return true;
};

/** Sets paths that start with `#`, which are only for the package itself. */
export const setImports = (folder: string, imports: Readonly<Record<string, string>>): void => {
  const { imports: old = {} } = readPackage(folder) as { imports?: Record<string, unknown> };
  if (Object.entries(imports).every(([key, value]) => old[key] === value)) return;
  changePackage(folder, (content) => {
    content.imports = { ...old, ...imports };
  });
};

const changePackage = (folder: string, change: (content: Record<string, unknown>) => void): void => {
  const fileName = join(folder, "package.json");
  const text = readFileSync(fileName, "utf8");
  const content = JSON.parse(text) as Record<string, unknown>;
  change(content);
  const [, indent = "  "] = /^\{\r?\n([ \t]+)/.exec(text) ?? [];
  writeFileSync(fileName, JSON.stringify(content, null, indent) + (/\n$/.exec(text)?.[0] ?? ""));
};
