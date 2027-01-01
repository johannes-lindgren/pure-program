/**
 * Times Oxlint, ESLint and `pure-program check` on the same app, each on its
 * own: first with one core, and then with four. Each run is a new process, and
 * the tools take turns.
 *
 * "Same rules" are those that all three have, and "all rules" are all of the
 * command. The typical setup and "everything" check an app that also uses
 * common libraries (stack.js).
 *
 *     node measure-check.js [repetitions] [files] [--eslint] [--json <file>]
 *
 * ESLint takes most of the time, so it only runs if you ask for it. With `--json`, the results are also written
 * to a file, which the documentation shows: docs/reference/benchmark.json.
 */
import { execFileSync, spawnSync } from "node:child_process";
import { readdirSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { availableParallelism, cpus, totalmem } from "node:os";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { CORRECTNESS_ERRORS } from "@pure-program/checker";
import tseslint from "typescript-eslint";
import { generate } from "./generate.js";
import { addStack } from "./stack.js";

const require = createRequire(import.meta.url);
const packageFolder = (name) => join(import.meta.dirname, "node_modules", name);
const versionOf = (name) => require(join(packageFolder(name), "package.json")).version;

const { values: options, positionals } = parseArgs({ allowPositionals: true, options: { eslint: { type: "boolean", default: false }, json: { type: "string" } } });
const repetitions = Number(positionals[0] ?? 3);
const files = Number(positionals[1] ?? 1000);
const { root, lines, problems } = generate(files, 1);
const features = readdirSync(join(root, "src"), { withFileTypes: true }).filter((entry) => entry.isDirectory());

// A package of its own, so that it has its own cache for libraries. That of the second one is deleted before each run.
const [stack, stackWithoutCache] = ["stack", "stack-without-cache"].map((name) => generate(files, 1, name).root);
const [added] = [stack, stackWithoutCache].map((folder) => {
  writeFileSync(join(folder, "package.json"), JSON.stringify({ name: "stack", private: true }));
  return addStack(folder, features.map(({ name }) => name));
});

// Each tool has to find these in every feature, so that a faster run cannot be one that skips files.
for (const folder of [root, stack, stackWithoutCache]) for (const { name } of features) {
  writeFileSync(
    join(folder, "src", name, "mistakes.ts"),
    `export const notANumber: number = "text";
export const anything: any = 1;
const save = (): Promise<void> => Promise.resolve();
export const start = (): void => {
  save();
};
`,
  );
}

const PREFIX = "@typescript-eslint/";
/** The rules that `recommendedTypeChecked` of typescript-eslint turns on, with their options. Oxlint has them too. */
const recommended = Object.entries(Object.assign({}, ...tseslint.configs.recommendedTypeChecked.map(({ rules }) => rules)))
  .filter(([, value]) => [value].flat()[0] !== "off");

/** The rules that both typescript-eslint and our command have. Those with another name in ours come with that name. */
const OTHER_NAMES = {
  "no-any": ["no-explicit-any"],
  "no-ts-comment": ["ban-ts-comment"],
  "no-unsafe-any": ["no-unsafe-argument", "no-unsafe-assignment", "no-unsafe-call", "no-unsafe-member-access", "no-unsafe-return"],
};
const inBoth = Object.keys(CORRECTNESS_ERRORS).flatMap((ours) => {
  const theirs = (OTHER_NAMES[ours] ?? [ours]).filter((name) => recommended.some(([rule]) => rule.replace(PREFIX, "") === name));
  return theirs.length > 0 ? [{ ours, theirs }] : [];
});
const onlyInOurs = Object.keys(CORRECTNESS_ERRORS).filter((rule) => !inBoth.some(({ ours }) => ours === rule));
const same = Object.fromEntries(recommended.filter(([rule]) => inBoth.some(({ theirs }) => theirs.includes(rule.replace(PREFIX, "")))));
const sameInOxlint = Object.fromEntries(Object.entries(same).map(([rule, value]) => [rule.replace(PREFIX, "typescript/"), value]));

const oxlintConfig = join(root, "oxlint.json");
writeFileSync(oxlintConfig, JSON.stringify({ plugins: ["typescript"], categories: { correctness: "off" }, rules: sameInOxlint }));
// benchmark/eslint-same.config.js reads it.
writeFileSync(join(root, "eslint-rules.json"), JSON.stringify(same));

const writeCheckConfig = (text) => (folder) => writeFileSync(join(folder, "pure-program.config.ts"), text);
const off = (names) => Object.fromEntries(names.map((name) => [name, false]));
const sameRules = writeCheckConfig(`import { browser, defineConfig } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
  check: [{ rules: ${JSON.stringify(off([...onlyInOurs, "typescript-options", "require-pure", "allowed-effects", "forbidden-effects"]))} }],
});
`);
const forPlugin = writeCheckConfig(`import { defineConfig, react } from "pure-program";
import shared from "../../pure-program.config";

export default defineConfig({ extends: [shared, react] });
`);
/** All rules that are on by default, except for the one about declarations of libraries. */
const typical = writeCheckConfig(`import { browser, componentsAndHooks, defineConfig, react } from "pure-program";

export default defineConfig({
  extends: [react],
  effects: { platform: browser },
  check: [{ rules: { "allowed-effects": [componentsAndHooks], "no-wrong-declaration": false, "no-wrong-effects": false } }],
});
`);
const everything = writeCheckConfig(`import { browser, componentsAndHooks, defineConfig, react, reactImports } from "pure-program";

export default defineConfig({
  extends: [react],
  effects: { platform: browser },
  check: [{ rules: { "allowed-effects": [componentsAndHooks], "pure-modules": { allow: reactImports, scripts: [{ path: "src/main.tsx" }] } } }],
});
`);

const TYPES = "type errors";
const ANY = "`any`";
const PROMISE = "floating promises";
const PURITY = "impure components";
const NAMES = {
  types: TYPES,
  "no-any": ANY,
  "no-explicit-any": ANY,
  "no-floating-promises": PROMISE,
  "allowed-effects": PURITY,
};
const EXPECTED = { [TYPES]: features.length, [ANY]: features.length, [PROMISE]: features.length, [PURITY]: problems };

/** These read the output of a tool, and give the name of the rule for each problem. */
const readTsc = (output) => output.match(/error TS2322/g)?.map(() => "types") ?? [];
const readEslint = (output) => JSON.parse(output).flatMap(({ messages }) => messages.map(({ ruleId }) => ruleId.split("/").at(-1)));
// Such as `typescript(no-explicit-any)`. A type error has the code of TypeScript.
const readOxlint = (output) =>
  JSON.parse(output).diagnostics.map(({ code }) => (/TS2322/.test(code) ? "types" : code.replace(/^.*\(|\)$/g, "")));
const readCheck = (output) => JSON.parse(output).runs[0].results.map(({ ruleId }) => ruleId);

const ESLINT = join(packageFolder("eslint"), "bin/eslint.js");
const eslint = (config) => (cores) => [
  ESLINT,
  ...["--config", join(import.meta.dirname, "benchmark", config)],
  ...["--concurrency", cores === 1 ? "off" : String(cores)],
  ...["--format", "json", "src"],
];
// The app is in `.gitignore`.
const oxlint = (cores) => [
  join(packageFolder("oxlint"), "bin/oxlint"),
  ...["--config", oxlintConfig, "--no-ignore", "--threads", String(cores), "--format", "json", "--type-aware", "--type-check", "src"],
];
// Every run checks all files, as the other tools do.
const check = (...args) => (cores) => [
  join(packageFolder("pure-program"), "bin/pure-program.js"),
  ...["check", "--no-cache", "--format", "sarif", "--workers", String(cores - 1), ...args],
];
const TSGOLINT = { OXLINT_TSGOLINT_PATH: join(packageFolder("oxlint-tsgolint"), "bin/tsgolint.js") };
const TSRS = { OXLINT_TSGOLINT_PATH: join(packageFolder("tsrs"), "bin/tsrs-lint") };

/** The arguments for Node.js, and what each finds. */
const setups = {
  "Oxlint, same rules (tsgolint)": { args: oxlint, env: TSGOLINT, read: readOxlint, finds: [TYPES, ANY, PROMISE] },
  "Oxlint, same rules (tsrs)": { args: oxlint, env: TSRS, read: readOxlint, finds: [TYPES, ANY, PROMISE] },
  "`pure-program check`, same rules": { prepare: sameRules, args: check(), read: readCheck, finds: [TYPES, ANY, PROMISE] },
  // The difference from "same rules" is the time for everything that the other tools do not check. For the chart on the start page.
  "`pure-program check`, all rules": { prepare: everything, args: check(), read: readCheck, finds: [TYPES, ANY, PROMISE, PURITY], findsMore: true, fillsCache: true },
  "`pure-program check --tsc`, same rules": { prepare: sameRules, args: check("--tsc"), read: readCheck, finds: [TYPES, ANY, PROMISE] },
  "ESLint, same rules": { args: eslint("eslint-same.config.js"), read: readEslint, finds: [ANY, PROMISE] },
  "ESLint, same rules with effects": {
    prepare: forPlugin,
    args: eslint("eslint-same-and-effects.config.js"),
    read: readEslint,
    finds: [ANY, PROMISE, PURITY],
  },
  ...Object.fromEntries(
    Object.entries({ typical, everything }).flatMap(([name, prepare]) => {
      // Not all effects of the libraries are known, so there are more errors than those that the app is generated with.
      const setup = { args: check(), read: readCheck, finds: [TYPES, ANY, PROMISE, PURITY], findsMore: true };
      const deleteCache = (folder) => rmSync(join(folder, "node_modules"), { recursive: true, force: true });
      return [
        [`\`pure-program check\`, ${name}`, { ...setup, folder: stack, prepare, fillsCache: true }],
        [
          `\`pure-program check\`, ${name}, first run`,
          { ...setup, folder: stackWithoutCache, prepare: (folder) => { prepare(folder); deleteCache(folder); } },
        ],
      ];
    }),
  ),
};

/** Limits this process, and with it those that it starts. Returns whether that worked. */
const limitTo = (cores) => {
  if (process.platform === "linux") {
    execFileSync("taskset", ["--all-tasks", "--cpu-list", "--pid", `0-${cores - 1}`, String(process.pid)], { stdio: "ignore" });
  } else if (process.platform === "win32") {
    execFileSync("powershell", ["-NoProfile", "-Command", `(Get-Process -Id ${process.pid}).ProcessorAffinity = ${2 ** cores - 1}`]);
  } else return false;
  return true;
};

const available = availableParallelism();
const coreCounts = [1, 4].filter((cores) => cores <= available);
const names = Object.keys(setups).filter((name) => options.eslint || !name.startsWith("ESLint"));
const runs = new Map();

const start = (name, cores) => {
  const { folder = root, prepare, args, env } = setups[name];
  prepare?.(folder);
  const options = { cwd: folder, env: { ...process.env, ...env }, encoding: "utf8", maxBuffer: 2 ** 30 };
  const before = performance.now();
  const result = spawnSync(process.execPath, args(cores), options);
  return { ...result, seconds: (performance.now() - before) / 1000 };
};

for (const name of names) if (setups[name].fillsCache) start(name, 4);

for (const cores of coreCounts) {
  if (!limitTo(cores)) console.error("This system cannot limit a process to some cores, so only the settings of the tools differ.");
  for (let repetition = 0; repetition < repetitions; repetition++) {
    for (const name of repetition % 2 === 0 ? names : names.toReversed()) {
      const { read, finds, findsMore = false } = setups[name];
      const { status, stdout, stderr, seconds } = start(name, cores);
      // 1 and 2 stand for problems in the code, depending on the tool. What was found says whether it worked.
      if (status !== 1 && status !== 2) throw new Error(`${name} failed: ${stdout}${stderr}`);
      const found = read(stdout).map((rule) => NAMES[rule] ?? rule);
      for (const problem of new Set([...found, ...Object.keys(EXPECTED)])) {
        const count = found.filter((other) => other === problem).length;
        const expected = finds.includes(problem) ? EXPECTED[problem] : 0;
        if (findsMore ? count < expected : count !== expected) throw new Error(`${name} found ${count} of ${expected} problems: ${problem}. ${stderr}`);
      }
      const key = `${name} ${cores}`;
      runs.set(key, [...(runs.get(key) ?? []), seconds]);
      console.error(`${cores} ${cores === 1 ? "core" : "cores"}, ${name}: ${seconds.toFixed(1)} s`);
    }
  }
}

const TOOLS = ["typescript7", "oxlint", "oxlint-tsgolint", "tsrs", "eslint", "typescript-eslint"];
const machine = { cpu: cpus()[0].model, cores: available, memory: Math.round(totalmem() / 2 ** 30), node: process.version };
const size = { files: files + features.length + 1, lines: lines + 7 * features.length };
const stackSize = { files: size.files + added.files, lines: size.lines + added.lines };
const rules = { typed: recommended.length, same: Object.keys(same).length, sameInOurs: inBoth.length, ownOnly: onlyInOurs.length };
const median = (values) => values.toSorted((a, b) => a - b)[Math.floor(values.length / 2)];
const cell = (values) => `${median(values).toFixed(1)} (${Math.min(...values).toFixed(1)}–${Math.max(...values).toFixed(1)})`;

console.log(`${machine.cpu}, ${machine.cores} cores, ${machine.memory} GB, Node.js ${machine.node}`);
console.log(TOOLS.map((name) => `${name} ${versionOf(name)}`).join(", "));
console.log(`${size.files} files, ${size.lines} lines. Median of ${repetitions} runs in seconds, with the lowest and highest time.\n`);
console.log(`| Tool | ${coreCounts.map((cores) => (cores === 1 ? "1 core" : `${cores} cores`)).join(" | ")} | Finds |`);
console.log(`| --- | ${coreCounts.map(() => "---:").join(" | ")} | --- |`);
for (const name of names) {
  console.log(`| ${name} | ${coreCounts.map((cores) => cell(runs.get(`${name} ${cores}`))).join(" | ")} | ${setups[name].finds.join(", ")} |`);
}
console.log(`\nSame rules: the ${rules.same} of the ${rules.typed} in \`recommendedTypeChecked\` of typescript-eslint that our command has too, there as ${rules.sameInOurs} rules.`);

if (options.json !== undefined) {
  const versions = Object.fromEntries(TOOLS.map((name) => [name, versionOf(name)]));
  const secondsOf = (name) =>
    coreCounts.map((cores) => {
      const values = runs.get(`${name} ${cores}`);
      return { cores, median: median(values), lowest: Math.min(...values), highest: Math.max(...values) };
    });
  const results = Object.fromEntries(names.map((name) => [name, secondsOf(name)]));
  const date = new Date().toISOString().slice(0, 10);
  // pnpm changes the folder, so a path is relative to where the command was run.
  const file = resolve(process.env.INIT_CWD ?? ".", options.json);
  writeFileSync(file, `${JSON.stringify({ date, repetitions, machine, versions, ...size, stack: stackSize, rules, results }, undefined, 2)}\n`);
}
