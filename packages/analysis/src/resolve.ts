/**
 * Finds the JavaScript that an import leads to, as a bundler for browsers or as
 * Node.js does. TypeScript's own resolver knows `exports` and `main`. It does not
 * know the older fields of `package.json` that bundlers read before `main`.
 */
import { dirname } from "node:path";
import ts from "@pure-program/typescript";
import { isRecord } from "./effects.js";
import type { EnvironmentName, EnvironmentNames } from "./environments.js";

/** What the code runs on, and in which mode. */
export interface Target {
  /** The setting with this name. */
  productionOnly: boolean;
  /** From the setting `environment`. The first one decides which build of a library counts. */
  environment: EnvironmentNames;
}

export const DEFAULT_TARGET: Target = { productionOnly: true, environment: ["browser"] };

export const targetOf = ({ productionOnly, environment }: Partial<Target>): Target => ({
  productionOnly: productionOnly ?? DEFAULT_TARGET.productionOnly,
  environment: environment ?? DEFAULT_TARGET.environment,
});

/** The conditions of each environment. Those of Cloudflare Workers are the same as in its plugin for Vite. */
const CONDITIONS: Record<EnvironmentName, readonly string[]> = {
  browser: ["module", "browser"],
  node: ["node"],
  cloudflare: ["workerd", "worker", "module", "browser"],
};

/** The conditions in `exports` that count, next to `import` or `require`, and `default`. */
export const conditionsOf = ({ productionOnly, environment: [first = "browser"] }: Target): string[] => [productionOnly ? "production" : "development", ...CONDITIONS[first]];

/** The name of a file that stands for a module that is left out for browsers. */
const EMPTY = "/__empty__.js";
export const isEmptyModule = (fileName: string): boolean => fileName.endsWith(EMPTY);

/** The `package.json` files that were read, which stay the same while a program is checked. */
const packages = new WeakMap<ts.CompilerOptions, Map<string, Record<string, unknown> | undefined>>();

const readPackage = (folder: string, options: ts.CompilerOptions, host: ts.ModuleResolutionHost): Record<string, unknown> | undefined => {
  const known = packages.get(options) ?? new Map<string, Record<string, unknown> | undefined>();
  packages.set(options, known);
  if (!known.has(folder)) {
    const fileName = `${folder}/package.json`;
    const text = host.fileExists(fileName) ? host.readFile(fileName) : undefined;
    const { config } = text === undefined ? {} : ts.parseConfigFileTextToJson(fileName, text);
    known.set(folder, isRecord(config) ? config : undefined);
  }
  return known.get(folder);
};

/** The folder of the package that a file is in. */
const rootFolderOf = (fileName: string): string | undefined => /^.*\/node_modules\/(?:@[^/]+\/)?[^/]+/s.exec(fileName)?.[0];

/** By how a host looks for files, because hosts are made anew for each program. */
const scriptHosts = new WeakMap<ts.ModuleResolutionHost["fileExists"], { readFile: ts.ModuleResolutionHost["readFile"]; own: ts.ModuleResolutionHost }>();

/**
 * TypeScript would apply `typesVersions` to the JavaScript too, and then not find
 * it. It would also take an `index.ts` that is published next to the JavaScript,
 * even before the file that `main` names.
 */
const forScripts = (host: ts.ModuleResolutionHost): ts.ModuleResolutionHost => {
  const known = scriptHosts.get(host.fileExists);
  if (known?.readFile === host.readFile) return known.own;
  const own: ts.ModuleResolutionHost = {
    ...host,
    fileExists: (fileName) => !(/\.[cm]?tsx?$/.test(fileName) && rootFolderOf(fileName) !== undefined) && host.fileExists(fileName),
    readFile: (fileName) => {
      const text = host.readFile(fileName);
      return fileName.endsWith("package.json") ? text?.replace(/"typesVersions"(?=\s*:)/, '"-"') : text;
    },
  };
  scriptHosts.set(host.fileExists, { readFile: host.readFile, own });
  return own;
};

const caches = new WeakMap<object, WeakMap<ts.ModuleResolutionHost, ts.ModuleResolutionCache>>();

/**
 * What TypeScript found before with this host, so that it does not look for the
 * same folders again. It is kept as long as `owner`, because files can come and
 * go while an editor is open.
 */
const foundFor = (owner: object, options: ts.CompilerOptions, host: ts.ModuleResolutionHost): ts.ModuleResolutionCache => {
  const byHost = caches.get(owner) ?? new WeakMap<ts.ModuleResolutionHost, ts.ModuleResolutionCache>();
  caches.set(owner, byHost);
  let cache = byHost.get(host);
  if (!cache) {
    cache = ts.createModuleResolutionCache(ts.sys.getCurrentDirectory(), (name) => (ts.sys.useCaseSensitiveFileNames ? name : name.toLowerCase()), options);
    byHost.set(host, cache);
  }
  return cache;
};

/** The file that an import in a program leads to, as TypeScript finds it. */
export const resolveImport = (specifier: string, fromFile: string, program: ts.Program): ts.ResolvedModuleFull | undefined => {
  const options = program.getCompilerOptions();
  return ts.resolveModuleName(specifier, fromFile, options, ts.sys, foundFor(program, options, ts.sys)).resolvedModule;
};

export const resolveScript = (specifier: string, fromFile: string, options: ts.CompilerOptions, anyHost: ts.ModuleResolutionHost = ts.sys, mode?: ts.ResolutionMode): ts.ResolvedModuleFull | undefined => {
  const host = forScripts(anyHost);
  // Some packages only have TypeScript.
  const resolve = (specifier: string, fromFile: string): ts.ResolvedModuleFull | undefined =>
    ts.resolveModuleName(specifier, fromFile, options, host, foundFor(options, options, host), undefined, mode).resolvedModule ??
    ts.resolveModuleName(specifier, fromFile, options, anyHost, foundFor(options, options, anyHost), undefined, mode).resolvedModule;
  if (!options.customConditions?.includes("browser")) return resolve(specifier, fromFile);

  const isRelative = /^\.{1,2}(?:\/|$)/.test(specifier);
  const from = rootFolderOf(fromFile.replaceAll("\\", "/"));
  const own = from === undefined ? undefined : readPackage(from, options, host);
  // A package can replace what it imports: `"browser": { "fs": false, "./node.js": "./browser.js" }`.
  const replaced = !isRelative && isRecord(own?.browser) ? own.browser[specifier] : undefined;
  if (replaced === false) return emptyIn(from!);
  const wanted = typeof replaced === "string" ? resolve(replaced, replaced.startsWith(".") ? `${from}/package.json` : fromFile) : undefined;

  const found = wanted ?? (isRelative ? resolveModuleFile(specifier, fromFile, host) : undefined) ?? resolve(specifier, fromFile);
  if (!found) return resolveByField(specifier, fromFile, options, host, resolve);
  const { resolvedFileName } = found;
  const folder = rootFolderOf(resolvedFileName);
  if (folder === undefined) return found;
  const entry = isRelative || wanted ? found : withField(found, specifier, options, host, resolve);
  return replaceFile(entry, folder, options, host, resolve);
};

const emptyIn = (folder: string): ts.ResolvedModuleFull => ({ resolvedFileName: folder + EMPTY, extension: ts.Extension.Js, isExternalLibraryImport: true });

/** Without an extension, `.mjs` goes first. */
const resolveModuleFile = (specifier: string, fromFile: string, host: ts.ModuleResolutionHost): ts.ResolvedModuleFull | undefined => {
  if (/\.(?:[cm]?[jt]sx?|json)$|(?:^|\/)\.{0,2}$/.test(specifier) || rootFolderOf(fromFile) === undefined) return undefined;
  const fileName = `${ts.sys.resolvePath(`${dirname(fromFile)}/${specifier}`).replaceAll("\\", "/")}.mjs`;
  return host.fileExists(fileName) ? { resolvedFileName: fileName, extension: ts.Extension.Mjs, isExternalLibraryImport: true } : undefined;
};

/** What bundlers read before `main`, after `browser`. */
const FIELDS = ["module", "jsnext:main", "jsnext"];

type Resolve = (specifier: string, fromFile: string) => ts.ResolvedModuleFull | undefined;

/** For a folder with a `package.json` without `exports`, other fields go before `main`. */
const withField = (found: ts.ResolvedModuleFull, specifier: string, options: ts.CompilerOptions, host: ts.ModuleResolutionHost, resolve: Resolve): ts.ResolvedModuleFull => {
  const root = rootFolderOf(found.resolvedFileName)!;
  if (readPackage(root, options, host)?.exports !== undefined) return found;
  const path = specifier.split("/").slice(specifier.startsWith("@") ? 2 : 1);
  return entryOf([root, ...path].join("/"), options, host, resolve) ?? found;
};

/** A package can have only `module`, and no `main`. */
const resolveByField = (specifier: string, fromFile: string, options: ts.CompilerOptions, host: ts.ModuleResolutionHost, resolve: Resolve): ts.ResolvedModuleFull | undefined => {
  if (/^[./]/.test(specifier)) return undefined;
  const { resolvedModule } = ts.resolveModuleName(`${/^(?:@[^/]+\/)?[^/]+/.exec(specifier)?.[0]}/package.json`, fromFile, { ...options, resolveJsonModule: true }, host);
  const root = resolvedModule && rootFolderOf(resolvedModule.resolvedFileName);
  if (root === undefined || readPackage(root, options, host)?.exports !== undefined) return undefined;
  const path = specifier.split("/").slice(specifier.startsWith("@") ? 2 : 1);
  const entry = entryOf([root, ...path].join("/"), options, host, resolve);
  return entry && replaceFile(entry, root, options, host, resolve);
};

const entryOf = (folder: string, options: ts.CompilerOptions, host: ts.ModuleResolutionHost, resolve: Resolve): ts.ResolvedModuleFull | undefined => {
  const content = readPackage(folder, options, host);
  if (!content) return undefined;
  const fileFor = (field: unknown): ts.ResolvedModuleFull | undefined => (typeof field === "string" ? resolve(field.startsWith(".") ? field : `./${field}`, `${folder}/package.json`) : undefined);
  const { browser } = content;
  return fileFor([isRecord(browser) ? browser["."] : browser, ...FIELDS.map((name) => content[name])].find((field) => typeof field === "string"));
};

/** Applies `"browser": { "./node.js": "./browser.js" }`. */
const replaceFile = (found: ts.ResolvedModuleFull, folder: string, options: ts.CompilerOptions, host: ts.ModuleResolutionHost, resolve: Resolve): ts.ResolvedModuleFull => {
  const { browser } = readPackage(folder, options, host) ?? {};
  if (!isRecord(browser)) return found;
  const path = `.${found.resolvedFileName.slice(folder.length)}`;
  const names = [path, path.slice(2), path.replace(/\.[cm]?js$/, ""), path.replace(/\/index\.[cm]?js$/, "")];
  const key = names.find((name) => Object.hasOwn(browser, name));
  const other = key === undefined ? undefined : browser[key];
  if (other === false) return emptyIn(folder);
  return (typeof other === "string" && resolve(other.startsWith(".") ? other : `./${other}`, `${folder}/package.json`)) || found;
};
