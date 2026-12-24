import purity from "@pure-program/eslint-plugin";
import parser from "@typescript-eslint/parser";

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
      // Optional: rendering a component must be pure too, apart from hooks.
      "pure-program/pure-components": "error",
      // Optional: importing a file must not do anything yet.
      "pure-program/pure-modules": "error",
    },
  },
  // The entry point is there to do something.
  { files: ["src/main.tsx"], rules: { "pure-program/pure-modules": "off" } },
];
