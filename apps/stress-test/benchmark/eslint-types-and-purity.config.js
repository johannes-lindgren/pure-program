/** The same rules as in `eslint-types.config.js`, and all of ours. */
import purity from "@pure-program/eslint-plugin";
import types from "./eslint-types.config.js";

export default [
  ...types,
  {
    plugins: { "pure-program": purity },
    ...purity.configs.react,
    rules: {
      ...purity.configs.react.rules,
      "pure-program/require-pure": "error",
      "pure-program/pure-modules": "error",
    },
  },
];
