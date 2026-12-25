import purity from "@pure-program/eslint-plugin";
import rules from "@pure-program/example-rules";
import typescriptParser from "@typescript-eslint/parser";
import vueParser from "vue-eslint-parser";

export default [
  { ignores: ["dist"] },
  {
    files: ["src/**/*.{ts,vue}"],
    languageOptions: {
      parser: vueParser,
      parserOptions: {
        parser: typescriptParser,
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
        extraFileExtensions: [".vue"],
      },
    },
    plugins: { example: rules, "pure-program": purity },
    ...purity.configs.vue,
    rules: {
      ...purity.configs.vue.rules,
      "example/pure-computed": "error",
      "pure-program/pure-modules": "error",
    },
  },
  // The entry point is there to do something.
  { files: ["src/main.ts"], rules: { "pure-program/pure-modules": "off" } },
];
