/**
 * Compares lint time and memory with and without pure-program, in apps of several
 * sizes. Each run is a new process, and the setups take turns.
 *
 *     node measure.js [repetitions]
 */
import { execFileSync } from "node:child_process";
import { cpus, totalmem } from "node:os";
import { generate } from "./generate.js";

const COMPARED = ["untyped", "typed", "typed + pure-program", "typed + all of pure-program"];

/** Number of files, share of the features that use `useMemo`, and what to run. */
const CASES = [
  [250, 1, COMPARED],
  [1000, 1, COMPARED],
  [1000, 0.1, ["typed + pure-program"]],
  [2000, 1, ["typed", "typed + pure-program"]],
];

const repetitions = Number(process.argv[2] ?? 3);
const apps = CASES.map(([files, share, setups]) => ({ files, share, setups, ...generate(files, share) }));
const runs = new Map();

for (let repetition = 0; repetition < repetitions; repetition++) {
  for (const { root, setups, problems } of apps) {
    // Every other round goes backwards, so that no setup is always first.
    for (const setup of repetition % 2 === 0 ? setups : setups.toReversed()) {
      const run = JSON.parse(execFileSync(process.execPath, [`${import.meta.dirname}/lint.js`, root, setup], { encoding: "utf8" }));
      const found = run.problems["pure-program/allowed-effects"] ?? 0;
      if (found !== (setup.includes("pure-program") ? problems : 0)) throw new Error(`${setup} found ${found} of ${problems} problems`);
      const key = `${root} ${setup}`;
      runs.set(key, [...(runs.get(key) ?? []), run]);
      console.error(`${key}: ${run.seconds.toFixed(1)} s`);
    }
  }
}

const median = (values) => values.toSorted((a, b) => a - b)[Math.floor(values.length / 2)];
const range = (values) => `${Math.min(...values).toFixed(1)}–${Math.max(...values).toFixed(1)}`;

console.log(`${cpus()[0].model}, ${cpus().length} cores, ${Math.round(totalmem() / 2 ** 30)} GB, Node.js ${process.version}`);
console.log(`Median of ${repetitions} runs, with the lowest and highest time.\n`);
console.log("| Files | Lines | Features with `useMemo` | Setup | Seconds | Range | Memory (MB) |");
console.log("| ---: | ---: | ---: | --- | ---: | ---: | ---: |");
for (const { root, files, lines, share, setups } of apps) {
  for (const setup of setups) {
    const results = runs.get(`${root} ${setup}`);
    const seconds = results.map((run) => run.seconds);
    const memory = median(results.map((run) => run.megabytes));
    console.log(
      `| ${files} | ${lines} | ${share * 100}% | ${setup} | ${median(seconds).toFixed(1)} | ${range(seconds)} | ${Math.round(memory)} |`,
    );
  }
}
