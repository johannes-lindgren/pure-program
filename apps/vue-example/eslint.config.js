import purity from "@pure-program/eslint-plugin";
import rules from "@pure-program/example-rules";
import typescriptParser from "@typescript-eslint/parser";
import { vueImports } from "pure-program";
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
    settings: {
      // `@vue/content-mapper` makes TypeScript from .vue files, for the rules about correctness.
      "pure-program": { ...purity.configs.vue.settings["pure-program"], runExternalCode: true },
    },
    rules: {
      ...purity.configs.vue.rules,
      "example/pure-computed": "error",
      // The entry point is there to do something.
      "pure-program/pure-modules": ["error", { allow: vueImports, scripts: [{ path: "src/main.ts" }] }],
    },
  },
];
