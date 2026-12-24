/**
 * Lints a generated app, and prints what it took as JSON.
 *
 *     node lint.js <directory> <setup> [more setups]
 *
 * Instead of a setup, it can be the name of a rule, to run that rule alone.
 *
 * More setups run after each other, with a line for each. They share one
 * TypeScript program, so the later ones start with the types that the earlier
 * ones asked for.
 */
import purity from "@pure-program/eslint-plugin";
import { ESLint } from "eslint";
import tseslint from "typescript-eslint";

const typed = (tsconfigRootDir) => ({ languageOptions: { parserOptions: { projectService: true, tsconfigRootDir } } });
const ours = { plugins: { "pure-program": purity }, ...purity.configs.react };

/** All rules of pure-program. The last three are not in the config for React. */
const ourRules = {
  ...ours.rules,
  "pure-program/require-pure": "error",
  "pure-program/pure-components": "error",
  "pure-program/pure-modules": "error",
};

/** ESLint runs the rules in the order of this object. */
const inOrder = (root, ...rules) => [
  ...tseslint.configs.recommendedTypeChecked.map(({ rules: _, ...config }) => config),
  typed(root),
  { ...ours, rules: Object.assign({}, ...rules) },
];
const theirRules = Object.assign({}, ...tseslint.configs.recommendedTypeChecked.map(({ rules }) => rules));

/** Each gives an ESLint config, for the directory of an app. */
export const setups = {
  untyped: () => [...tseslint.configs.recommended],
  typed: (root) => [...tseslint.configs.recommendedTypeChecked, typed(root)],
  "typed + pure-program": (root) => [...tseslint.configs.recommendedTypeChecked, typed(root), ours],
  // With the optional rules, which check every component and every module.
  "typed + all of pure-program": (root) => [
    ...tseslint.configs.recommendedTypeChecked,
    typed(root),
    ours,
    { rules: { "pure-program/pure-components": "error", "pure-program/pure-modules": "error" } },
  ],
  "types, no rules": (root) => inOrder(root),
  "only typescript-eslint": (root) => inOrder(root, theirRules),
  "only pure-program": (root) => inOrder(root, ourRules),
  "pure-program last": (root) => inOrder(root, theirRules, ourRules),
  "pure-program first": (root) => inOrder(root, ourRules, theirRules),
  "untyped + pure-program": (root) => [...tseslint.configs.recommended, typed(root), ours],
};

const [directory, ...names] = process.argv.slice(2);
const rules = { ...theirRules, ...ourRules };

const lint = async (setup) => {
  const config = setups[setup]?.(directory) ?? inOrder(directory, { [setup]: rules[setup] });
  const start = performance.now();
  const eslint = new ESLint({
    cwd: directory,
    overrideConfigFile: true,
    overrideConfig: [{ files: ["**/*.{ts,tsx}"] }, ...config],
    stats: true,
  });
  const results = await eslint.lintFiles("src");
  const seconds = (performance.now() - start) / 1000;

  const problems = {};
  /** Seconds that ESLint measured for each rule. */
  const times = {};
  for (const { messages, stats } of results) {
    for (const [rule, { total }] of stats.times.passes.flatMap((pass) => Object.entries(pass.rules ?? {}))) {
      times[rule] = (times[rule] ?? 0) + total / 1000;
    }
    for (const { ruleId, message } of messages) {
      // An error without a rule means that the setup is broken.
      if (!ruleId) throw new Error(message);
      problems[ruleId] = (problems[ruleId] ?? 0) + 1;
    }
  }
  // The unit is kilobytes.
  const megabytes = process.resourceUsage().maxRSS / 1024;
  return { seconds, megabytes, files: results.length, problems, times };
};

for (const name of names) console.log(JSON.stringify(await lint(name)));
