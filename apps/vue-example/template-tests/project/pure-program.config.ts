import effects from "@repo/effects";
import { browser, defineConfig, vue, vueImports } from "pure-program";

export default defineConfig({
  extends: [{ effects: { packages: effects } }, vue],
  effects: {
    platform: browser,
    packages: {
      "./src/effects.ts": { functions: { onIdle: { effects: ["timer"], params: { 0: { runs: "later", effects: ["readsReactive"] } } } } },
    },
  },
  check: [{ rules: { "allowed-effects": [{ functions: /Reducer$/, allow: [], message: "Reducers must be pure." }], "pure-modules": { allow: vueImports } } }],
});
