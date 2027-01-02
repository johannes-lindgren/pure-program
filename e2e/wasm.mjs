/**
 * Tests the checker as WebAssembly on any system: installs the packages with npm, without the program for this system,
 * and checks a small project with two libraries, whose effects have to be read.
 *
 *     node packages/checker-wasm/build-wasm.mjs    First, because `pnpm build` does not do this
 *     node e2e/wasm.mjs [--keep]                   With the option, it leaves the folder there
 */
import assert from "node:assert/strict";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pack, read, run, WASM, write } from "./packages.mjs";

const folder = realpathSync.native(mkdtempSync(join(tmpdir(), "pure-program-wasm-")));
try {
  const tarballs = join(folder, "packed");
  mkdirSync(tarballs);
  const files = pack(tarballs, { withWasm: true });

  const root = join(folder, "my prøject");
  cpSync(join(import.meta.dirname, "basic"), root, { recursive: true });
  const content = read(root, "package.json");
  write({ ...content, devDependencies: { ...content.devDependencies, ...files }, overrides: files }, root, "package.json");
  // It cannot read Vue files, because that takes another program.
  const { contentMappers, ...config } = read(root, "tsconfig.json");
  write(config, root, "tsconfig.json");
  rmSync(join(root, "src/App.vue"));
  run(root, "npm", ["install", "--no-audit", "--no-fund"]);
  const own = join(root, "node_modules/@pure-program");
  for (const name of readdirSync(own)) if (name.startsWith("checker-") && name !== "checker-wasm") rmSync(join(own, name), { recursive: true });
  assert(existsSync(join(root, "node_modules", WASM, "pure-program.wasm")), "it was not built");

  const command = (...args) => run(root, "npx", ["--no-install", "pure-program", ...args], { canFail: true }).trim().split(/\r?\n/);
  const expectLines = (name, lines, expected) => {
    assert.deepEqual(lines.map((line) => line.replace(/ \([\d.]+ s\)$/, "")), expected, name);
    console.log(`✓ ${name}`);
  };
  const problems = [
    "src/parts/names.ts:7:21 This function must be `@pure`, but it calls `nanoid` (src/parts/names.ts:7). [require-pure]",
    "src/parts/names.ts:8:14 Type 'number' is not assignable to type 'string'. (TS2322) [types]",
    "src/parts/names.ts:9:1 `console.log` runs as soon as this file is imported, and it writes to the console (src/parts/names.ts:9). Importing a file should only define things. Move this into a function, and call it where it is needed. [pure-modules]",
    "",
    "3 problems in 2 files",
  ];
  expectLines("checks the project", command("check"), problems);
  assert.deepEqual(read(root, "node_modules/.cache/pure-program/nanoid.json").version, "5.1.6");
  expectLines("checks it again, with the effects it has kept", command("check"), problems);
  expectLines("checks it with more threads", command("check", "--workers=3"), problems);

  assert.match(command("check", "--pretty").join("\n"), /\d+ .*from "nanoid"|~~~/);
  console.log("✓ shows the code of the errors");

  command("generate", "nanoid", "--out", "effects");
  assert.deepEqual(Object.keys(read(root, "effects/nanoid", readdirSync(join(root, "effects/nanoid"))[0]).functions).sort(), ["customAlphabet", "customRandom", "nanoid", "random"]);
  console.log("✓ writes effect files");

  // Both need another program.
  assert.match(command("check", "--tsc").join("\n"), /cannot start other programs/);
  write({ ...config, contentMappers }, root, "tsconfig.json");
  assert.match(command("check", "--runExternalCode").join("\n"), /cannot start any/);
  console.log("✓ says what it cannot do");
} finally {
  if (process.argv.includes("--keep")) console.log(folder);
  else rmSync(folder, { recursive: true, force: true });
}
