import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    // The first test of a file waits until TypeScript has read the standard library.
    testTimeout: 30_000,
    // The ESLint plugin runs on TypeScript 6, and the command on 7. `--project "TypeScript 7"` runs only one of them.
    projects: [
      { extends: true, test: { name: "TypeScript 6" } },
      { extends: true, test: { name: "TypeScript 7", setupFiles: ["@pure-program/typescript/seven"] } },
    ],
  },
});
