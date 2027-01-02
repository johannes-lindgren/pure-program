import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import plugin from "@pure-program/eslint-plugin";
import * as parser from "@typescript-eslint/parser";
import { ESLint, type Linter } from "eslint";
import ts from "typescript";
import { afterAll, expect } from "vitest";
import { shortened } from "../../checker/test/shortened.js";
import { main } from "../src/cli.js";

/** The checker of `pure-program check` runs in the place of ESLint. */
const isChecker = process.env["CHECKER"] !== undefined;

const folders: string[] = [];
afterAll(() => {
  for (const folder of folders) rmSync(folder, { recursive: true });
});

/** Reading the types of JavaScript takes most of the time, so all programs share them. */
const standardFiles = new Map<string, ts.SourceFile | undefined>();

const programOf = (path: string): ts.Program => {
  const { options, fileNames } = ts.getParsedCommandLineOfConfigFile(path, {}, { ...ts.sys, onUnRecoverableConfigFileDiagnostic: ({ messageText }) => { throw new Error(ts.flattenDiagnosticMessageText(messageText, "\n")); } })!;
  const host = ts.createCompilerHost(options, true);
  const read = host.getSourceFile.bind(host);
  host.getSourceFile = (name, ...rest) => {
    if (!/\/typescript\/lib\/lib\.[\w.]+\.d\.ts$/.test(name)) return read(name, ...rest);
    if (!standardFiles.has(name)) standardFiles.set(name, read(name, ...rest));
    return standardFiles.get(name);
  };
  return ts.createProgram(fileNames, options, host);
};

const CONFIG = "pure-program.config.ts";
/** Nothing works without a platform. */
export const DEFAULT_CONFIG = `import { browser } from "pure-program"; export default { effects: { platform: browser } };`;

export type Files = Record<string, string | object>;

/** A repository in a temporary folder. */
export const createRepo = (files: Files) => {
  // On Windows, the usual one does not write out short names such as `RUNNER~1`.
  const root = realpathSync.native(mkdtempSync(join(tmpdir(), "pure-program-")));
  folders.push(root);

  const write = (files: Files): void => {
    for (const [path, content] of Object.entries(files)) {
      mkdirSync(dirname(join(root, path)), { recursive: true });
      writeFileSync(join(root, path), typeof content === "string" ? content : JSON.stringify(content, null, 2));
    }
  };
  write({ "tsconfig.json": tsconfig, [CONFIG]: DEFAULT_CONFIG, ...files });
  // The config imports it.
  const own = join(root, "node_modules/pure-program");
  if (!existsSync(own)) {
    mkdirSync(dirname(own), { recursive: true });
    symlinkSync(resolve(import.meta.dirname, ".."), own, "junction");
  }
  const run = (args: string[], folder = "."): { code: number; output: string } => {
    const lines: string[] = [];
    const code = main(args, join(root, folder), (line) => lines.push(line));
    return { code, output: lines.join("\n") };
  };

  /** The effect files for an import path, sorted by name. */
  const effectFiles = (specifier: string, folder = "effects"): string[] =>
    readdirSync(join(root, folder, specifier)).filter((name) => name.endsWith(".json")).sort().map((name) => `${folder}/${specifier}/${name}`);

  return {
    root,
    effectFiles,
    /** The path of the only effect file for an import path. */
    effectFile: (specifier: string, folder?: string): string => {
      const [file, ...others] = effectFiles(specifier, folder);
      expect(others).toEqual([]);
      return file!;
    },
    /** What the effect files say, by import path. Several versions are a list. */
    effects: (folder = "effects"): Record<string, any> => {
      const names = readdirSync(join(root, folder), { recursive: true, encoding: "utf8" }).map((name) => name.replaceAll("\\", "/")).filter((name) => /^(?!node_modules).*\/.*\.json$/.test(name));
      const specifiers = [...new Set(names.map((name) => dirname(name)))].sort();
      return Object.fromEntries(
        specifiers.map((specifier) => {
          const all = effectFiles(specifier, folder).map((file) => {
            const { $schema, ...effects } = JSON.parse(readFileSync(join(root, file), "utf8"));
            expect($schema).toMatch(/^(?:\.\.\/)+node_modules\/pure-program\/library\.schema\.json$/);
            return effects;
          });
          return [specifier, all.length === 1 ? all[0] : all];
        }),
      );
    },
    write,
    read: (path: string): string => readFileSync(join(root, path), "utf8"),
    json: (path: string) => JSON.parse(readFileSync(join(root, path), "utf8")),
    /** Does what `install` does for a package of the workspace. */
    link: (name: string, folder: string, from = "."): void => {
      const link = join(root, from, "node_modules", name);
      if (existsSync(link)) return;
      mkdirSync(dirname(link), { recursive: true });
      symlinkSync(resolve(root, folder), link, "junction");
    },
    /** Runs `pure-program` with these arguments. */
    run,
    /** Runs `pure-program generate`, and does what it says is left to do. */
    generate: (...names: string[]): string => {
      const result = run(["generate", ...names, ...(readFileSync(join(root, CONFIG), "utf8").includes("./effects/index.js") ? [] : ["--out", "effects"])]);
      expect(result, result.output).toMatchObject({ code: 0 });
      if (readFileSync(join(root, CONFIG), "utf8") === DEFAULT_CONFIG) write({ [CONFIG]: `import effects from "./effects/index.js"; import { browser } from "pure-program"; export default { effects: { platform: browser, packages: effects } };` });
      return result.output;
    },
    /** Lints a file whose top-level code must be pure, and returns what is reported. */
    lint: async (path: string, settings: object = {}, folder = ".", rules: Linter.RulesRecord = { "pure-program/pure-modules": "error" }): Promise<string[]> => {
      // The plugin does not look for changes in the config all the time.
      await new Promise((resolve) => setTimeout(resolve, 110));
      const eslint = new ESLint({
        cwd: join(root, folder),
        overrideConfigFile: true,
        overrideConfig: {
          files: ["**/*.ts"],
          languageOptions: { parser, parserOptions: isChecker ? { project: "./tsconfig.json" } : { programs: [programOf(join(root, folder, "tsconfig.json"))] } },
          plugins: { "pure-program": plugin },
          rules,
          settings: { "pure-program": settings },
        } as unknown as Linter.Config,
      });
      const [result] = await eslint.lintFiles(path);
      return result!.messages.map(({ line, message }) => `${line}: ${shortened(message)}`);
    },
  };
};

/** Leaves out the folder of the repository, in which paths have `/` on each system. */
export const withoutRoot = (text: string, root: string): string => text.replaceAll(pathToFileURL(root).href, "file://").replaceAll(root.replaceAll("\\", "/"), "");

/** What `pure-program check` needs besides `strict`. */
export const OPTIONS = { noUncheckedIndexedAccess: true, exactOptionalPropertyTypes: true, noImplicitReturns: true, noImplicitOverride: true, noFallthroughCasesInSwitch: true, allowUnreachableCode: false, allowUnusedLabels: false };

const tsconfig = {
  compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023"], strict: true, ...OPTIONS, types: [], outDir: "dist", rootDir: "src" },
  include: ["src"],
};

/** The files of a package in `node_modules`. */
export const library = (name: string, version: string, files: Files, extra: object = {}, at = "node_modules"): Files => ({
  [`${at}/${name}/package.json`]: { name, version, type: "module", main: "index.js", types: "index.d.ts", ...extra },
  ...Object.fromEntries(Object.entries(files).map(([path, content]) => [`${at}/${name}/${path}`, content])),
});
