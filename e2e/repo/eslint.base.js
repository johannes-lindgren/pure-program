import purity from "@pure-program/eslint-plugin";
import parser from "@typescript-eslint/parser";

export const config = (folder, settings = {}) => [
  { ignores: ["dist", "effects", "*.config.*"] },
  {
    files: ["**/*.{ts,tsx}"],
    languageOptions: { parser, parserOptions: { projectService: true, tsconfigRootDir: folder } },
    settings: { "pure-program": settings },
    plugins: { "pure-program": purity },
    rules: { "pure-program/pure-modules": "error", "pure-program/require-pure": "error" },
  },
];
