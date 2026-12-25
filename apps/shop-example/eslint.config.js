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
      "pure-program/pure-modules": "error",
    },
  },
  // The entry point is there to do something.
  { files: ["src/main.ts"], rules: { "pure-program/pure-modules": "off" } },
];
