import { browser, defineConfig, escapes, param } from "pure-program";

export default defineConfig({
  environment: browser,
  effects: {
    "src/outbox.ts": { functions: { enqueue: { effects: ["network", escapes(param(0))], returns: "primitive" } } },
  },
});
