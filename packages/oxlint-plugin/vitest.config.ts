import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    // A test runs the command and Oxlint several times, and each run reads the standard library.
    testTimeout: 60_000,
  },
});
