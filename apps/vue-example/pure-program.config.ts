import { defineConfig, vue } from "pure-program";
import shared from "../../pure-program.config";

/** For `pnpm check`. */
export default defineConfig({
  extends: [shared, vue],
  check: [
    { rules: { "pure-modules": true } },
    // The entry point is there to do something.
    { files: "src/main.ts", rules: { "pure-modules": false } },
  ],
});
