import purity from "@pure-program/eslint-plugin";
import examples from "@pure-program/example-rules";
import parser from "@typescript-eslint/parser";

export default [
  { ignores: ["dist"] },
  {
    files: ["src/**/*.ts"],
    languageOptions: {
      parser,
      parserOptions: { projectService: true, tsconfigRootDir: import.meta.dirname },
    },
    plugins: { "pure-program": purity, example: examples },
    rules: {
      "pure-program/require-pure": "error",
      "example/no-unused-pure-call": "error",
      "example/pure-array-callbacks": "error",
      "example/pure-by-name": ["error", { pattern: "^format" }],
    },
  },
];
