/**
 * Compares the time in the rules of typescript-eslint and of pure-program when
 * the types are already loaded, so that no rule pays for the others.
 *
 * Each run is a new process that lints the app three times. The first time only
 * loads the types that typescript-eslint asks for.
 *
 *     node measure-warm.js [repetitions] [files]
 */
import { execFileSync } from "node:child_process";
import { generate } from "./generate.js";

const THEIRS = "only typescript-eslint";
const OURS = "only pure-program";

const repetitions = Number(process.argv[2] ?? 3);
const files = Number(process.argv[3] ?? 1000);
const { root, lines } = generate(files, 1);
const runs = [];

for (let repetition = 0; repetition < repetitions; repetition++) {
  const output = execFileSync(process.execPath, [`${import.meta.dirname}/lint.js`, root, THEIRS, THEIRS, OURS], { encoding: "utf8" });
  const [, theirs, ours] = output.trim().split("\n").map((line) => JSON.parse(line).times);
  runs.push({ theirs, ours });
  console.error(`Run ${repetition + 1} of ${repetitions} is done`);
}

const sum = (values) => values.reduce((total, value) => total + value, 0);
const median = (values) => values.toSorted((a, b) => a - b)[Math.floor(values.length / 2)];

console.log(`${files} files, ${lines} lines, with the types loaded. Median of ${repetitions} runs.\n`);
console.log("| Rules | Seconds |");
console.log("| --- | ---: |");
const row = (name, secondsOf) => console.log(`| ${name} | ${median(runs.map(secondsOf)).toFixed(1)} |`);
row("All of `recommendedTypeChecked`", ({ theirs }) => sum(Object.values(theirs)));
row("All of pure-program", ({ ours }) => sum(Object.values(ours)));
for (const rule of Object.keys(runs[0].ours)) row(`\`${rule}\``, ({ ours }) => ours[rule]);
