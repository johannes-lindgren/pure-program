import { browser, defineConfig, escapes, param } from "pure-program";

export default defineConfig({
  effects: {
    platform: browser,
    packages: {
      "src/outbox.ts": { functions: { enqueue: { effects: ["network", escapes(param(0))], returns: "primitive" } } },
    },
  },
});
