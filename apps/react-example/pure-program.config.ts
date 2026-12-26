import { componentsAndHooks, defineConfig, react, reactImports } from "pure-program";
import shared from "../../pure-program.config";

/** For `pnpm check`. */
export default defineConfig({
  extends: [shared, react],
  check: [
    // Optional: with `pure-modules`, importing a file must not do anything yet.
    // The entry point is there to do something.
    { rules: { "allowed-effects": [componentsAndHooks], "pure-modules": { allow: reactImports, scripts: [{ path: "src/main.tsx" }] } } },
  ],
});
