/**
 * Times TypeScript, Oxlint, ESLint and `pure-program check` on the same app,
 * each on its own: first with one core, and then with four. Each run is a new
 * process, and the tools take turns.
 *
 *     node measure-check.js [repetitions] [files] [--eslint] [--json <file>]
 *
 * ESLint takes most of the time, so it only runs if you ask for it. With `--json`, the results are also written
 * to a file, which the documentation shows: docs/reference/benchmark.json.
 */
import { execFileSync, spawnSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { availableParallelism, cpus, totalmem } from "node:os";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { CORRECTNESS_ERRORS } from "@pure-program/checker";
import tseslint from "typescript-eslint";
import { generate } from "./generate.js";

const require = createRequire(import.meta.url);
const packageFolder = (name) => join(import.meta.dirname, "node_modules", name);
const versionOf = (name) => require(join(packageFolder(name), "package.json")).version;

const { values: options, positionals } = parseArgs({ allowPositionals: true, options: { eslint: { type: "boolean", default: false }, json: { type: "string" } } });
const repetitions = Number(positionals[0] ?? 3);
const files = Number(positionals[1] ?? 1000);
const { root, lines, problems } = generate(files, 1);

// Each tool has to find these in every feature, so that a faster run cannot be one that skips files.
const features = readdirSync(join(root, "src"), { withFileTypes: true }).filter((entry) => entry.isDirectory());
for (const { name } of features) {
  writeFileSync(
    join(root, "src", name, "mistakes.ts"),
    `export const notANumber: number = "text";
export const anything: any = 1;
const save = (): Promise<void> => Promise.resolve();
export const start = (): void => {
  save();
};
`,
  );
}

/** Oxlint gets the same rules as ESLint, instead of its own defaults. */
const writeOxlintConfig = (name, configs, isMeant = () => true) => {
  const all = Object.assign({}, ...configs.map((config) => config.rules));
  const rules = Object.fromEntries(Object.entries(all).filter(([rule]) => isMeant(rule.replace("@typescript-eslint/", ""))));
  const on = Object.entries(rules).filter(([, value]) => [value].flat()[0] !== "off");
  const named = on.map(([rule, value]) => [rule.replace("@typescript-eslint/", "typescript/"), value]);
  const file = join(root, name);
  writeFileSync(file, JSON.stringify({ plugins: ["typescript"], categories: { correctness: "off" }, rules: Object.fromEntries(named) }));
  return { file, count: on.length };
};
const untyped = writeOxlintConfig("oxlint-untyped.json", tseslint.configs.recommended);
const typed = writeOxlintConfig("oxlint-typed.json", tseslint.configs.recommendedTypeChecked);

/** The rules that Oxlint and our command both have. Those with another name in ours come with that name. */
const OTHER_NAMES = {
  "no-any": ["no-explicit-any"],
  "no-ts-comment": ["ban-ts-comment"],
  "no-unsafe-any": ["no-unsafe-argument", "no-unsafe-assignment", "no-unsafe-call", "no-unsafe-member-access", "no-unsafe-return"],
};
const typedNames = JSON.parse(readFileSync(typed.file, "utf8")).rules;
const inBoth = Object.keys(CORRECTNESS_ERRORS).flatMap((ours) => {
  const theirs = (OTHER_NAMES[ours] ?? [ours]).filter((rule) => `typescript/${rule}` in typedNames || rule in typedNames);
  return theirs.length > 0 ? [{ ours, theirs }] : [];
});
const theirsInBoth = inBoth.flatMap(({ theirs }) => theirs);
const same = writeOxlintConfig("oxlint-same.json", tseslint.configs.recommendedTypeChecked, (rule) => theirsInBoth.includes(rule));

const writeCheckConfig = (text) => () => writeFileSync(join(root, "pure-program.config.ts"), text);
const withoutPurity = writeCheckConfig(`import { browser, defineConfig } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
  check: [{ rules: { "require-pure": false, "allowed-effects": false, "forbidden-effects": false } }],
});
`);
const onlyInOurs = Object.keys(CORRECTNESS_ERRORS).filter((rule) => !inBoth.some(({ ours }) => ours === rule));
const sameRules = writeCheckConfig(`import { browser, defineConfig } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
  check: [{ rules: ${JSON.stringify(Object.fromEntries(["require-pure", "allowed-effects", ...onlyInOurs].map((rule) => [rule, false])))} }],
});
`);
const withPurity = writeCheckConfig(`import { componentsAndHooks, defineConfig, react } from "pure-program";
import shared from "../../pure-program.config";

export default defineConfig({
  extends: [shared, react],
  check: [{ rules: { "pure-modules": true, "allowed-effects": [componentsAndHooks] } }],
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
const oxlint = (config, ...args) => (cores) => [
  join(packageFolder("oxlint"), "bin/oxlint"),
  ...["--config", config, "--no-ignore", "--threads", String(cores), "--format", "json", ...args, "src"],
];
const check = (...args) => (cores) => [
  join(packageFolder("pure-program"), "bin/pure-program.js"),
  ...["check", "--format", "sarif", "--workers", String(cores - 1), ...args],
];
const TSGOLINT = { OXLINT_TSGOLINT_PATH: join(packageFolder("oxlint-tsgolint"), "bin/tsgolint.js") };
const TSRS = { OXLINT_TSGOLINT_PATH: join(packageFolder("tsrs"), "bin/tsrs-lint") };

/** The arguments for Node.js, and what each finds. */
const setups = {
  "TypeScript 6": { args: () => [require.resolve("typescript/bin/tsc"), "--noEmit"], read: readTsc, finds: [TYPES] },
  "TypeScript 7.1": { args: () => [join(packageFolder("typescript7"), "bin/tsc"), "--noEmit"], read: readTsc, finds: [TYPES] },
  "Oxlint, rules without types": { args: oxlint(untyped.file), read: readOxlint, finds: [ANY] },
  "Oxlint, type-aware (tsgolint)": { args: oxlint(typed.file, "--type-aware"), env: TSGOLINT, read: readOxlint, finds: [ANY, PROMISE] },
  "Oxlint, type-aware (tsrs)": { args: oxlint(typed.file, "--type-aware"), env: TSRS, read: readOxlint, finds: [ANY, PROMISE] },
  "Oxlint, type-aware and type errors (tsgolint)": {
    args: oxlint(typed.file, "--type-aware", "--type-check"),
    env: TSGOLINT,
    read: readOxlint,
    finds: [TYPES, ANY, PROMISE],
  },
  "Oxlint, type-aware and type errors (tsrs)": {
    args: oxlint(typed.file, "--type-aware", "--type-check"),
    env: TSRS,
    read: readOxlint,
    finds: [TYPES, ANY, PROMISE],
  },
  "Oxlint, same rules (tsgolint)": {
    args: oxlint(same.file, "--type-aware", "--type-check"),
    env: TSGOLINT,
    read: readOxlint,
    finds: [TYPES, ANY, PROMISE],
  },
  "Oxlint, same rules (tsrs)": {
    args: oxlint(same.file, "--type-aware", "--type-check"),
    env: TSRS,
    read: readOxlint,
    finds: [TYPES, ANY, PROMISE],
  },
  "`pure-program check`, same rules": { prepare: sameRules, args: check(), read: readCheck, finds: [TYPES, ANY, PROMISE] },
  "ESLint, type-aware": { args: eslint("eslint-types.config.js"), read: readEslint, finds: [ANY, PROMISE] },
  "ESLint, type-aware and our plugin": {
    // Our plugin reads this file too.
    prepare: withPurity,
    args: eslint("eslint-types-and-purity.config.js"),
    read: readEslint,
    finds: [ANY, PROMISE, PURITY],
  },
  "`pure-program check`, without purity": { prepare: withoutPurity, args: check(), read: readCheck, finds: [TYPES, ANY, PROMISE] },
  "`pure-program check --tsc`, without purity": { prepare: withoutPurity, args: check("--tsc"), read: readCheck, finds: [TYPES, ANY, PROMISE] },
  "`pure-program check`": { prepare: withPurity, args: check(), read: readCheck, finds: [TYPES, ANY, PROMISE, PURITY] },
  "`pure-program check --tsc`": { prepare: withPurity, args: check("--tsc"), read: readCheck, finds: [TYPES, ANY, PROMISE, PURITY] },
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

for (const cores of coreCounts) {
  if (!limitTo(cores)) console.error("This system cannot limit a process to some cores, so only the settings of the tools differ.");
  for (let repetition = 0; repetition < repetitions; repetition++) {
    for (const name of repetition % 2 === 0 ? names : names.toReversed()) {
      const { prepare, args, env, read, finds } = setups[name];
      prepare?.();
      const start = performance.now();
      const { status, stdout, stderr } = spawnSync(process.execPath, args(cores), {
        cwd: root,
        env: { ...process.env, ...env },
        encoding: "utf8",
        maxBuffer: 2 ** 30,
      });
      const seconds = (performance.now() - start) / 1000;
      // 1 and 2 stand for problems in the code, depending on the tool. What was found says whether it worked.
      if (status !== 1 && status !== 2) throw new Error(`${name} failed: ${stdout}${stderr}`);
      const found = read(stdout).map((rule) => NAMES[rule] ?? rule);
      for (const problem of new Set([...found, ...Object.keys(EXPECTED)])) {
        const count = found.filter((other) => other === problem).length;
        const expected = finds.includes(problem) ? EXPECTED[problem] : 0;
        if (count !== expected) throw new Error(`${name} found ${count} of ${expected} problems: ${problem}. ${stderr}`);
      }
      const key = `${name} ${cores}`;
      runs.set(key, [...(runs.get(key) ?? []), seconds]);
      console.error(`${cores} ${cores === 1 ? "core" : "cores"}, ${name}: ${seconds.toFixed(1)} s`);
    }
  }
}

const TOOLS = ["typescript", "typescript7", "oxlint", "oxlint-tsgolint", "tsrs", "eslint", "typescript-eslint"];
const machine = { cpu: cpus()[0].model, cores: available, memory: Math.round(totalmem() / 2 ** 30), node: process.version };
const size = { files: files + features.length + 1, lines: lines + 7 * features.length };
const rules = { untyped: untyped.count, typed: typed.count, same: same.count, sameInOurs: inBoth.length, ownOnly: onlyInOurs.length };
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
console.log(`\nRules without types: the ${rules.untyped} of \`recommended\` in typescript-eslint. Type-aware: the ${rules.typed} of \`recommendedTypeChecked\`. Same rules: the ${rules.same} of those that our command has too, there as ${rules.sameInOurs} rules.`);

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
  writeFileSync(file, `${JSON.stringify({ date, repetitions, machine, versions, ...size, rules, results }, undefined, 2)}\n`);
}
