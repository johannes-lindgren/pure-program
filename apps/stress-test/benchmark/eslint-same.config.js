/** ESLint with the rules that `pure-program check` has too. `measure-check.js` writes them to the folder of the generated app, where this runs. */
import { readFileSync } from "node:fs";
import tseslint from "typescript-eslint";

export default [
  { files: ["**/*.{ts,tsx}"] },
  tseslint.configs.base,
  {
    languageOptions: { parserOptions: { projectService: true, tsconfigRootDir: process.cwd() } },
    rules: JSON.parse(readFileSync("eslint-rules.json", "utf8")),
  },
];
