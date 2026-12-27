/** Checks code that is only in memory. */
import { COMPILER_OPTIONS, RULES } from "./examples.js";
import { Files, run, type StartMapper } from "./wasi.ts";

const FOLDER = "/app";

export interface Problem {
  rule: string;
  message: string;
  /** Without it, the problem is about the project. */
  file: string | undefined;
  /** From 1, in UTF-16 code units. */
  line: number;
  column: number;
  endLine: number;
  endColumn: number;
}

/** A framework with files of its own, which are translated to TypeScript. */
export interface Framework {
  extension: string;
  /** The content mapper. */
  package: string;
  /** Parts of the config. */
  settings: object;
  rules: object;
  startMapper: StartMapper;
}

/** JSON has no regular expressions: see `withExpressions` in `packages/checker/src/run.ts`. */
const withExpressions = (_: string, value: unknown): unknown => (value instanceof RegExp ? { regExp: { source: value.source, flags: value.flags } } : value);

/** What the command gives the checker for a project with `platform: browser`. */
const inputFor = (framework: Framework | undefined): Uint8Array =>
  new TextEncoder().encode(
    JSON.stringify(
      {
        folder: FOLDER,
        memory: 2 ** 32,
        config: { settings: { effects: [], ...framework?.settings, platform: { names: ["browser"], globals: {}, effects: [] }, root: FOLDER }, check: [{ rules: framework?.rules ?? RULES }], folder: FOLDER },
        runsExternalCode: framework !== undefined,
        cache: { folder: `${FOLDER}/node_modules/.cache/pure-program`, version: "playground", isChosen: false },
      },
      withExpressions,
    ),
  );

interface Sarif {
  runs: [{ results: { ruleId: string; message: { text: string }; locations?: [{ physicalLocation: { artifactLocation: { uri: string }; region: { startLine: number; startColumn: number; endLine: number; endColumn: number } } }] }[] }];
}

export class Checker {
  readonly #module: WebAssembly.Module;
  /** What the checker finds out about libraries stays here for the next check. */
  readonly #files = new Files();
  #own: string[] = [];
  #framework: Framework | undefined;

  constructor(module: WebAssembly.Module, libraries: Readonly<Record<string, string>>) {
    this.#module = module;
    this.#install(libraries);
  }

  #install(libraries: Readonly<Record<string, string>>): void {
    for (const [path, text] of Object.entries(libraries)) this.#files.write(`${FOLDER}/node_modules/${path}`, text);
  }

  /** The next checks can have files of this framework. */
  add(framework: Framework, libraries: Readonly<Record<string, string>>): void {
    this.#framework = framework;
    this.#install(libraries);
  }

  /** `texts` are all files of the project, by name. */
  check(texts: Readonly<Record<string, string>>): Problem[] {
    for (const name of this.#own) this.#files.remove(`${FOLDER}/${name}`);
    this.#own = Object.keys(texts);
    for (const [name, text] of Object.entries(texts)) this.#files.write(`${FOLDER}/${name}`, text);
    const { extension } = this.#framework ?? {};
    const framework = this.#own.some((name) => extension !== undefined && name.endsWith(extension)) ? this.#framework : undefined;
    const tsconfig = { compilerOptions: COMPILER_OPTIONS, include: ["*.ts", ...(framework ? [`*${framework.extension}`] : [])], ...(framework && { contentMappers: [{ package: framework.package }] }) };
    this.#files.write(`${FOLDER}/tsconfig.json`, JSON.stringify(tsconfig));
    const { code, output, errors } = run(this.#module, this.#files, ["pure-program", FOLDER, "--format", "sarif"], inputFor(framework), framework?.startMapper);
    const text = new TextDecoder().decode(output);
    if (code > 1) throw new Error(text.trim() || errors.trim() || "The checker stopped too early");
    return (JSON.parse(text) as Sarif).runs[0].results.map(({ ruleId, message, locations }) => {
      const { artifactLocation, region } = locations?.[0].physicalLocation ?? {};
      const name = artifactLocation && decodeURIComponent(artifactLocation.uri).slice(`file://${FOLDER}/`.length);
      const { startLine = 1, startColumn = 1, endLine = 1, endColumn = 1 } = region ?? {};
      return { rule: ruleId, message: message.text, file: name !== undefined && name in texts ? name : undefined, line: startLine, column: startColumn, endLine, endColumn };
    });
  }
}
