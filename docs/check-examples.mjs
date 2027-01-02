// Runs the command on the examples of the rules in correctness/. In a section with the name of a rule,
// the block that starts with "// Incorrect" must give that error and no other, and the one with "// Correct" none.
// The examples of the playground must give the errors that they list.
import { spawnSync } from "node:child_process";
import { mkdirSync, symlinkSync, globSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { CORRECTNESS_ERRORS, OFF_BY_DEFAULT } from "@pure-program/checker";
import { COMPILER_OPTIONS, EXAMPLES, LIBRARIES, RULES } from "./.vitepress/playground/examples.js";

const DOCS = import.meta.dirname;
const COMMAND = join(DOCS, "../packages/pure-program/bin/pure-program.js");
const HAS_OWN_PAGE = ["no-declare", "no-unsafe-method", "no-unsafe-mutation", "no-unsafe-narrowing", "no-unsafe-property-value", "no-unsafe-spread", "no-unsafe-type-argument", "no-unsafe-type-guard", "no-wrong-declaration", "no-wrong-effects"];

const problems = [];
const examples = globSync("correctness/*.md", { cwd: DOCS }).flatMap((page) =>
  [...readFileSync(join(DOCS, page), "utf8").matchAll(/^## `([a-z-]+)`\n([^]*?)(?=^## |$(?![^]))/gm)].flatMap(([, rule, section]) =>
    [...section.matchAll(/^```ts\n\/\/ (Incorrect|Correct)\n([^]*?)^```/gm)].map(([, kind, code]) => ({ rule, kind, code })),
  ),
);

/** Creates a project, checks it, and returns what the command printed. */
const check = (files, packages, rules) => {
  const usesVue = Object.keys(files).some((name) => name.endsWith(".vue"));
  const folder = mkdtempSync(join(tmpdir(), "examples-"));
  try {
    writeFileSync(join(folder, "tsconfig.json"), JSON.stringify({ compilerOptions: COMPILER_OPTIONS, include: ["."], exclude: ["pure-program.config.ts"], ...(usesVue && { contentMappers: [{ package: "@vue/content-mapper" }] }) }));
    const [forVue, rulesForVue] = usesVue ? ["extends: [vue], runExternalCode: true, ", '"pure-modules": { allow: vueImports }'] : ["", ""];
    writeFileSync(join(folder, "pure-program.config.ts"), `import { browser, vue, vueImports } from "pure-program"; export default { effects: { platform: browser }, ${forVue}check: [{ rules: { ...${JSON.stringify(rules)}, ${rulesForVue} } }] };`);
    mkdirSync(join(folder, "node_modules"));
    for (const name of ["pure-program", ...packages, ...(usesVue ? ["vue", "@vue/content-mapper", "@typescript/native"] : [])]) {
      const link = join(folder, "node_modules", name);
      mkdirSync(dirname(link), { recursive: true });
      symlinkSync(join(DOCS, "node_modules", name), link, "junction");
    }
    for (const [name, text] of Object.entries(files)) writeFileSync(join(folder, name), text);
    const { stdout, stderr } = spawnSync(process.execPath, [COMMAND, "check"], { cwd: folder, encoding: "utf8" });
    const found = [...stdout.matchAll(/^(\S+?\.(?:ts|vue)):\d+:\d+ (.*) \[([a-z-]+)\]$/gm)].map(([line, file, , rule]) => ({ line, file, rule }));
    if (!/ problems? in /.test(stdout)) problems.push(stdout + stderr);
    return found;
  } finally {
    rmSync(folder, { recursive: true });
  }
};

const files = Object.fromEntries(examples.map(({ rule, kind, code }) => [`${rule}.${kind}.ts`, `${code}export {};\n`]));
const found = Map.groupBy(check({ ...files, "examples.d.ts": readFileSync(join(DOCS, "examples.d.ts"), "utf8") }, [], Object.fromEntries([...OFF_BY_DEFAULT].map((name) => [name, true]))), ({ file }) => file);
for (const { rule, kind } of examples) {
  const errors = found.get(`${rule}.${kind}.ts`) ?? [];
  if (kind === "Incorrect" && !errors.some((error) => error.rule === rule)) problems.push(`${rule}: the incorrect example does not give this error`);
  const others = errors.filter((error) => error.rule === rule || !OFF_BY_DEFAULT.has(error.rule));
  problems.push(...others.filter((error) => kind === "Correct" || error.rule !== rule).map(({ line }) => `Not expected: ${line}`));
}
for (const { name, files, reports } of EXAMPLES) {
  const errors = check(files, LIBRARIES, RULES);
  if (errors.map(({ rule }) => rule).sort().join() !== [...reports].sort().join()) problems.push(`Playground, "${name}": expected ${reports.join(", ") || "no errors"}, but got:`, ...errors.map(({ line }) => line));
}
for (const rule of Object.keys(CORRECTNESS_ERRORS)) {
  if (!HAS_OWN_PAGE.includes(rule) && examples.filter((example) => example.rule === rule).length !== 2) problems.push(`${rule}: it needs an incorrect and a correct example`);
}

for (const problem of problems) console.error(problem);
if (problems.length > 0) process.exit(1);
console.log(`${examples.length + EXAMPLES.length} examples, and each gives the errors that it should`);
