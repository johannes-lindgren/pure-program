import { browser, defineConfig, vue } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
  extends: [vue],
  check: [{ files: "src/parts/*.ts", rules: { "pure-modules": true } }],
});
