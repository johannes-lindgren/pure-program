/** ESLint with the rules of typescript-eslint that need types. It runs in the folder of the generated app. */
import tseslint from "typescript-eslint";

export default [
  { files: ["**/*.{ts,tsx}"] },
  ...tseslint.configs.recommendedTypeChecked,
  { languageOptions: { parserOptions: { projectService: true, tsconfigRootDir: process.cwd() } } },
];
