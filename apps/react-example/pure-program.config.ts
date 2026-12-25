import { componentsAndHooks, defineConfig, react } from "pure-program";
import shared from "../../pure-program.config";

/** For `pnpm check`. */
export default defineConfig({
  extends: [shared, react],
  check: [
    // Optional: with `pure-modules`, importing a file must not do anything yet.
    { rules: { "allowed-effects": [componentsAndHooks], "pure-modules": true } },
    // The entry point is there to do something.
    { files: "src/main.tsx", rules: { "pure-modules": false } },
  ],
});
