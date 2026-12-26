/** Checks code that is only in memory. */
import { COMPILER_OPTIONS, RULES } from "./examples.js";
import { Files, run } from "./wasi.ts";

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

/** What the command gives the checker for a project with `platform: browser`. */
const INPUT = new TextEncoder().encode(
  JSON.stringify({
    folder: FOLDER,
    memory: 2 ** 32,
    config: { settings: { effects: [], platform: { names: ["browser"], globals: {}, effects: [] }, root: FOLDER }, check: [{ rules: RULES }], folder: FOLDER },
    cache: { folder: `${FOLDER}/node_modules/.cache/pure-program`, version: "playground", isChosen: false },
  }),
);

interface Sarif {
  runs: [{ results: { ruleId: string; message: { text: string }; locations?: [{ physicalLocation: { artifactLocation: { uri: string }; region: { startLine: number; startColumn: number; endLine: number; endColumn: number } } }] }[] }];
}

export class Checker {
  readonly #module: WebAssembly.Module;
  /** What the checker finds out about libraries stays here for the next check. */
  readonly #files = new Files();
  #own: string[] = [];

  constructor(module: WebAssembly.Module, libraries: Readonly<Record<string, string>>) {
    this.#module = module;
    for (const [path, text] of Object.entries(libraries)) this.#files.write(`${FOLDER}/node_modules/${path}`, text);
    this.#files.write(`${FOLDER}/tsconfig.json`, JSON.stringify({ compilerOptions: COMPILER_OPTIONS, include: ["*.ts"] }));
  }

  /** `texts` are all files of the project, by name. */
  check(texts: Readonly<Record<string, string>>): Problem[] {
    for (const name of this.#own) this.#files.remove(`${FOLDER}/${name}`);
    this.#own = Object.keys(texts);
    for (const [name, text] of Object.entries(texts)) this.#files.write(`${FOLDER}/${name}`, text);
    const { code, output, errors } = run(this.#module, this.#files, ["pure-program", FOLDER, "--format", "sarif"], INPUT);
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
