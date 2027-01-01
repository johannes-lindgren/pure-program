import { browser, defineConfig, vue, vueImports } from "pure-program";

/** For `pnpm check`. */
export default defineConfig({
  effects: { platform: browser, packages: "@repo/effects" },
  extends: [vue],
  runExternalCode: true,
  check: [
    // The entry point is there to do something.
    { rules: { "pure-modules": { allow: vueImports, scripts: [{ path: "src/main.ts" }] } } },
  ],
});
