import { defineConfig, vue, vueImports } from "pure-program";
import shared from "../../../pure-program.config";

export default defineConfig({
  extends: [shared, vue],
  effects: {
    "./src/effects.ts": { functions: { onIdle: { effects: ["timer"], params: { 0: { runs: "later", effects: ["readsReactive"] } } } } },
  },
  check: [{ rules: { "allowed-effects": [{ functions: /Reducer$/, allow: [], message: "Reducers must be pure." }], "pure-modules": { allow: vueImports } } }],
});
