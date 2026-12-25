import { defineConfig } from "vitest/config";
import { projects } from "../eslint-plugin/test/checker/vitest.js";

export default defineConfig({
  test: {
    // The first test of a file waits until TypeScript has read the standard library.
    testTimeout: 30_000,
    // On CI, typescript-eslint reads each file only once, but the tests write new files as they go.
    env: { TSESTREE_SINGLE_RUN: "false" },
    projects,
  },
});
