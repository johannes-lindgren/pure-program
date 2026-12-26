import purity from "@pure-program/eslint-plugin";
import parser from "@typescript-eslint/parser";

export default [
  { ignores: ["dist"] },
  {
    files: ["src/**/*.ts"],
    languageOptions: {
      parser,
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
    plugins: { "pure-program": purity },
    rules: {
      ...purity.configs.correctness.rules,
      "pure-program/require-pure": "error",
      // The entry point is there to do something.
      "pure-program/pure-modules": ["error", { scripts: [{ path: "src/main.ts" }] }],
    },
  },
];
