import effects from "@repo/effects";
import { defineConfig, vue, vueImports } from "pure-program";

export default defineConfig({
  extends: [{ effects }, vue],
  effects: {
    "./src/effects.ts": { functions: { onIdle: { effects: ["timer"], params: { 0: { runs: "later", effects: ["readsReactive"] } } } } },
  },
  check: [{ rules: { "allowed-effects": [{ functions: /Reducer$/, allow: [], message: "Reducers must be pure." }], "pure-modules": { allow: vueImports } } }],
});
