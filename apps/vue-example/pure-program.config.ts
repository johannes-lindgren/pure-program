import { defineConfig, vue, vueImports } from "pure-program";
import shared from "../../pure-program.config";

/** For `pnpm check`. */
export default defineConfig({
  extends: [shared, vue],
  check: [
    // The entry point is there to do something.
    { rules: { "pure-modules": { allow: vueImports, scripts: [{ path: "src/main.ts" }] } } },
  ],
});
