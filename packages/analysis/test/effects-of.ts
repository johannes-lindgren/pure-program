import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterAll } from "vitest";
import { describeImport } from "../src/index.js";
import type { Module } from "./modules.js";

const directory = mkdtempSync(join(tmpdir(), "modules-"));
afterAll(() => rmSync(directory, { recursive: true }));

let count = 0;

/** What importing a package with these files does, of what counts for an import. */
export const effectsOf = (module: Module): string[] => {
  const files = typeof module === "string" ? { "index.js": module } : module;
  const root = join(directory, String(count++), "node_modules/library");
  const isModule = /(^|[;}\n])\s*(import|export)\b/.test(files["index.js"]!);
  const content = { name: "library", version: "1.0.0", type: isModule ? "module" : "commonjs" };
  for (const [path, text] of Object.entries({ "package.json": JSON.stringify(content), ...files })) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  return describeImport(join(root, "index.js"), 60_000).effects.filter((effect) => effect === "sideEffect" || effect === "unknown");
};
