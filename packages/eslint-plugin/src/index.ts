import { pureArguments } from "./pure-arguments.js";
import { pureComponents } from "./pure-components.js";
import { pureModules } from "./pure-modules.js";
import { react } from "./react.js";
import { requirePure } from "./require-pure.js";
import { vue } from "./vue.js";

const plugin = {
  meta: { name: "@pure-program/eslint-plugin", version: "0.0.0" },
  rules: {
    "pure-arguments": pureArguments,
    "pure-components": pureComponents,
    "pure-modules": pureModules,
    "require-pure": requirePure,
  },
  configs: { react, vue },
};

export default plugin;
