/** The same rules as in `eslint-types.config.js`, and ours about purity. */
import purity from "@pure-program/eslint-plugin";
import types from "./eslint-types.config.js";

export default [
  ...types,
  {
    plugins: { "pure-program": purity },
    ...purity.configs.react,
    rules: {
      "pure-program/allowed-effects": purity.configs.react.rules["pure-program/allowed-effects"],
      "pure-program/require-pure": "error",
      "pure-program/pure-modules": "error",
    },
  },
];
