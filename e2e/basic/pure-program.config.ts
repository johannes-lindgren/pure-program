import { defineConfig, vue } from "pure-program";

export default defineConfig({
  extends: [vue],
  check: [{ files: "src/parts/*.ts", rules: { "pure-modules": true } }],
});
