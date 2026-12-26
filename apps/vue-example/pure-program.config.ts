import effects from "@repo/effects";
import { defineConfig, vue, vueImports } from "pure-program";

/** For `pnpm check`. */
export default defineConfig({
  effects,
  extends: [vue],
  check: [
    // The entry point is there to do something.
    { rules: { "pure-modules": { allow: vueImports, scripts: [{ path: "src/main.ts" }] } } },
  ],
});
