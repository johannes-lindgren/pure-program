import { noUnusedPureCall } from "./no-unused-pure-call.js";
import { pureArrayCallbacks } from "./pure-array-callbacks.js";
import { pureByName } from "./pure-by-name.js";
import { pureComputed } from "./pure-computed.js";

const plugin = {
  meta: { name: "@pure-program/example-rules", version: "0.0.0" },
  rules: {
    "no-unused-pure-call": noUnusedPureCall,
    "pure-array-callbacks": pureArrayCallbacks,
    "pure-by-name": pureByName,
    "pure-computed": pureComputed,
  },
};

export default plugin;
