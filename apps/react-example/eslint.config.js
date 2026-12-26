import purity from "@pure-program/eslint-plugin";
import parser from "@typescript-eslint/parser";
import { reactImports } from "pure-program";

export default [
  { ignores: ["dist"] },
  {
    files: ["src/**/*.{ts,tsx}"],
    languageOptions: {
      parser,
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
    plugins: { "pure-program": purity },
    ...purity.configs.react,
    rules: {
      ...purity.configs.react.rules,
      // Optional: importing a file must not do anything yet.
      // The entry point is there to do something.
      "pure-program/pure-modules": ["error", { allow: reactImports, scripts: [{ path: "src/main.tsx" }] }],
    },
  },
];
