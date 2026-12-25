/** `pure-program check --tsrs`, which asks tsrs in the place of TypeScript. */
import { mkdirSync, symlinkSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { createRepo, type Files } from "./repo.js";

const isChecker = process.env["CHECKER"] !== undefined;
const { check } = isChecker ? await import("../src/check.js") : { check: undefined };

const run = (root: string, ...args: string[]): { code: number; lines: string[] } => {
  const lines: string[] = [];
  const code = check!(args, root, (text) => lines.push(...text.split("\n")));
  return { code, lines: lines.map((line) => line.replaceAll(root, "").replace(/ \([\d.]+ s\)$/, "")) };
};

const files: Files = {
  "src/clock.ts": `export const now = () => Date.now();\n`,
  "src/main.ts": `import { now } from "./clock.js";\nexport const later: string = 1;\n/** @pure */\nexport const f = () => now();\nexport const a = JSON.parse("") as string;\n`,
};

test.runIf(isChecker)("finds the same as TypeScript", () => {
  const { root } = createRepo(files);
  mkdirSync(join(root, "node_modules"));
  symlinkSync(join(import.meta.dirname, "../node_modules/tsrs"), join(root, "node_modules/tsrs"), "junction");
  const { code, lines } = run(root, "--tsrs");
  expect(lines).toHaveLength(5);
  expect({ code, lines }).toEqual(run(root));
}, 60_000);

/** Never falls back to TypeScript, because then nobody would notice. */
test.runIf(isChecker).each<[name: string, files: Files, message: string]>([
  ["is missing", {}, "Error: --tsrs needs the package `tsrs`, version 7.1, which is not installed in "],
  ["has another version", { "node_modules/tsrs/package.json": { name: "tsrs", version: "7.10.0" } }, "Error: --tsrs needs version 7.1 of `tsrs`, but 7.10.0 is installed"],
  ["has no program for this system", { "node_modules/tsrs/package.json": { name: "tsrs", version: "7.1.3" } }, "is missing. Install again with optional dependencies"],
])("fails if the package %s", (_, others, message) => {
  const { code, lines } = run(createRepo({ ...files, ...others }).root, "--tsrs");
  expect(lines.join("\n")).toContain(message);
  expect(code).toBe(2);
}, 60_000);
