import effects from "@repo/effects";
import { browser, componentsAndHooks, defineConfig, react, reactImports } from "pure-program";

/** For `pnpm check`. */
export default defineConfig({
  effects: { platform: browser, packages: effects },
  extends: [react],
  check: [
    // Optional: with `pure-modules`, importing a file must not do anything yet.
    // The entry point is there to do something.
    { rules: { "allowed-effects": [componentsAndHooks], "pure-modules": { allow: reactImports, scripts: [{ path: "src/main.tsx" }] } } },
  ],
});
