/**
 * A short test for each system: installs the packages with npm, as a user would, and checks
 * a small project with a Vue file and two libraries, whose effects have to be read.
 *
 *     node e2e/basic.mjs [--keep]    With the option, it leaves the folder there
 */
import assert from "node:assert/strict";
import { cpSync, mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { pack, read, run, write } from "./packages.mjs";

// On Windows, the usual one does not write out short names such as `RUNNER~1`.
const folder = realpathSync.native(mkdtempSync(join(tmpdir(), "pure-program-basic-")));
try {
  const tarballs = join(folder, "packed");
  mkdirSync(tarballs);
  const files = pack(tarballs);

  // Paths with spaces and other letters are common in home folders.
  const root = join(folder, "my prøject");
  cpSync(join(import.meta.dirname, "basic"), root, { recursive: true });
  const content = read(root, "package.json");
  // npm wants the same thing in both places.
  write({ ...content, devDependencies: { ...content.devDependencies, ...files }, overrides: files }, root, "package.json");
  run(root, "npm", ["install", "--no-audit", "--no-fund"]);

  const check = (path, ...args) => run(join(root, path), "npx", ["--no-install", "pure-program", "check", "--runExternalCode", ...args], { canFail: true });
  const expectProblems = (name, output, expected) => {
    assert.deepEqual(output.trim().replace(/ \([\d.]+ s\)$/, "").replace(/(on type ')\{.*\}'/, "$1…'").split(/\r?\n/), expected, name);
    console.log(`✓ ${name}`);
  };
  const problems = [
    "src/App.vue:8:15 This function must be `@pure`, but it calls `idOf` → `nanoid`, which can throw (src/parts/names.ts:7). [require-pure]",
    "src/App.vue:12:26 Property 'nam' does not exist on type '…'. Did you mean 'name'? (TS2551) [types]",
    "src/parts/names.ts:7:21 This function must be `@pure`, but it calls `nanoid`, which can throw (src/parts/names.ts:7). [require-pure]",
    "src/parts/names.ts:8:14 Type 'number' is not assignable to type 'string'. (TS2322) [types]",
    "src/parts/names.ts:9:1 `console.log` runs as soon as this file is imported, and it writes to the console (src/parts/names.ts:9). Importing a file should only define things. Move this into a function, and call it where it is needed. [pure-modules]",
    "",
    "5 problems in 3 files",
  ];
  expectProblems("checks the project", check("."), problems);
  assert.deepEqual(read(root, "node_modules/.cache/pure-program/nanoid.json").version, "5.1.6");
  expectProblems("checks it again, with the effects it has kept", check("."), problems);
  expectProblems("checks it with the official TypeScript", check(".", "--tsc"), problems);

  const { results } = JSON.parse(check(".", "--format", "sarif")).runs[0];
  assert.deepEqual([...new Set(results.map(({ locations: [{ physicalLocation }] }) => fileURLToPath(physicalLocation.artifactLocation.uri)))].sort(), [join(root, "src/App.vue"), join(root, "src/parts/names.ts")]);
  console.log("✓ gives the full paths as SARIF");
} finally {
  if (process.argv.includes("--keep")) console.log(folder);
  else rmSync(folder, { recursive: true, force: true });
}
