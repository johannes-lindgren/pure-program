/**
 * Compares `pure-program check` with what it replaces: `tsc` 6, and ESLint with
 * typescript-eslint and all rules of pure-program. Each run is a new process,
 * and they take turns.
 *
 *     node measure-check.js [repetitions] [files]
 */
import { spawnSync } from "node:child_process";
import { writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { cpus, totalmem } from "node:os";
import { join } from "node:path";
import { generate } from "./generate.js";

const require = createRequire(import.meta.url);
const TSC = require.resolve("typescript/bin/tsc");
const COMMAND = join(import.meta.dirname, "node_modules/pure-program/bin/pure-program.js");
const LINT = join(import.meta.dirname, "lint.js");

const repetitions = Number(process.argv[2] ?? 3);
const files = Number(process.argv[3] ?? 1000);
const { root, lines, problems } = generate(files, 1);
writeFileSync(
  join(root, "pure-program.config.ts"),
  `import { componentsAndHooks, defineConfig, react } from "pure-program";
import shared from "../../../../pure-program.config";

export default defineConfig({
  extends: [shared, react],
  check: [{ rules: { "pure-modules": true, "allowed-effects": [componentsAndHooks] } }],
});
`,
);

/** How many problems of pure-program are in the output, so that a faster run cannot be one that finds less. */
const countLinted = (output) => JSON.parse(output).problems["pure-program/allowed-effects"] ?? 0;
const countChecked = (output) => JSON.parse(output).filter(({ rule }) => rule === "allowed-effects").length;

const TYPES = "`tsc` 6";
const ESLINT = "ESLint with typescript-eslint";
const ESLINT_AND_OURS = "ESLint with typescript-eslint and pure-program";
const CHECK = "`pure-program check`";
const CHECK_ALONE = "`pure-program check --workers 0`";

/** The arguments for Node.js, and how many problems there should be. */
const setups = {
  [TYPES]: { args: [TSC, "--noEmit"], count: () => 0, expected: 0 },
  [ESLINT]: { args: [LINT, root, "typed"], count: countLinted, expected: 0 },
  [ESLINT_AND_OURS]: { args: [LINT, root, "typed + all of pure-program"], count: countLinted, expected: problems },
  [CHECK]: { args: [COMMAND, "check", "--json"], count: countChecked, expected: problems },
  [CHECK_ALONE]: { args: [COMMAND, "check", "--json", "--workers", "0"], count: countChecked, expected: problems },
};
const names = Object.keys(setups);
const runs = new Map(names.map((name) => [name, []]));

for (let repetition = 0; repetition < repetitions; repetition++) {
  for (const name of repetition % 2 === 0 ? names : names.toReversed()) {
    const { args, count, expected } = setups[name];
    const start = performance.now();
    const { status, stdout, stderr } = spawnSync(process.execPath, args, { cwd: root, encoding: "utf8", maxBuffer: 2 ** 30 });
    const seconds = (performance.now() - start) / 1000;
    // 1 stands for problems in the code.
    if (status !== 0 && status !== 1) throw new Error(`${name} failed: ${stdout}${stderr}`);
    const found = count(stdout);
    if (found !== expected) throw new Error(`${name} found ${found} of ${expected} problems`);
    runs.get(name).push(seconds);
    console.error(`${name}: ${seconds.toFixed(1)} s`);
  }
}

const median = (values) => values.toSorted((a, b) => a - b)[Math.floor(values.length / 2)];
const row = (name, seconds, range) => console.log(`| ${name} | ${seconds.toFixed(1)} | ${range} |`);

console.log(`${cpus()[0].model}, ${cpus().length} cores, ${Math.round(totalmem() / 2 ** 30)} GB, Node.js ${process.version}`);
console.log(`${files} files, ${lines} lines. Median of ${repetitions} runs, with the lowest and highest time.\n`);
console.log("| What | Seconds | Range |");
console.log("| --- | ---: | ---: |");
for (const [name, seconds] of runs) row(name, median(seconds), `${Math.min(...seconds).toFixed(1)}–${Math.max(...seconds).toFixed(1)}`);
const before = median(runs.get(TYPES)) + median(runs.get(ESLINT_AND_OURS));
console.log(`\n${TYPES} and ${ESLINT_AND_OURS} together take ${before.toFixed(1)} s: ${(before / median(runs.get(CHECK))).toFixed(1)} times as long as ${CHECK}.`);
