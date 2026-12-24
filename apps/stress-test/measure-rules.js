/**
 * Compares the time that each rule takes, in one generated app.
 *
 * TypeScript only finds the types that a rule asks for, and then remembers them.
 * So the first rule that asks pays for the others. That is why each rule also
 * runs alone, and why all rules run together in two orders.
 *
 *     node measure-rules.js [repetitions] [files]
 */
import { execFileSync } from "node:child_process";
import { generate } from "./generate.js";

const NO_RULES = "types, no rules";
const ORDERS = ["pure-program last", "pure-program first"];
const RULES = [
  "pure-program/pure-arguments",
  "pure-program/require-pure",
  "pure-program/pure-components",
  "pure-program/pure-modules",
  "@typescript-eslint/no-floating-promises",
  "@typescript-eslint/no-misused-promises",
  "@typescript-eslint/no-unsafe-assignment",
  "@typescript-eslint/no-unsafe-argument",
  "@typescript-eslint/no-unnecessary-type-assertion",
];

const repetitions = Number(process.argv[2] ?? 3);
const files = Number(process.argv[3] ?? 1000);
const { root, lines } = generate(files, 1);
const setups = [NO_RULES, "typed", ...ORDERS, ...RULES];
const runs = new Map(setups.map((setup) => [setup, []]));

for (let repetition = 0; repetition < repetitions; repetition++) {
  for (const setup of repetition % 2 === 0 ? setups : setups.toReversed()) {
    const run = JSON.parse(execFileSync(process.execPath, [`${import.meta.dirname}/lint.js`, root, setup], { encoding: "utf8" }));
    runs.get(setup).push(run);
    console.error(`${setup}: ${run.seconds.toFixed(1)} s`);
  }
}

const median = (values) => values.toSorted((a, b) => a - b)[Math.floor(values.length / 2)];
const seconds = (setup) => median(runs.get(setup).map((run) => run.seconds));
const time = (setup, rule) => median(runs.get(setup).map((run) => run.times[rule] ?? 0));

console.log(`${files} files, ${lines} lines. Median of ${repetitions} runs, in seconds.`);
console.log(`Without any rule: ${seconds(NO_RULES).toFixed(1)}. Only typescript-eslint: ${seconds("typed").toFixed(1)}. ${ORDERS.map((order) => `${order}: ${seconds(order).toFixed(1)}`).join(". ")}.\n`);
console.log("| Rule | Whole lint with only this rule | Rule, alone | Rule, pure-program last | Rule, pure-program first |");
console.log("| --- | ---: | ---: | ---: | ---: |");
for (const rule of RULES) {
  const cells = [seconds(rule), time(rule, rule), ...ORDERS.map((order) => time(order, rule))];
  console.log(`| \`${rule}\` | ${cells.map((cell) => cell.toFixed(1)).join(" | ")} |`);
}
