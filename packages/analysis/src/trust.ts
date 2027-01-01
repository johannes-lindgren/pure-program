import { existsSync, readFileSync, statSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, isAbsolute, join, relative, resolve } from "node:path";
import { EFFECTS, isKnown, isNamed, type Effect } from "@pure-program/core/effects";
import ts from "@pure-program/typescript";
import { isOfPlatform, mistakeInGlobal, DEFAULT_NAMES } from "./catalog.js";
import { changesOf, EffectsInFiles, foldersOfEffects, readEffectFolder, readLibraryFile } from "./effect-folder.js";
import { readConfigFile, readRunOptions, rootOf, withoutPlatform } from "./config.js";
import { isPlatformName, type PlatformNames } from "./platform-names.js";
import { differenceOf, isLikePlatform, type Platform } from "./platforms.js";
import { hasLimitIn, isMade, isRecord, parseGlobalEffects, parseLibraryEffects, versionsOf, type DeclaredEffect, type PackageEffects, type FunctionEffects, type ParameterEffects, type ValueEffects, type GlobalEffects, type PlatformEffects, type Libraries, type VersionedEffects } from "./effects.js";
import { bodyOf } from "./syntax.js";

/**
 * Functions of packages, by package name. `"*"` stands for everything in the
 * package. A method can be written as `Class.method` or `method`, and a class
 * stands for its constructor.
 *
 * For a function in the project itself, use the path of its file instead:
 * `{ "src/memo.ts": ["memo"] }`. That is from the folder of `pure-program.config.ts`,
 * or in the settings of ESLint, from the folder that it runs in.
 */
export type FunctionList = Readonly<Record<string, "*" | readonly string[]>>;

/** In `pure-program.config.ts`, or under the key `"pure-program"` in the `settings` of an ESLint config. */
export interface PuritySettings {
  /** What the functions do that your code calls, but that are not part of it. */
  effects?: Effects;
  /** How to recognize values of which changes are tracked. */
  reactive?: {
    /** Types of such values. */
    types?: FunctionList;
    /** Functions that read such a value and do nothing else. */
    functions?: FunctionList;
  };
  /** Types of objects that can change at any time, such as refs in React. */
  mutable?: FunctionList;
  /**
   * Trust that hooks of other packages follow the rules of React: rendering a
   * component that uses them has no side effects, and they call their callbacks later.
   */
  react?: boolean;
  /**
   * The import path of the module with the function `jsx` that JSX stands for, such
   * as `react/jsx-runtime`. `<Profile name="Ada" />` is then the same as the call
   * `jsx(Profile, { name: "Ada" })`, and `effects` says what that does. Without
   * this, JSX does nothing by itself.
   */
  jsx?: string;
  /**
   * How many milliseconds the analysis may take for each file that is linted,
   * 10,000 if not set. After that, what is not known yet is reported as such.
   */
  timeLimit?: number;
  /**
   * Whether to look at npm packages as they are in production. That is so if not
   * set: code that only runs if `process.env.NODE_ENV` is not `"production"` is
   * left out, as bundlers do. With `false`, it counts too.
   */
  productionOnly?: boolean;
  /**
   * What the content mappers in your `tsconfig.json` do not tell, by package.
   * They make TypeScript from other files, such as those of a framework, so that
   * `pure-program check` can read them.
   */
  contentMappers?: Readonly<Record<string, ContentMapper>>;
}

/** The setting `effects`. */
export interface Effects {
  /**
   * What your code runs on, such as `browser`. This is required. It lists the
   * functions that are there, and says which build of a package counts. Others are
   * unknown. For a platform of your own, copy one and change it. If parts of your
   * code run on something else, name the `tsconfig.json` of each:
   * `{ "tsconfig.worker.json": cloudflare }`.
   */
  platform?: Platform | Readonly<Record<string, Platform>>;
  /**
   * What global functions do, by name. An entry for one of the platform, such as
   * `Math.random`, replaces the effects that it has by default. You can also describe
   * others that your code declares, such as `analytics.track`.
   */
  globals?: GlobalEffects;
  /**
   * What libraries do, by import path:
   * `{ dayjs: { functions: { "Dayjs.add": { effects: [] } } } }`.
   *
   * It can also be the folder that `pure-program generate` writes, as a path from
   * the folder of the config or as the name of a package, such as `"@repo/effects"`.
   * Of that, only the files of libraries that your code uses are read. The path of
   * a `.json` file with declarations by import path works too, and so does a list, in
   * which a later item goes before those that come before it:
   * `["@repo/effects", { dayjs: { functions: { "Dayjs.add": { effects: [] } } } }]`.
   */
  packages?: PackageEffects | string | readonly (PackageEffects | string)[];
}

export interface ContentMapper {
  /** The files that need it, such as `.vue`. If there are some that nothing reads, that is an error. */
  extensions?: readonly string[];
  /**
   * Finds the code in a file that does not run when the file is imported, but each
   * time that it is used. If the expression has a group, only the first group is
   * that code. Without this, all code counts as running on import.
   */
  notOnImport?: RegExp;
  /** Finds comments that only the mapper understands, and that turn off type errors. They get the error `no-ts-comment`. */
  hidesErrors?: RegExp;
}

/** A platform, as what differs from the lists that the analysis has itself. */
export interface ParsedPlatform {
  /** Which of those lists count. */
  names: PlatformNames;
  /** Like those of the settings, which go before these. */
  globals: PlatformEffects;
  effects: readonly Libraries[];
}

/** Settings from every source together, with full paths. */
export interface ParsedSettings extends Omit<PuritySettings, "effects"> {
  /** For a config with one for each `tsconfig.json`, those have full paths. */
  platform?: ParsedPlatform | Readonly<Record<string, ParsedPlatform>>;
  /** Those of each source, with the ones that count most last. */
  effects?: readonly Libraries[];
  /** Those of the platform by name, from all sources together. Others are in `effects`, under `GLOBALS`. */
  globals?: PlatformEffects;
}

export interface Settings extends ParsedSettings {
  /** The folder of the repository. */
  root: string;
}

/** What `effects` has functions under that are not from a module. No import path can be like this. */
export const GLOBALS = "declare global";

const known = new WeakMap<object, { cwd: string; file: unknown; files: readonly string[]; changed: string; settings: Settings }>();

/**
 * Adds the settings of ESLint to those in the config file. Each rule asks for
 * the settings of each file, and those are mostly the same object.
 */
export const readSettings = (all: Readonly<Record<string, unknown>>, cwd: string): Settings => {
  const file = readConfigFile(cwd);
  const last = known.get(all);
  if (last?.cwd === cwd && last.file === file && last.changed === changesOf(last.files) && !effectsInFilesOf(last.settings).some(({ isOutdated }) => isOutdated)) return last.settings;
  const { value } = splitLinterSettings(all);
  const own = parseSettings(value, `settings["pure-program"]`, cwd);
  const settings: Settings = { ...combine(file, own), root: rootOf(cwd) };
  if (!settings.platform) throw new Error(withoutPlatform(cwd));
  const names = namesIn(settings);
  // Otherwise, a typing error would only show as an error about something else.
  const allowed = parametersIn(settings).flatMap(({ effects = [] }) => effects);
  const mistake = names.check((named) => {
    const effect = allowed.find((effect) => typeof effect === "string" && !isKnown(effect) && !named.has(effect));
    return effect && `An entry in \`effects\` allows a callback to have the effect "${effect as string}", but nothing in the settings has it. These exist: ${[...EFFECTS, ...named].join(", ")}`;
  });
  if (mistake !== undefined) throw new Error(mistake);
  const files = [...effectFilesIn(all["pure-program"], cwd), ...(own.effects ?? []).flatMap(foldersOfEffects)];
  known.set(all, { cwd, file, files, changed: changesOf(files), settings });
  return settings;
};

/** Those of one project. */
export interface ProjectSettings extends Omit<Settings, "platform"> {
  platform?: PlatformNames;
}

/** The settings for the project of a `tsconfig.json`, which can have platforms of its own. */
export const settingsFor = (settings: Settings, configFile: string | undefined): ProjectSettings => {
  const { platform, ...others } = settings;
  if (platform === undefined) return others;
  if (isForAll(platform)) return withPlatform(others, platform);
  const own = configFile === undefined ? undefined : platform[configFile.replaceAll("\\", "/")];
  if (!own) throw new Error(`\`effects.platform\` in the config says nothing about ${configFile === undefined ? "a project without a tsconfig.json" : relative(settings.root, configFile).replaceAll("\\", "/")}`);
  return withPlatform(others, own);
};

/** What the rest of the settings says goes before what the platform says. */
const withPlatform = ({ effects = [], globals, ...others }: Omit<Settings, "platform">, platform: ParsedPlatform): ProjectSettings => ({
  ...others,
  platform: platform.names,
  effects: [...platform.effects, ...effects],
  globals: { ...platform.globals, ...globals },
});

const isForAll = (platform: NonNullable<ParsedSettings["platform"]>): platform is ParsedPlatform => Array.isArray(platform.names);

const platformsOf = ({ platform }: ParsedSettings): readonly ParsedPlatform[] => (platform === undefined ? [] : isForAll(platform) ? [platform] : Object.values(platform));

/** What is no setting of the analysis, and the rest. */
const splitLinterSettings = (all: Readonly<Record<string, unknown>>): { value: unknown; runExternalCode: unknown } => {
  const settings = all["pure-program"];
  if (!isRecord(settings)) return { value: settings, runExternalCode: undefined };
  const { runExternalCode, ...value } = settings;
  return { value, runExternalCode };
};

/** Whether ESLint may let TypeScript start the content mappers of the project, which runs code of packages. */
export const mayRunExternalCode = (all: Readonly<Record<string, unknown>>, cwd: string): boolean => {
  const { runExternalCode = readRunOptions(cwd).runExternalCode ?? false } = splitLinterSettings(all);
  if (typeof runExternalCode !== "boolean") throw new Error('settings["pure-program"].runExternalCode must be true or false');
  return runExternalCode;
};

/** Adds settings to others. What a person wrote about a library goes before what was made, wherever it comes from, so `effects` stay apart. */
export const combine = ({ effects: first = [], platform: before, ...others }: ParsedSettings, { effects: second = [], platform = before, ...own }: ParsedSettings): ParsedSettings => ({
  ...(merge(others, own) as ParsedSettings),
  effects: [...first, ...second],
  // A platform says everything itself, so that nothing of another one is added to it.
  ...(platform && { platform: before && !isForAll(before) && !isForAll(platform) ? { ...before, ...platform } : platform }),
});

/** Combines settings as ESLint does: a list replaces another one, but objects are added together. */
const merge = (first: unknown, second: unknown): unknown => {
  if (second === undefined) return first;
  if (!isRecord(first) || !isRecord(second) || isRegExp(second)) return second;
  const keys = new Set([...Object.keys(first), ...Object.keys(second)]);
  return Object.fromEntries([...keys].map((key) => [key, merge(first[key], second[key])]));
};

/** The names of effects. The files of libraries can have more, but hardly ever do, so they are only read for a name that nothing else has. */
export interface EffectNames {
  /** Looks for a mistake, which has to be one with all names there are. */
  check<Mistake>(find: (names: ReadonlySet<string>) => Mistake | undefined): Mistake | undefined;
}

/** All names that effects have: those of the built-ins, and those in the settings. What a callback may do does not add a name. */
export const namesIn = (settings: ParsedSettings): EffectNames => {
  const names = namesOfSettings.get(settings) ?? createNames(settings);
  namesOfSettings.set(settings, names);
  return names;
};

const namesOfSettings = new WeakMap<ParsedSettings, EffectNames>();

const createNames = (settings: ParsedSettings): EffectNames => {
  const known = findNames(settings);
  const inFiles = effectsInFilesOf(settings).flatMap(({ files }) => files);
  let all: ReadonlySet<string> | undefined;
  return {
    check: (find) => {
      const mistake = find(known);
      if (mistake === undefined || inFiles.length === 0) return mistake;
      all ??= new Set([...known, ...inFiles.flatMap(namesInFile)]);
      return find(all);
    },
  };
};

const namesInFile = (fileName: string): readonly string[] => {
  try {
    return [...findNames({ effects: [{ "": readLibraryFile(fileName) }] })];
  } catch {
    // A mistake in it is reported where it is used.
    return [];
  }
};

/** The libraries that have files of their own, which are not read before something needs them. */
export const effectsInFilesOf = (settings: ParsedSettings): readonly EffectsInFiles[] => {
  const known = inFilesOfSettings.get(settings) ?? (settings.effects ?? []).flatMap((layer) => Object.values(layer)).filter((library) => library instanceof EffectsInFiles);
  inFilesOfSettings.set(settings, known);
  return known;
};

const inFilesOfSettings = new WeakMap<ParsedSettings, readonly EffectsInFiles[]>();

/** Without what is in files of libraries. */
const findNames = (settings: ParsedSettings): ReadonlySet<string> => {
  const { effects = [], globals = {} } = settings;
  const platforms = platformsOf(settings);
  const limits = new Set<unknown>(parametersIn(settings));
  const names = new Set<string>(Object.values(DEFAULT_NAMES));
  const visit = (value: unknown): void => {
    if (Array.isArray(value)) value.forEach(visit);
    if (!isRecord(value) || value instanceof EffectsInFiles) return;
    for (const [key, item] of Object.entries(value)) {
      if (key === "effects" && limits.has(value)) continue;
      if (key === "effects" && Array.isArray(item)) for (const effect of (item as DeclaredEffect[]).filter((effect): effect is Effect => typeof effect === "string" && isNamed(effect))) names.add(effect);
      else visit(item);
    }
  };
  for (const all of [...effects, globals, ...platforms.flatMap((platform) => [...platform.effects, platform.globals])]) visit(all);
  return names;
};

/** Without what is in files of libraries. */
const parametersIn = (settings: ParsedSettings): readonly ParameterEffects[] => {
  const known = parametersOfSettings.get(settings) ?? findParameters(settings);
  parametersOfSettings.set(settings, known);
  return known;
};

const parametersOfSettings = new WeakMap<ParsedSettings, readonly ParameterEffects[]>();

const findParameters = (settings: ParsedSettings): readonly ParameterEffects[] =>
  [...platformsOf(settings).flatMap(({ effects }) => effects), ...(settings.effects ?? [])]
    .flatMap((libraries) => Object.values(libraries))
    .flatMap((library) => (library instanceof EffectsInFiles ? [] : versionsOf(library)))
    .flatMap(({ functions = {} }) => Object.values(functions))
    .flatMap(parametersOf);

/** Everything that is said about functions that are passed, also deeper inside. */
const parametersOf = ({ params = {}, returns }: Partial<FunctionEffects>): readonly ParameterEffects[] => [
  ...(Object.values(params) as ParameterEffects[]).flatMap(withInner),
  ...(returns === undefined ? [] : parametersOfValue(returns)),
];

const parametersOfValue = (value: ValueEffects): readonly ParameterEffects[] =>
  typeof value === "object" ? [...parametersOf(value), ...Object.values(value.inside ?? {}).flatMap(parametersOfValue)] : [];

const withInner = (parameter: ParameterEffects): readonly ParameterEffects[] => [
  parameter,
  ...(Object.values(parameter.params ?? {}) as ValueEffects[]).flatMap(parametersOfValue),
  ...(parameter.returns ? withInner(parameter.returns) : []),
  ...Object.values(parameter.inside ?? {}).flatMap(withInner),
];

/** Whether some callback may only have some effects, or whether that is not known. */
export const hasLimit = (settings: ParsedSettings): boolean => effectsInFilesOf(settings).length > 0 || parametersIn(settings).some(({ effects, promise }) => effects !== undefined || promise !== undefined);

/** Whether that goes for functions that are inside of something that is passed, or for promises. */
export const hasLimitInside = (settings: ParsedSettings): boolean => {
  if (effectsInFilesOf(settings).length > 0) return true;
  const all = parametersIn(settings);
  // What a function returns is not something that a call passes.
  const returned = new Set(all.flatMap(({ returns }) => (returns ? withInner(returns) : [])));
  return all.some((parameter) => !returned.has(parameter) && (parameter.promise !== undefined || Object.values(parameter.inside ?? {}).some(hasLimitIn)));
};

const listOfPackages = (packages: unknown): readonly unknown[] => (packages === undefined ? [] : Array.isArray(packages) ? packages : [packages]);

const isFilePath = (item: string): boolean => /\.(?:json|d\.pts)$/.test(item);

const namedIn = (settings: unknown): readonly string[] =>
  isRecord(settings) && isRecord(settings.effects) ? listOfPackages(settings.effects.packages).filter((item) => typeof item === "string") : [];

/** The full paths of the files that settings name. */
export const effectFilesIn = (settings: unknown, folder: string): string[] =>
  namedIn(settings).filter(isFilePath).map((item) => resolve(folder, item));

/** The full paths of the folders with effects that settings name, without packages that are not installed. */
export const effectFoldersIn = (settings: unknown, folder: string): string[] =>
  namedIn(settings).filter((item) => !isFilePath(item)).flatMap((item) => effectFolderAt(item, folder) ?? []);

/** Where a folder is, by its path or the name of a package, which Node.js finds. */
const effectFolderAt = (name: string, folder: string): string | undefined => {
  if (name.startsWith(".") || isAbsolute(name)) return resolve(folder, name);
  const [, packageName = name, path = ""] = /^((?:@[^/]+\/)?[^/]+)\/?(.*)$/.exec(name) ?? [];
  const { resolve: find } = createRequire(join(folder, "_"));
  try {
    return join(dirname(find(`${packageName}/package.json`)), path);
  } catch {
    // The `exports` of a package can leave that file out.
    const found = find.paths(packageName)?.map((place) => join(place, packageName)).find((place) => existsSync(place));
    return found && join(found, path);
  }
};

/** Throws an error if there is a mistake in declarations. */
export const checkEffects = (packages: PackageEffects, source: string, folder: string): void => {
  parseSettings({ effects: { packages } }, source, folder);
};

/** Checks settings, where `source` is what to call them in an error, and `folder` is where paths start. */
export const parseSettings = (value: unknown = {}, source: string, folder: string): ParsedSettings => {
  const fail = (message: string): never => {
    throw new Error(`${source}${message}`);
  };
  const rejectOthers = (others: Record<string, unknown>, path: string): void => {
    const [unknown] = Object.keys(others);
    if (unknown !== undefined) fail(`${path} has no option "${unknown}"`);
  };
  const readList = (value: unknown, path: string): FunctionList => {
    if (!isRecord(value) || !Object.values(value).every((names) => names === "*" || isStringArray(names))) {
      return fail(`.${path} must give "*" or a list of names for each package`);
    }
    return withFullPaths(value as FunctionList, path);
  };
  const withFullPaths = <T>(all: Readonly<Record<string, T>>, path: string): Readonly<Record<string, T>> =>
    Object.fromEntries(
      Object.entries(all).map(([key, item]) => {
        if (key.includes("*") || !isFile(key, folder)) return [key, item];
        const fileName = resolve(folder, key);
        // Otherwise, the function would be trusted again if someone adds a file with that name.
        if (!existsSync(fileName)) fail(`.${path} lists the file "${key}", which does not exist`);
        return [fileName.replaceAll("\\", "/"), item];
      }),
    );
  const readFile = (path: string): PackageEffects => {
    if (path.endsWith(".d.pts")) fail(`.effects.packages names the file "${path}", but a .d.pts file is only for people to read. Name the .json file that it was made from`);
    const fileName = resolve(folder, path);
    if (!existsSync(fileName)) fail(`.effects.packages names the file "${path}", which does not exist`);
    const text = readFileSync(fileName, "utf8").replace(/^\uFEFF/, "");
    try {
      return JSON.parse(text) as PackageEffects;
    } catch (error) {
      throw new Error(`${path} cannot be read: ${(error as Error).message}`);
    }
  };
  const readFolder = (name: string): Libraries => {
    const path = effectFolderAt(name, folder);
    if (path === undefined) return fail(`.effects.packages names the package "${name}", which is not installed. The path of a folder starts with "./"`);
    const found = statSync(path, { throwIfNoEntry: false });
    if (!found) fail(`.effects.packages names the folder "${name}", which does not exist`);
    if (!found?.isDirectory()) fail(`.effects.packages names the file "${name}", but only a folder or a .json file can be named. Import another one instead`);
    return readEffectFolder(path);
  };
  const readLibraries = (value: Record<string, unknown>, where: string): Libraries => {
    const read = (library: unknown, name: string): VersionedEffects | false => {
      if (library === false) return false;
      if (!Array.isArray(library)) return parseLibraryEffects(library, name);
      const versions = library.map((version, index) => parseLibraryEffects(version, `${name}[${index}]`));
      // One that was made in an old way does not say more than that.
      if (versions.length === 0 || versions.some((one) => one.version === undefined && !isMade(one))) throw new Error(`${name} is a list, so it needs the versions of the library, each with its \`version\``);
      return versions;
    };
    const entries = Object.entries(value).map(([key, library]) => [key, read(library, `${where}["${key}"]`)] as const);
    const isOfPerson = ([, library]: (typeof entries)[number]): boolean => library === false || !versionsOf(library).every(isMade);
    // What was made is about a library, also if its path looks like a file.
    return { ...Object.fromEntries(entries.filter((entry) => !isOfPerson(entry))), ...withFullPaths(Object.fromEntries(entries.filter(isOfPerson)), "effects.packages") };
  };
  /** Those of the platform have effects of their own already. For others, an entry is all that is known. */
  const readGlobals = (value: unknown, path = ".effects.globals"): { ofPlatform: PlatformEffects; others: Libraries } => {
    if (value !== undefined && !isRecord(value)) return fail(`${path} must give the effects of functions by name`);
    const where = `${source}${path}`;
    const entries = Object.entries(value ?? {});
    if (entries.some(([name]) => name === "*")) return fail(`${path} must name each function`);
    const isOther = ([name]: (typeof entries)[number]): boolean => !isOfPlatform(name);
    const ofPlatform = parseGlobalEffects(Object.fromEntries(entries.filter((entry) => !isOther(entry))), where);
    for (const name of Object.keys(ofPlatform)) {
      const mistake = mistakeInGlobal(name);
      if (mistake !== undefined) fail(`${path}: ${mistake}`);
    }
    const functions = Object.fromEntries(entries.filter(isOther));
    return { ofPlatform, others: Object.keys(functions).length === 0 ? {} : { [GLOBALS]: parseLibraryEffects({ functions }, where) } };
  };

  const readPlatform = (value: Readonly<Record<string, unknown>>, path: string): ParsedPlatform => {
    const { build, globals, packages, ...others } = value;
    rejectOthers(others, path);
    if (!isPlatformName(build)) return fail(`${path}.build must be "browser", "node" or "cloudflare"`);
    if (!isRecord(globals)) return fail(`${path}.globals must give the effects of functions by name`);
    if (!isRecord(packages)) return fail(`${path}.packages must give a declaration for each import path`);
    // This finds mistakes in all of it, also in what is the same as in the lists.
    readGlobals(globals, `${path}.globals`);
    const libraries = readLibraries(packages, `${source}${path}.packages`);
    const difference = differenceOf(build, globals as GlobalEffects, libraries);
    const { ofPlatform, others: own } = readGlobals(difference.globals, `${path}.globals`);
    return { names: difference.names, globals: { ...difference.changed, ...ofPlatform }, effects: [difference.packages, own].filter((layer) => Object.keys(layer).length > 0) };
  };
  const readPlatforms = (value: unknown): NonNullable<ParsedSettings["platform"]> => {
    const read = (item: unknown, path: string): ParsedPlatform => {
      if (isLikePlatform(item)) return readPlatform(item, path);
      if (Array.isArray(item)) return fail(`${path} cannot be a list. Put the functions of several platforms in one: { ...node, globals: { ...browser.globals, ...node.globals }, packages: { ...browser.packages, ...node.packages } }`);
      return fail(`${path} must be \`browser\`, \`node\` or \`cloudflare\`, which you import from "pure-program", or a platform of your own with \`build\`, \`globals\` and \`packages\``);
    };
    const path = ".effects.platform";
    if (isLikePlatform(value) || !isRecord(value) || Object.keys(value).length === 0) return read(value, path);
    return Object.fromEntries(
      Object.entries(value).map(([key, item]) => {
        const fileName = resolve(folder, key);
        if (!ts.sys.fileExists(fileName)) return fail(`${path}: there is no file ${key}`);
        return [fileName.replaceAll("\\", "/"), read(item, `${path}["${key}"]`)];
      }),
    );
  };

  if (!isRecord(value)) return fail(" must be an object");
  const { effects, reactive, mutable, react, jsx, timeLimit, productionOnly, contentMappers, ...others } = value;
  rejectOthers(others, "");
  if (effects !== undefined && !isRecord(effects)) return fail(".effects must be an object with `platform`, `globals` and `packages`");
  const { platform, globals, packages, ...otherEffects } = effects ?? {};
  rejectOthers(otherEffects, ".effects");
  const layers = listOfPackages(packages).map((item, index) => {
    if (typeof item === "string" && !isFilePath(item)) return readFolder(item);
    const all = typeof item === "string" ? readFile(item) : item;
    if (!isRecord(all)) return fail(".effects.packages must give a declaration for each import path, or name a folder or a .json file");
    // An editor uses `$schema` in a JSON file.
    const { $schema: _, ...libraries } = all;
    return readLibraries(libraries, typeof item === "string" ? item : `${source}.effects.packages${Array.isArray(packages) ? `[${index}]` : ""}`);
  });
  const { ofPlatform, others: otherGlobals } = readGlobals(globals);
  if (reactive !== undefined && !isRecord(reactive)) fail(".reactive must be an object");
  const { types, functions, ...otherReactive } = (reactive ?? {}) as Record<string, unknown>;
  rejectOthers(otherReactive, ".reactive");
  if (react !== undefined && typeof react !== "boolean") fail(".react must be true or false");
  if (jsx !== undefined && !(typeof jsx === "string" && jsx !== "")) fail(".jsx must be the import path of a module, such as `react/jsx-runtime`");
  if (productionOnly !== undefined && typeof productionOnly !== "boolean") fail(".productionOnly must be true or false");
  if (timeLimit !== undefined && !(typeof timeLimit === "number" && timeLimit >= 0)) fail(".timeLimit must be a number of milliseconds");
  if (contentMappers !== undefined && !isRecord(contentMappers)) fail(".contentMappers must be an object with the names of packages");
  for (const [name, mapper] of Object.entries((contentMappers ?? {}) as Record<string, unknown>)) {
    const where = `.contentMappers["${name}"]`;
    if (!isRecord(mapper)) return fail(`${where} must be an object`);
    const { extensions, notOnImport, hidesErrors, ...otherFacts } = mapper;
    rejectOthers(otherFacts, where);
    if (extensions !== undefined && !(isStringArray(extensions) && extensions.every((extension) => /^\.\w/.test(extension)))) fail(`${where}.extensions must be a list such as [".vue"]`);
    for (const [key, expression] of Object.entries({ notOnImport, hidesErrors })) {
      if (expression !== undefined && !isRegExp(expression)) fail(`${where}.${key} must be a regular expression`);
    }
  }
  const parsed: Record<keyof ParsedSettings, unknown> = {
    effects: [...layers, ...(GLOBALS in otherGlobals ? [otherGlobals] : [])],
    globals: globals === undefined ? undefined : ofPlatform,
    reactive: reactive && {
      ...(types !== undefined && { types: readList(types, "reactive.types") }),
      ...(functions !== undefined && { functions: readList(functions, "reactive.functions") }),
    },
    mutable: mutable && readList(mutable, "mutable"),
    react,
    jsx,
    timeLimit,
    productionOnly,
    platform: platform === undefined ? undefined : readPlatforms(platform),
    contentMappers,
  };
  return Object.fromEntries(Object.entries(parsed).filter(([, value]) => value !== undefined));
};

/**
 * Whether a key is a file of the project. An import path can end in `.js` too, as
 * in `dayjs/plugin/utc.js`, but then the project does not have such a folder.
 */
const isFile = (key: string, folder: string): boolean => {
  if (!key.includes("/") || !/\.[cm]?[jt]sx?$/.test(key) || /^@[^/]+\/[^/]+$/.test(key)) return false;
  return key.startsWith(".") || /\.[cm]?tsx?$/.test(key) || existsSync(resolve(folder, key.split("/")[0]!));
};

/** The config runs in another context, which has a `RegExp` of its own. */
const isRegExp = (value: unknown): boolean => Object.prototype.toString.call(value) === "[object RegExp]";

const isStringArray = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((item) => typeof item === "string");

/** Where a function or type is declared, and what it can be called there. */
export interface Place {
  fileName: string;
  /** For `declare module "fs"`, that is `fs`. */
  packageName?: string;
  names: readonly string[];
}

export const placeOf = (checker: ts.TypeChecker, symbol: ts.Symbol, isWanted: (fileName: string, packageName: string | undefined) => boolean = () => true): Place | undefined => {
  const [declaration] = symbol.declarations ?? [];
  if (!declaration) return undefined;
  const { fileName } = declaration.getSourceFile();
  // Something else can have the same name inside a function.
  if (ts.findAncestor(declaration.parent, (node) => ts.isFunctionLike(node) && bodyOf(node) !== undefined)) return undefined;
  const isInModule = ts.findAncestor(declaration, isNamedModule) !== undefined;
  const packageOfFile = packageOf(fileName);
  // Most symbols are from another package. This saves finding their full name.
  if (!isInModule && !isWanted(fileName, packageOfFile)) return undefined;

  // `"/path/to/file".Class.method`, or `"fs".readFileSync` for `declare module "fs"`.
  const [, module, name = ""] = /^(?:"(.*)"\.)?(.*)$/s.exec(checker.getFullyQualifiedName(symbol)) ?? [];
  // A relative name is a library that adds to its own module, as lodash does.
  const isAmbientModule = isInModule && module !== undefined && !module.startsWith(".");
  const packageName = isAmbientModule ? module.replace(/^node:/, "") : packageOfFile;
  // A default export is called `default`, but can have a name of its own.
  const ownName = ts.getNameOfDeclaration(declaration)?.getText();
  return { fileName, ...(packageName !== undefined && { packageName }), names: [name, ownName ?? name] };
};

export const isListed = (checker: ts.TypeChecker, symbol: ts.Symbol, functions: FunctionList): boolean => {
  const place = placeOf(checker, symbol, (...names) => names.some((name) => name !== undefined && Object.hasOwn(functions, name)));
  return place !== undefined && [place.fileName, place.packageName].some((name) => name !== undefined && listHas(functions, name, place.names));
};

/** The same for an import such as `import { computed } from "vue"`. */
export const isImportListed = (specifier: string, path: readonly string[], functions: FunctionList): boolean => {
  const [packageName] = /^(?:@[^/]+\/)?[^/]+/.exec(specifier) ?? [];
  return packageName !== undefined && listHas(functions, packageName, [path.join(".")]);
};

const listHas = (functions: FunctionList, packageName: string, names: readonly string[]): boolean => {
  if (!Object.hasOwn(functions, packageName)) return false;
  const listed = functions[packageName]!;
  return listed === "*" || listed.some((entry) => names.some((name) => name === entry || name.endsWith(`.${entry}`)));
};

const isNamedModule = (node: ts.Node): boolean => ts.isModuleDeclaration(node) && ts.isStringLiteral(node.name);

const packages = new Map<string, string | undefined>();

/** Name of the package that a file belongs to. For `@types/x`, that is `x`. */
export const packageOf = (fileName: string): string | undefined => {
  const directory = dirname(fileName);
  if (!packages.has(directory)) {
    const installed = /^.*\/node_modules\/((?:@[^/]+\/)?[^/]+)\//s.exec(fileName)?.[1];
    packages.set(directory, installed?.replace(/^@types\/(?:(.+)__)?/, (_, scope) => (scope ? `@${scope}/` : "")) ?? workspacePackageOf(directory));
  }
  return packages.get(directory);
};

/** Packages in a monorepo are linked, so their path does not tell the name. */
const workspacePackageOf = (directory: string): string | undefined => {
  const path = ts.findConfigFile(directory, ts.sys.fileExists, "package.json");
  if (!path) return undefined;
  const { config } = ts.readConfigFile(path, ts.sys.readFile);
  return config?.name;
};
