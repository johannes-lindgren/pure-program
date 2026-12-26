import { browser, defineConfig } from "pure-program";

export default defineConfig({
  environment: browser,
  effects: {
    "src/outbox.ts": { functions: { enqueue: { effects: ["network", { escapes: 0 }], returns: "primitive" } } },
  },
});
