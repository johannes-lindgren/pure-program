import { join } from "node:path";
import type { TestProjectConfiguration } from "vitest/config";

const standIn = (name: string): string => join(import.meta.dirname, name);

/** Runs the same tests with ESLint on TypeScript 6, and with the checker of `pure-program check` on 7. `--project check` runs only one of them. */
export const projects: TestProjectConfiguration[] = [
  { extends: true, test: { name: "eslint" } },
  ...["check", "rust"].map((name): TestProjectConfiguration => ({
    extends: true,
    test: { name, setupFiles: ["@pure-program/typescript/seven"], env: { CHECKER: name } },
    resolve: {
      alias: [
        { find: /^eslint$/, replacement: standIn("eslint.ts") },
        { find: /^@typescript-eslint\/rule-tester$/, replacement: standIn("rule-tester.ts") },
        { find: /^@typescript-eslint\/parser$/, replacement: standIn("parser.ts") },
        { find: /^typescript$/, replacement: "@pure-program/typescript" },
      ],
    },
  })),
];
