/** Programs of TypeScript 7, with the methods of version 6 that the analysis uses. */
import { dirname } from "node:path";
import type ts from "typescript";
import * as ast from "typescript7/ast";
import type { API, CompilerOptions, Diagnostic, ModuleResolver, Program, Project, Snapshot } from "typescript7/sync";
import { correctNodes } from "./corrections.js";
import { createChecker, type FindNode } from "./checker.js";
import { getModeForUsageLocation, toOptions } from "./resolution.js";
import { onClose, session } from "./session.js";
import { mayHaveLongNumber, withShortNumbers } from "./short-numbers.js";
import { createSourceFile, indexOf } from "./syntax.js";
import { getDefaultLibFilePath, system } from "./system.js";

interface Indexed {
  getOrCreateNodeAtIndex(index: number): ast.Node;
}

/** Frees the memory of programs that nothing uses any more, unless they were released before. */
const unused = new FinalizationRegistry<Snapshot>((snapshot) => snapshot.dispose());

/**
 * The files of the standard library are the same for nearly all programs. While
 * one program that has them is kept, others get the same objects, and need not
 * read them again.
 */
const standard = new Map<string, Snapshot>();
const keepStandardLibrary = (api: API, compilerOptions: CompilerOptions): void => {
  const { lib, target, noLib } = compilerOptions;
  const key = JSON.stringify([lib, target, noLib]);
  if (noLib || standard.has(key)) return;
  // Without any file, TypeScript would not read the library either.
  const root = `${standardFolder}pure-program-empty.ts`;
  const fileSystem = { kind: "layer" as const, files: { [root]: "export {};" } };
  const snapshot = api.createSnapshot({ fileSystem, createPrograms: [{ rootFiles: [root], compilerOptions, options: {} }] });
  standard.set(key, snapshot);
  const { program } = projectOf(snapshot, snapshot.operation.createdPrograms[0]!);
  for (const name of program.getSourceFileNames()) program.getSourceFile(name);
};
onClose(() => standard.clear());

const isDeclarationName = (name: string): boolean => /\.d\.(?:[^./]+\.)?[cm]?ts$/.test(name);
const standardFolder = `${dirname(getDefaultLibFilePath())}/`;

/** Creates a snapshot in which the syntax tree of each file can be read. `create` gets the texts that count instead of what is on the disk. */
const createReadable = (files: Readonly<Record<string, string>>, create: (files: Readonly<Record<string, string>>) => { snapshot: Snapshot; project: Project }) => {
  const given = Object.fromEntries(Object.entries(files).map(([name, text]) => [name, withShortNumbers(text)]));
  const created = create(given);
  const names = created.project.program.getSourceFileNames().filter((name) => !name.startsWith(standardFolder) && !(name in given) && mayHaveLongNumber(name));
  const changed = names.flatMap((name) => {
    const text = system.readFile(name) ?? "";
    const safe = withShortNumbers(text);
    return safe === text ? [] : [[name, safe] as const];
  });
  if (changed.length === 0) return { ...created, files: given };
  created.snapshot.dispose();
  const all = { ...given, ...Object.fromEntries(changed) };
  return { ...create(all), files: all };
};

const createView = (api: API, snapshot: Snapshot, project: Project, options: ts.CompilerOptions, texts: Readonly<Record<string, string>>): ts.Program => {
  const { program } = project;
  const files = new Map<string, ast.SourceFile | undefined>();
  const getSourceFile = (name: string): ast.SourceFile | undefined => {
    if (!files.has(name)) files.set(name, correctNodes(program.getSourceFile(name)));
    return files.get(name);
  };
  let names: readonly string[] | undefined;
  const filesNamed = (isWanted: (name: string) => boolean): ast.SourceFile[] =>
    (names ??= program.getSourceFileNames()).filter(isWanted).flatMap((name) => getSourceFile(name) ?? []);
  let all: ast.SourceFile[] | undefined;
  let code: ast.SourceFile[] | undefined;
  /** The file in the program for one that was read apart from it. */
  const own = new WeakMap<ast.SourceFile, ast.SourceFile>();
  const findNode: FindNode = (node) => {
    const file = node.getSourceFile();
    let mine = own.get(file);
    if (!mine) {
      mine = getSourceFile(file.fileName) ?? file;
      own.set(file, mine);
    }
    if (mine === file) return node;
    if (mine.text !== file.text) throw new Error(`${file.fileName} is another version than in the program`);
    return (mine as unknown as Indexed).getOrCreateNodeAtIndex(indexOf(node)) as typeof node;
  };
  const isStandard = new Map<ast.SourceFile, boolean>();
  let checker: ts.TypeChecker | undefined;

  const view = {
    getSourceFile,
    getSourceFiles: () => (all ??= filesNamed(() => true)),
    // These three are not in version 6. They avoid reading files that the caller would leave out.
    getCodeFiles: () => (code ??= filesNamed((name) => !isDeclarationName(name))),
    getOwnFiles: (isWanted: (name: string) => boolean) => filesNamed((name) => !name.startsWith(standardFolder) && isWanted(name)),
    *getOwnTexts() {
      for (const name of (names ??= program.getSourceFileNames())) {
        if (!name.startsWith(standardFolder)) yield texts[name] ?? (name.includes("/node_modules/") ? system.readFile(name) : undefined) ?? getSourceFile(name)?.text ?? "";
      }
    },
    getRootFileNames: () => program.getRootFileNames(),
    getCompilerOptions: () => options,
    getCurrentDirectory: () => program.getCurrentDirectory(),
    getTypeChecker: () => (checker ??= createChecker(api, project, findNode)),
    isSourceFileDefaultLibrary: (file: ast.SourceFile) => {
      if (!isStandard.has(file)) isStandard.set(file, program.isSourceFileDefaultLibrary(file));
      return isStandard.get(file)!;
    },
    isSourceFileFromExternalLibrary: (file: ast.SourceFile) => program.isSourceFileFromExternalLibrary(file),
    dispose: () => snapshot.dispose(),
  };
  unused.register(view, snapshot);
  return view as unknown as ts.Program;
};

/** Reads all files that a program needs, as its host gives them, and finds what each import leads to. */
const collect = (roots: readonly string[], options: ts.CompilerOptions, host: ts.CompilerHost) => {
  const files: Record<string, string> = {};
  const found = new Map<string, { moduleName: string; containingDirectory: string; resolutionMode: number; result: { resolvedFileName?: string } }>();
  const queue = [...roots];
  const seen = new Set(roots);
  for (let name = queue.shift(); name !== undefined; name = queue.shift()) {
    const languageVersion = (options.target ?? ast.ScriptTarget.ESNext) as ts.ScriptTarget;
    const file = host.getSourceFile(name, { languageVersion });
    if (!file) continue;
    files[name] = file.text;
    const literals = (file as unknown as ast.SourceFile).imports as unknown as ts.StringLiteralLike[];
    if (literals.length === 0) continue;
    const resolved = host.resolveModuleNameLiterals!(literals, name, undefined, options, file, undefined);
    for (const [index, literal] of literals.entries()) {
      const resolvedFileName = resolved[index]?.resolvedModule?.resolvedFileName;
      const containingDirectory = dirname(name);
      const resolutionMode = getModeForUsageLocation(file, literal as unknown as ast.Node) as number;
      found.set(`${containingDirectory}\n${literal.text}\n${resolutionMode}`, {
        moduleName: literal.text,
        containingDirectory,
        resolutionMode,
        result: resolvedFileName === undefined ? {} : { resolvedFileName },
      });
      if (resolvedFileName !== undefined && !seen.has(resolvedFileName)) {
        seen.add(resolvedFileName);
        queue.push(resolvedFileName);
      }
    }
  }
  // TypeScript does not always take the same mode for an import as version 6. So it only gets one where that matters.
  const all = [...found.values()];
  const places = new Map<string, Set<string | undefined>>();
  const placeOf = ({ containingDirectory, moduleName }: (typeof all)[number]): string => `${containingDirectory}\n${moduleName}`;
  for (const entry of all) places.set(placeOf(entry), (places.get(placeOf(entry)) ?? new Set()).add(entry.result.resolvedFileName));
  const seenPlaces = new Set<string>();
  const entries = all.flatMap(({ resolutionMode, ...entry }) => {
    const place = placeOf({ resolutionMode, ...entry });
    if (places.get(place)!.size > 1) return [{ ...entry, resolutionMode }];
    // The same for each mode, and TypeScript only accepts it once.
    if (seenPlaces.has(place)) return [];
    seenPlaces.add(place);
    return [entry];
  });
  return { files, entries };
};

export const createProgram = (roots: readonly string[], options: ts.CompilerOptions, host?: ts.CompilerHost): ts.Program => {
  const api = session();
  const compilerOptions = toOptions(options);
  let files: Record<string, string> = {};
  let moduleResolver: ModuleResolver | undefined;
  if (host?.resolveModuleNameLiterals) {
    const collected = collect(roots, options, host);
    files = collected.files;
    moduleResolver = api.createModuleResolver(compilerOptions, { moduleResolutions: { fallback: "unresolved", entries: collected.entries } });
  } else if (host) {
    for (const name of roots) {
      const file = system.fileExists(name) ? undefined : host.getSourceFile(name, { languageVersion: ast.ScriptTarget.ESNext as number });
      if (file) files[name] = file.text;
    }
  }
  keepStandardLibrary(api, compilerOptions);
  const { snapshot, project, files: texts } = createReadable(files, (files) => {
    const snapshot = api.createSnapshot({
      ...(Object.keys(files).length > 0 && { fileSystem: { kind: "layer", files } }),
      createPrograms: [{ rootFiles: roots, compilerOptions, options: moduleResolver ? { moduleResolver } : {} }],
    });
    return { snapshot, project: projectOf(snapshot, snapshot.operation.createdPrograms[0]!) };
  });
  moduleResolver?.dispose();
  return createView(api, snapshot, project, options, texts);
};

const projectOf = (snapshot: Snapshot, program: Program): Project => {
  const project = snapshot.getProject(program.id);
  if (!project) throw new Error("TypeScript did not create a program");
  return project;
};

export const createCompilerHost = (options: ts.CompilerOptions): ts.CompilerHost =>
  ({
    ...system,
    getCanonicalFileName: (name: string) => (system.useCaseSensitiveFileNames ? name : name.toLowerCase()),
    getNewLine: () => "\n",
    getDefaultLibFileName: () => "lib.d.ts",
    writeFile: () => undefined,
    useCaseSensitiveFileNames: () => system.useCaseSensitiveFileNames,
    getSourceFile: (name: string) => {
      const text = system.readFile(name);
      return text === undefined ? undefined : createSourceFile(name, text, options.target);
    },
  }) as unknown as ts.CompilerHost;

export interface OpenProject {
  program: ts.Program;
  /** The files that the config includes, and what is wrong with their types. */
  fileNames: readonly string[];
  diagnostics(): readonly Diagnostic[];
  close(): void;
}

/** Opens the project of a `tsconfig.json`. `files` are texts that count instead of what is on the disk, such as those that an editor has not saved. */
export const openProject = (configFile: string, files: Readonly<Record<string, string>> = {}): OpenProject => {
  const api = session();
  const { snapshot, project, files: texts } = createReadable(files, (files) => {
    const snapshot = api.createSnapshot({ openProjects: [configFile], ...(Object.keys(files).length > 0 && { fileSystem: { kind: "layer", files } }) });
    const project = snapshot.getConfiguredProject(configFile);
    if (!project) throw new Error(`TypeScript cannot open ${configFile}`);
    return { snapshot, project };
  });
  const { program } = project;
  return {
    program: createView(api, snapshot, project, program.getCompilerOptions() as unknown as ts.CompilerOptions, texts),
    fileNames: program.getRootFileNames(),
    diagnostics: () => [
      ...program.getConfigFileParsingDiagnostics(),
      ...program.getProgramDiagnostics(),
      ...program.getGlobalDiagnostics(),
      ...program.getSyntacticDiagnostics(),
      ...program.getSemanticDiagnostics(),
    ],
    close: () => snapshot.dispose(),
  };
};
