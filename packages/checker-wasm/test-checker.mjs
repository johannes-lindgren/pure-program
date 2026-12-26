// Runs the tests of the checker and of the command with WebAssembly in the place of the program for this system. They take
// a few minutes, so they are not part of `pnpm test`. First: node build-wasm.mjs, and `pnpm build` in the repository.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

if (!existsSync(join(import.meta.dirname, "pure-program.wasm"))) throw new Error("Build it first: node build-wasm.mjs");

// Node.js also looks for packages here. The checker takes this package if it finds it.
const folder = mkdtempSync(join(tmpdir(), "with-wasm-"));
mkdirSync(join(folder, "@pure-program"));
symlinkSync(import.meta.dirname, join(folder, "@pure-program/checker-wasm"), "junction");

/** What starts other programs, which WebAssembly cannot do: the official TypeScript and content mappers. */
const OTHER_PROGRAMS = ["official", "content-mappers", "vue"].flatMap((name) => ["--exclude", `test/${name}.test.ts`]);
/** Single tests in other files that do the same. */
const NOT_OFFICIAL = ["--testNamePattern", '"^(?!.*the official TypeScript)"'];

const run = (name, ...args) => {
  // One text, because on Windows pnpm is a script, which only a shell can start.
  const { status } = spawnSync(`pnpm exec vitest run ${args.join(" ")}`, { cwd: join(import.meta.dirname, "..", name), stdio: "inherit", shell: true, env: { ...process.env, NODE_PATH: folder } });
  return status === 0;
};

try {
  const results = [run("checker"), run("pure-program", "--project", "check", ...OTHER_PROGRAMS, ...NOT_OFFICIAL)];
  if (results.includes(false)) process.exitCode = 1;
} finally {
  rmSync(folder, { recursive: true });
}
