// Runs the command on the examples of the rules in correctness/. In a section with the name of a rule,
// the block that starts with "// Incorrect" must give that error and no other, and the one with "// Correct" none.
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, symlinkSync, globSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { CORRECTNESS_ERRORS } from "@pure-program/checker";

const DOCS = import.meta.dirname;
const COMMAND = join(DOCS, "../packages/pure-program/bin/pure-program.js");
const HAS_OWN_PAGE = ["no-declare", "no-unsafe-method", "no-unsafe-mutation", "no-unsafe-narrowing", "no-unsafe-property-value", "no-unsafe-spread", "no-unsafe-type-argument", "no-unsafe-type-guard", "no-wrong-declaration"];
const COMPILER_OPTIONS = {
  target: "ES2023",
  module: "ESNext",
  moduleResolution: "Bundler",
  lib: ["ES2023", "DOM"],
  types: [],
  noEmit: true,
  strict: true,
  noUncheckedIndexedAccess: true,
  exactOptionalPropertyTypes: true,
  noImplicitReturns: true,
  noImplicitOverride: true,
  noFallthroughCasesInSwitch: true,
  allowUnreachableCode: false,
  allowUnusedLabels: false,
};

const examples = globSync("correctness/*.md", { cwd: DOCS }).flatMap((page) =>
  [...readFileSync(join(DOCS, page), "utf8").matchAll(/^## `([a-z-]+)`\n([^]*?)(?=^## |$(?![^]))/gm)].flatMap(([, rule, section]) =>
    [...section.matchAll(/^```ts\n\/\/ (Incorrect|Correct)\n([^]*?)^```/gm)].map(([, kind, code]) => ({ rule, kind, code })),
  ),
);

const folder = mkdtempSync(join(tmpdir(), "examples-"));
const problems = [];
try {
  writeFileSync(join(folder, "tsconfig.json"), JSON.stringify({ compilerOptions: COMPILER_OPTIONS, include: ["."] }));
  writeFileSync(join(folder, "pure-program.config.ts"), 'import { browser } from "pure-program"; export default { effects: { platform: browser } };');
  mkdirSync(join(folder, "node_modules"));
  symlinkSync(join(DOCS, "node_modules/pure-program"), join(folder, "node_modules/pure-program"), "junction");
  copyFileSync(join(DOCS, "examples.d.ts"), join(folder, "examples.d.ts"));
  for (const { rule, kind, code } of examples) writeFileSync(join(folder, `${rule}.${kind}.ts`), `${code}export {};\n`);

  const { stdout, stderr } = spawnSync(process.execPath, [COMMAND, "check"], { cwd: folder, encoding: "utf8" });
  const found = Map.groupBy([...stdout.matchAll(/^(\S+?\.ts):\d+:\d+ (.*) \[([a-z-]+)\]$/gm)].map(([line, file, , rule]) => ({ line, file, rule })), ({ file }) => file);
  if (!/ problems? in /.test(stdout)) problems.push(stdout + stderr);
  for (const { rule, kind } of examples) {
    const errors = found.get(`${rule}.${kind}.ts`) ?? [];
    if (kind === "Incorrect" && !errors.some((error) => error.rule === rule)) problems.push(`${rule}: the incorrect example does not give this error`);
    problems.push(...errors.filter((error) => kind === "Correct" || error.rule !== rule).map(({ line }) => `Not expected: ${line}`));
  }
} finally {
  rmSync(folder, { recursive: true });
}
for (const rule of Object.keys(CORRECTNESS_ERRORS)) {
  if (!HAS_OWN_PAGE.includes(rule) && examples.filter((example) => example.rule === rule).length !== 2) problems.push(`${rule}: it needs an incorrect and a correct example`);
}

for (const problem of problems) console.error(problem);
if (problems.length > 0) process.exit(1);
console.log(`${examples.length} examples, and each gives the errors that it should`);
