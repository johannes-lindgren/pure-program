import { allowedEffects } from "./allowed-effects.js";
import { correctness, correctnessRules } from "./correctness.js";
import { pureModules } from "./pure-modules.js";
import { react } from "./react.js";
import { requirePure } from "./require-pure.js";
import { vue } from "./vue.js";

const plugin = {
  meta: { name: "@pure-program/eslint-plugin", version: "0.0.0" },
  rules: {
    "allowed-effects": allowedEffects,
    "pure-modules": pureModules,
    "require-pure": requirePure,
    ...correctnessRules,
  },
  configs: { correctness, react, vue },
};

export default plugin;
