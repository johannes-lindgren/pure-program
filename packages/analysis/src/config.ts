/** Reads `pure-program.config.ts`, which the command and the ESLint plugin share. */
import { readFileSync, realpathSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { compileFunction } from "node:vm";
import ts from "@pure-program/typescript";
import { changesOf } from "./effect-folder.js";
import { isRecord } from "./effects.js";
import { isLikePlatform, namesOf } from "./platforms.js";
import { targetOf, type Target } from "./resolve.js";
import { combine, effectFilesIn, effectsInFilesOf, parseSettings, type Effects, type ParsedSettings, type PuritySettings } from "./trust.js";

/** Settings, and what goes for the whole run. */
export interface SharedConfig extends PuritySettings {
  /** Which rules `pure-program check` runs, and where. The ESLint plugin does not use it. */
  check?: unknown;
  /**
   * Whether TypeScript may run the packages that `contentMappers` in a `tsconfig.json` names.
   * This file is code that runs too, so allowing it here is no more of a risk.
   */
  runExternalCode?: boolean;
  /**
   * The folder where `pure-program check` keeps the effects of libraries that it worked out, from the folder of this file.
   * Without it, that is a cache in `node_modules`. Name another folder to commit the files. The ESLint plugin does not read them.
   */
  effectsFolder?: string;
}

export interface PureConfig extends SharedConfig {
  /** Settings to start from, such as those for React. The ones in the file itself are added to these. */
  extends?: readonly SharedConfig[];
}

const NAMES = ["pure-program.config.ts", "pure-program.config.js", "pure-program.config.mjs"];

/** Looks in a folder and those around it. */
export const findConfig = (folder: string): string | undefined => {
  for (const name of NAMES) {
    const found = ts.findConfigFile(folder, ts.sys.fileExists, name);
    if (found) return found;
  }
  return undefined;
};

interface Config {
  /** What it exports. */
  value: unknown;
  /** The files that it is made of, without those of installed packages. */
  files: readonly string[];
}

/** What the file says about a whole run. */
export interface RunOptions {
  /** As it is written there, since the checker looks for mistakes in it. */
  check?: unknown;
  runExternalCode?: boolean | undefined;
  /** The full path. */
  effectsFolder?: string | undefined;
}

interface ReadConfig {
  settings: ParsedSettings;
  run: RunOptions;
}

const NO_SETTINGS: ParsedSettings = {};
// `ts.ModuleKind` would load all of TypeScript 7.
const COMMON_JS: ts.ModuleKind.CommonJS = 1;
const ES2023: ts.ScriptTarget.ES2023 = 10;
const configs = new Map<string, { config: Config; changed: string; checked: number } & ReadConfig>();

/** Each rule asks for the settings of each file that is linted. */
const CHECK_EVERY = 100;

/** The settings in the file. An editor keeps the plugin running, so this notices when a file changes. */
export const readConfigFile = (folder: string): ParsedSettings => read(folder)?.settings ?? NO_SETTINGS;

export const readRunOptions = (folder: string): RunOptions => read(folder)?.run ?? {};

const read = (folder: string): ReadConfig | undefined => {
  const fileName = findConfig(folder);
  if (!fileName) return undefined;
  const known = configs.get(fileName);
  const now = Date.now();
  if (known) {
    if (now - known.checked < CHECK_EVERY) return known;
    known.checked = now;
    if (known.changed === changesOf(known.config.files) && !effectsInFilesOf(known.settings).some(({ isOutdated }) => isOutdated)) return known;
  }
  const { value, files } = loadConfig(fileName);
  const config = { value, files: [...files, ...partsOf(value).flatMap((part) => effectFilesIn(part, dirname(fileName)))] };
  const settings = parseConfig(config.value, fileName);
  const found = { config, changed: changesOf(config.files), checked: now, settings, run: runOptionsIn(value, fileName) };
  configs.set(fileName, found);
  return found;
};

/** What to start from, and then what is in the file itself. */
const configsIn = (value: unknown): unknown[] => {
  const { extends: bases, ...own } = isRecord(value) ? value : {};
  return [...(Array.isArray(bases) ? bases : []), own];
};

/** Only the settings of those. */
const partsOf = (value: unknown): unknown[] =>
  configsIn(value).map((config) => {
    if (!isRecord(config)) return config;
    const { check: _, runExternalCode: __, effectsFolder: ___, ...settings } = config;
    return settings;
  });

/** The last entry of `check` that is about a file counts, so those of the file itself come last. */
const runOptionsIn = (value: unknown, fileName: string): RunOptions => {
  const configs = configsIn(value).filter(isRecord);
  const checks = configs.flatMap(({ check }) => (check === undefined ? [] : [check]));
  if (checks.length > 1 && !checks.every(Array.isArray)) throw new Error(`${fileName}: check must be a list, also in what it extends`);
  const allowed = configs.map(({ runExternalCode }) => runExternalCode).filter((each) => each !== undefined);
  if (!allowed.every((each) => typeof each === "boolean")) throw new Error(`${fileName}: runExternalCode must be true or false`);
  const folders = configs.map(({ effectsFolder }) => effectsFolder).filter((each) => each !== undefined);
  if (!folders.every((each) => typeof each === "string" && each !== "")) throw new Error(`${fileName}: effectsFolder must be the path of a folder`);
  const folder = folders.at(-1) as string | undefined;
  return {
    check: checks.length > 1 ? checks.flat() : checks[0],
    runExternalCode: allowed.at(-1),
    ...(folder !== undefined && { effectsFolder: resolve(dirname(fileName), folder) }),
  };
};

const parseConfig = (value: unknown, fileName: string): ParsedSettings => {
  if (!isRecord(value)) throw new Error(`${fileName} must have a default export: export default defineConfig({ ... })`);
  if (value.extends !== undefined && !Array.isArray(value.extends)) throw new Error(`${fileName}: extends must be a list of settings`);
  const all = partsOf(value);
  const parts = all.map((part, index) => parseSettings(part, `${fileName}: ${index < all.length - 1 ? `extends[${index}]` : "the config"}`, dirname(fileName)));
  return parts.reduce(combine, NO_SETTINGS);
};

/** Nothing is assumed about what code runs on. */
export const withoutPlatform = (folder: string): string => {
  const fileName = findConfig(folder);
  const example = 'import { browser, defineConfig } from "pure-program";\n\nexport default defineConfig({ effects: { platform: browser } });';
  return `${fileName === undefined ? "There is no pure-program.config.ts, which has to say" : `${fileName} does not say under \`effects.platform\``} what your code runs on: \`browser\`, \`node\`, \`cloudflare\`, or a platform of your own. For example:\n\n${example}`;
};

/** What the command has to know, also if the config imports something that is not there yet or has a mistake. */
export const readForCommand = (folder: string): { fileName?: string; files: readonly string[]; target: Target } => {
  const fileName = findConfig(folder);
  if (!fileName) throw new Error(withoutPlatform(folder));
  const { value, files } = loadConfig(fileName, true);
  const parts = partsOf(value).filter(isRecord) as PuritySettings[];
  const { productionOnly } = Object.assign({}, ...parts) as PuritySettings;
  const platform = parts.map(({ effects }) => (isRecord(effects) ? (effects as Effects).platform : undefined)).findLast((each) => each !== undefined);
  // One file cannot be about several builds of a library, so those of the first project count.
  const first: unknown = isLikePlatform(platform) ? platform : Object.values(platform ?? {})[0];
  const names = isLikePlatform(first) ? namesOf(first) : undefined;
  if (!names) throw new Error(withoutPlatform(folder));
  const named = partsOf(value).flatMap((part) => effectFilesIn(part, dirname(fileName)));
  return { fileName, files: [...files, ...named], target: targetOf({ ...(productionOnly !== undefined && { productionOnly }), platform: names }) };
};

/**
 * Runs the file. ESLint does not wait for its rules, so this cannot use `import()`.
 * Not every version of Node.js can load TypeScript, and none do for a package that
 * is copied to `node_modules`. So this compiles the files itself, except the
 * JavaScript of installed packages. With `isPartial`, an import that fails is empty.
 */
export const loadConfig = (fileName: string, isPartial = false): Config => {
  const modules = new Map<string, { exports: Record<string, unknown> }>();
  const files: string[] = [];

  const load = (fileName: string): unknown => {
    const known = modules.get(fileName);
    if (known) return known.exports;
    const isInstalled = /[\\/]node_modules[\\/]/.test(fileName);
    const isScript = /\.[cm]?js$/.test(fileName);
    if (isInstalled && isScript) return createRequire(fileName)(fileName);
    if (!isInstalled) files.push(fileName);

    const module: { exports: Record<string, unknown> } = { exports: {} };
    // Files can import each other in a circle.
    modules.set(fileName, module);
    const text = readFileSync(fileName, "utf8");
    if (fileName.endsWith(".json")) {
      module.exports = JSON.parse(text);
      return module.exports;
    }
    const { outputText } = ts.transpileModule(text, {
      fileName,
      compilerOptions: { module: COMMON_JS, target: ES2023, esModuleInterop: true, allowJs: true },
    });
    // This does not exist in CommonJS. Node.js can load such a file, but would not notice later that it changed.
    const code = outputText.replace(/\bimport\.meta\b/g, "__importMeta");
    const meta = { url: pathToFileURL(fileName).href, filename: fileName, dirname: dirname(fileName), resolve: (specifier: string) => pathToFileURL(find(specifier, fileName)).href };
    const run = compileFunction(code, ["exports", "require", "module", "__filename", "__dirname", "__importMeta"], { filename: fileName });
    run(module.exports, (specifier: string) => tryImport(specifier, fileName), module, fileName, dirname(fileName), meta);
    return module.exports;
  };

  const tryImport = (specifier: string, fromFile: string): unknown => {
    try {
      return loadImport(specifier, fromFile);
    } catch (error) {
      if (isPartial) return {};
      throw error;
    }
  };

  const loadImport = (specifier: string, fromFile: string): unknown => {
    if (/^(pure-program$|@pure-program\/)/.test(specifier)) return createRequire(fromFile)(specifier);
    const found = find(specifier, fromFile);
    return /^(?:\/|[a-z]:)/i.test(found) ? load(found) : createRequire(fromFile)(found);
  };

  const { default: value } = load(realpathSync(fileName)) as { default?: unknown };
  return { value, files };
};

/** The path of a module, or the name of one that comes with Node.js. */
const find = (specifier: string, fromFile: string): string => {
  try {
    return createRequire(fromFile).resolve(specifier);
  } catch (error) {
    // TypeScript also finds `./effects` and `./effects.js` if that is `effects.ts`. It looks for these two first.
    if (/^\.\.?\//.test(specifier)) {
      const path = resolve(dirname(fromFile), specifier);
      const first = [`${path}.ts`, path.replace(/\.js$/, ".ts")].find((name) => ts.sys.fileExists(name));
      if (first) return first;
    }
    const options: ts.CompilerOptions = { module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler, resolveJsonModule: true, allowJs: true };
    const found = ts.resolveModuleName(specifier, fromFile, options, ts.sys).resolvedModule?.resolvedFileName;
    if (found === undefined || /\.d\.[cm]?ts$/.test(found)) throw error;
    return resolve(found);
  }
};

const roots = new Map<string, string>();

/** The folder of the whole repository: that of the workspace, or else of the config file or the package. */
export const rootOf = (folder: string): string => {
  let root = roots.get(folder);
  if (root === undefined) {
    const file =
      ts.findConfigFile(folder, ts.sys.fileExists, "pnpm-workspace.yaml") ??
      findWorkspace(folder) ??
      findConfig(folder) ??
      ts.findConfigFile(folder, ts.sys.fileExists, "package.json");
    root = (file === undefined ? folder : dirname(file)).replaceAll("\\", "/");
    roots.set(folder, root);
  }
  return root;
};

/** The `package.json` that lists the packages of a workspace. */
const findWorkspace = (folder: string): string | undefined => {
  const found = ts.findConfigFile(folder, ts.sys.fileExists, "package.json");
  if (!found) return undefined;
  return hasWorkspaces(found) ? found : findWorkspace(resolve(dirname(found), ".."));
};

const hasWorkspaces = (fileName: string): boolean => {
  try {
    const content: unknown = JSON.parse(ts.sys.readFile(fileName) ?? "");
    return isRecord(content) && Boolean(content["workspaces"]);
  } catch {
    return false;
  }
};
