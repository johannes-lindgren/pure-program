import { browser, defineConfig } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
  check: [{ rules: { "no-var": false, "pure-modules": { scripts: [{ path: "src/main.ts" }] } } }],
});
