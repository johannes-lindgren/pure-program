// Made by `pure-program generate`. An entry that you change needs `reviewed`, or it is written over.
import type { LibraryEffects } from "pure-program";

export default {
  package: "clsx",
  version: "2.1.1",
  checker: "0.0.0",
  format: 5,
  productionOnly: true,
  platform: "browser",
  dependencies: {},
  import: { effects: [] },
  functions: {
    clsx: { effects: [], callbacks: { "*": { runs: "later" } }, returns: "primitive" },
    default: { effects: [], callbacks: { "*": { runs: "later" } }, returns: "primitive" },
  },
} satisfies LibraryEffects;
