import { defineConfig } from "vitest/config";

// The first test of a file waits until TypeScript has read the standard library.
export default defineConfig({ test: { testTimeout: 30_000 } });
