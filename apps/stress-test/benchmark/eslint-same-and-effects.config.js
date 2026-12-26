/** The rules of `eslint-same.config.js`, and ours about effects. */
import effects from "@pure-program/eslint-plugin";
import same from "./eslint-same.config.js";

export default [
  ...same,
  {
    plugins: { "pure-program": effects },
    ...effects.configs.react,
    rules: {
      "pure-program/allowed-effects": effects.configs.react.rules["pure-program/allowed-effects"],
      "pure-program/require-pure": "error",
      "pure-program/pure-modules": "error",
    },
  },
];
