import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    // The first test of a file waits until TypeScript has read the standard library.
    testTimeout: 30_000,
    setupFiles: ["@pure-program/typescript/seven"],
  },
});
