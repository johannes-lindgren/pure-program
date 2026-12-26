import { existsSync, readFileSync } from "node:fs";
import { dirname, relative, resolve } from "node:path";
import { EFFECTS, isKnown, isNamed, type Effect } from "@pure-program/core/effects";
import ts from "@pure-program/typescript";
import { mistakeInGlobal, DEFAULT_NAMES } from "./catalog.js";
import { changesOf, readConfigFile, readRunOptions, rootOf, withoutEnvironment } from "./config.js";
import { environmentsIn, type EnvironmentNames, type Environments } from "./environments.js";
import { hasLimitIn, isMade, isRecord, parseGlobalEffects, parseLibraryEffects, versionsOf, type DeclaredEffect, type Effects, type FunctionEffects, type ParameterEffects, type ValueEffects, type GlobalEffects, type Libraries } from "./effects.js";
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
  /**
   * What libraries do, by import path. Most of it comes from an effects package,
   * which `pure-program generate` writes, and the rest is what you take on trust:
   * `{ ...effects, dayjs: { functions: { "Dayjs.add": { effects: [] } } } }`. Under
   * `globals`, it has what JavaScript itself does.
   *
   * It can also be the path of a `.json` file, from the folder of the config,
   * or a list of paths and objects, in which a later one goes before those
   * that come before it: `[effects, "./effects/react.json"]`.
   */
  effects?: Effects | string | readonly (Effects | string)[];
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
   * What your code runs on, such as `browser`. This is required. Functions of other
   * environments are unknown. It also decides which build of a package counts, for
   * which the first one in a list goes. If parts of your code run on something else,
   * name the `tsconfig.json` of each: `{ "tsconfig.worker.json": cloudflare }`.
   */
  environment?: Environments | Readonly<Record<string, Environments>>;
  /**
   * What the content mappers in your `tsconfig.json` do not tell, by package.
   * They make TypeScript from other files, such as those of a framework, so that
   * `pure-program check` can read them.
   */
  contentMappers?: Readonly<Record<string, ContentMapper>>;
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

/** Settings from every source together, with full paths. */
export interface ParsedSettings extends Omit<PuritySettings, "effects" | "environment"> {
  /** For a config with one for each `tsconfig.json`, those have full paths. */
  environment?: EnvironmentNames | Readonly<Record<string, EnvironmentNames>>;
  /** Those of each source, with the ones that count most last. */
  effects?: readonly Libraries[];
  /** By name, those of all sources together. */
  globals?: GlobalEffects;
}

export interface Settings extends ParsedSettings {
  /** The folder of the repository. */
  root: string;
}

const known = new WeakMap<object, { cwd: string; file: unknown; changed: string; settings: Settings }>();

/**
 * Adds the settings of ESLint to those in the config file. Each rule asks for
 * the settings of each file, and those are mostly the same object.
 */
export const readSettings = (all: Readonly<Record<string, unknown>>, cwd: string): Settings => {
  const file = readConfigFile(cwd);
  const last = known.get(all);
  const changed = changesOf(effectFilesIn(all["pure-program"], cwd));
  if (last?.cwd === cwd && last.file === file && last.changed === changed) return last.settings;
  const { value } = splitLinterSettings(all);
  const own = parseSettings(value, `settings["pure-program"]`, cwd);
  const settings: Settings = { ...combine(file, own), root: rootOf(cwd) };
  if (!settings.environment) throw new Error(withoutEnvironment(cwd));
  const names = namesIn(settings);
  // Otherwise, a typing error would only show as an error about something else.
  for (const effect of parametersIn(settings).flatMap(({ effects = [] }) => effects)) {
    if (typeof effect === "string" && !isKnown(effect) && !names.has(effect)) throw new Error(`An entry in \`effects\` allows a callback to have the effect "${effect}", but nothing in the settings has it. These exist: ${[...EFFECTS, ...names].join(", ")}`);
  }
  known.set(all, { cwd, file, changed, settings });
  return settings;
};

/** Those of one project. */
export interface ProjectSettings extends Settings {
  environment?: EnvironmentNames;
}

/** The settings for the project of a `tsconfig.json`, which can have environments of its own. */
export const settingsFor = (settings: Settings, configFile: string | undefined): ProjectSettings => {
  const { environment, ...others } = settings;
  if (environment === undefined) return others;
  if (isForAll(environment)) return { ...others, environment };
  const own = configFile === undefined ? undefined : environment[configFile.replaceAll("\\", "/")];
  if (!own) throw new Error(`\`environment\` in the config says nothing about ${configFile === undefined ? "a project without a tsconfig.json" : relative(settings.root, configFile).replaceAll("\\", "/")}`);
  return { ...others, environment: own };
};

const isForAll = (environment: NonNullable<ParsedSettings["environment"]>): environment is EnvironmentNames => Array.isArray(environment);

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
export const combine = ({ effects: first = [], ...others }: ParsedSettings, { effects: second = [], ...own }: ParsedSettings): ParsedSettings => ({
  ...(merge(others, own) as ParsedSettings),
  effects: [...first, ...second],
});

/** Combines settings as ESLint does: a list replaces another one, but objects are added together. */
const merge = (first: unknown, second: unknown): unknown => {
  if (second === undefined) return first;
  if (!isRecord(first) || !isRecord(second) || isRegExp(second)) return second;
  const keys = new Set([...Object.keys(first), ...Object.keys(second)]);
  return Object.fromEntries([...keys].map((key) => [key, merge(first[key], second[key])]));
};

/** All names that effects have: those of the built-ins, and those in the settings. What a callback may do does not add a name. */
export const namesIn = (settings: ParsedSettings): ReadonlySet<string> => {
  const names = namesOfSettings.get(settings) ?? findNames(settings);
  namesOfSettings.set(settings, names);
  return names;
};

const namesOfSettings = new WeakMap<ParsedSettings, ReadonlySet<string>>();

const findNames = (settings: ParsedSettings): ReadonlySet<string> => {
  const { effects = [], globals = {} } = settings;
  const limits = new Set<unknown>(parametersIn(settings));
  const names = new Set<string>(Object.values(DEFAULT_NAMES));
  const visit = (value: unknown): void => {
    if (Array.isArray(value)) value.forEach(visit);
    if (!isRecord(value)) return;
    for (const [key, item] of Object.entries(value)) {
      if (key === "effects" && limits.has(value)) continue;
      if (key === "effects" && Array.isArray(item)) for (const effect of (item as DeclaredEffect[]).filter((effect): effect is Effect => typeof effect === "string" && isNamed(effect))) names.add(effect);
      else visit(item);
    }
  };
  for (const all of [...effects, globals]) visit(all);
  return names;
};

const parametersIn = (settings: ParsedSettings): readonly ParameterEffects[] => {
  const known = parametersOfSettings.get(settings) ?? findParameters(settings);
  parametersOfSettings.set(settings, known);
  return known;
};

const parametersOfSettings = new WeakMap<ParsedSettings, readonly ParameterEffects[]>();

const findParameters = ({ effects = [] }: ParsedSettings): readonly ParameterEffects[] =>
  effects
    .flatMap((libraries) => Object.values(libraries))
    .flatMap(versionsOf)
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

/** Whether some callback may only have some effects. */
export const hasLimit = (settings: ParsedSettings): boolean => parametersIn(settings).some(({ effects, promise }) => effects !== undefined || promise !== undefined);

/** Whether that goes for functions that are inside of something that is passed, or for promises. */
export const hasLimitInside = (settings: ParsedSettings): boolean => {
  const all = parametersIn(settings);
  // What a function returns is not something that a call passes.
  const returned = new Set(all.flatMap(({ returns }) => (returns ? withInner(returns) : [])));
  return all.some((parameter) => !returned.has(parameter) && (parameter.promise !== undefined || Object.values(parameter.inside ?? {}).some(hasLimitIn)));
};

const listOfEffects = (effects: unknown): readonly unknown[] => (effects === undefined ? [] : Array.isArray(effects) ? effects : [effects]);

/** The full paths of the files that settings name. */
export const effectFilesIn = (settings: unknown, folder: string): string[] =>
  isRecord(settings) ? listOfEffects(settings.effects).flatMap((item) => (typeof item === "string" ? [resolve(folder, item)] : [])) : [];

/** Throws an error if there is a mistake in declarations. */
export const checkEffects = (effects: Effects, source: string, folder: string): void => {
  parseSettings({ effects }, source, folder);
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
  const readFile = (path: string): Effects => {
    if (path.endsWith(".d.pts")) fail(`.effects names the file "${path}", but a .d.pts file is only for people to read. Name the .json file that it was made from`);
    if (!path.endsWith(".json")) fail(`.effects names the file "${path}", but only a .json file can be named. Import another one instead`);
    const fileName = resolve(folder, path);
    if (!existsSync(fileName)) fail(`.effects names the file "${path}", which does not exist`);
    const text = readFileSync(fileName, "utf8").replace(/^\uFEFF/, "");
    try {
      return JSON.parse(text) as Effects;
    } catch (error) {
      throw new Error(`${path} cannot be read: ${(error as Error).message}`);
    }
  };
  const readLibraries = (value: Record<string, unknown>, where: string): Libraries => {
    const read = (library: unknown, name: string): Libraries[string] => {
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
    return { ...Object.fromEntries(entries.filter((entry) => !isOfPerson(entry))), ...withFullPaths(Object.fromEntries(entries.filter(isOfPerson)), "effects") };
  };
  const readGlobals = (value: unknown, where: string): GlobalEffects | undefined => {
    if (value === undefined) return undefined;
    const globals = parseGlobalEffects(value, `${where}.globals`);
    for (const name of Object.keys(globals)) {
      const mistake = mistakeInGlobal(name);
      if (mistake !== undefined) throw new Error(`${where}.globals: ${mistake}`);
    }
    return globals;
  };

  const readEnvironments = (value: unknown): EnvironmentNames | Record<string, EnvironmentNames> => {
    const all = environmentsIn(value);
    if (all) return all;
    const wrong = (where: string) => fail(`${where} must be \`browser\`, \`node\`, \`cloudflare\`, or a list of those, which you import from "pure-program"`);
    if (!isRecord(value) || Object.keys(value).length === 0) return wrong(".environment");
    return Object.fromEntries(
      Object.entries(value).map(([key, item]) => {
        const path = resolve(folder, key);
        if (!ts.sys.fileExists(path)) return fail(`.environment: there is no file ${key}`);
        return [path.replaceAll("\\", "/"), environmentsIn(item) ?? wrong(`.environment["${key}"]`)];
      }),
    );
  };

  if (!isRecord(value)) return fail(" must be an object");
  const { effects, reactive, mutable, react, jsx, timeLimit, productionOnly, environment, contentMappers, ...others } = value;
  rejectOthers(others, "");
  const layers = listOfEffects(effects).map((item, index) => {
    const own = `${source}.effects${Array.isArray(effects) ? `[${index}]` : ""}`;
    const all = typeof item === "string" ? readFile(item) : item;
    if (!isRecord(all)) return fail(".effects must give a declaration for each import path, or name a .json file");
    // An editor uses `$schema` in a JSON file.
    const { globals, $schema: _, ...libraries } = all;
    const where = typeof item === "string" ? item : own;
    return { libraries: readLibraries(libraries, where), globals: readGlobals(globals, where) };
  });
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
    effects: effects === undefined ? undefined : layers.map(({ libraries }) => libraries),
    globals: layers.map(({ globals }) => globals).reduce(merge, undefined),
    reactive: reactive && {
      ...(types !== undefined && { types: readList(types, "reactive.types") }),
      ...(functions !== undefined && { functions: readList(functions, "reactive.functions") }),
    },
    mutable: mutable && readList(mutable, "mutable"),
    react,
    jsx,
    timeLimit,
    productionOnly,
    environment: environment === undefined ? undefined : readEnvironments(environment),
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
