import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { isAction, type EnvironmentNames } from "@pure-program/analysis";
import { afterAll } from "vitest";
import { describeImports } from "../src/index.js";
import type { Module } from "./modules.js";

const directory = realpathSync.native(mkdtempSync(join(tmpdir(), "modules-")));
afterAll(() => rmSync(directory, { recursive: true }));

let count = 0;

/** Writes a package with these files, and returns the one that an import leads to. */
const write = (module: Module): string => {
  const files = typeof module === "string" ? { "index.js": module } : module;
  const root = join(directory, String(count++), "node_modules/library");
  const isModule = /(^|[;}\n])\s*(import|export)\b/.test(files["index.js"]!);
  const content = { name: "library", version: "1.0.0", type: isModule ? "module" : "commonjs" };
  for (const [path, text] of Object.entries({ "package.json": JSON.stringify(content), ...files })) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  return join(root, "index.js").replaceAll("\\", "/");
};

/** What importing each of these packages does, of what counts for an import. Asking about all at once is far faster. */
export const effectsOfAll = (modules: Readonly<Record<string, Module>>, environment?: EnvironmentNames): [name: string, effects: string[]][] => {
  const found = describeImports(Object.values(modules).map(write), environment && { target: { productionOnly: true, environment } });
  return Object.keys(modules).map((name, index) => [name, found[index]!.effects.filter(isAction)]);
};

export const effectsOf = (module: Module): string[] => effectsOfAll({ module })[0]![1];
