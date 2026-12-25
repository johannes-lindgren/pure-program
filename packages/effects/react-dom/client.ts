// Made by `pure-program generate`. An entry that you change needs `reviewed`, or it is written over.
import type { LibraryEffects } from "pure-program";

export default {
  package: "react-dom",
  version: "19.3.1",
  checker: "0.0.0",
  format: 9,
  productionOnly: true,
  platform: "browser",
  dependencies: {
    react: "19.3.1",
    scheduler: "0.28.0",
  },
  files: {
    ".": {
      digest: "sha256-Ilmi2T1X2JBEBgHE8kkkbAgxMT09N4cIEWAgJSgCkDI",
      names: ["cjs/react-dom-client.production.js", "cjs/react-dom.production.js", "client.js", "index.js"],
    },
    react: {
      digest: "sha256-fsl3dhoGRYUqD97wNd6ndVyt5KMo4Vp1k-us1QKggks",
      names: ["cjs/react.production.js", "index.js"],
    },
    scheduler: {
      digest: "sha256-AKTOK4mUSLeGjQKaisQaleodNbwJL3wwbh_eVNeMTWY",
      names: ["cjs/scheduler.production.js", "index.js"],
    },
  },
  import: { effects: ["dom", "log", "random", "readsMutable", "sideEffect", "throws", "time", "unknown"] },
  commonJs: true,
  functions: {
    createRoot: { effects: ["readsMutable", "sideEffect", "throws", "unknown", { mutates: 0 }, { escapes: 1 }], params: { 0: { runs: "now" }, "*": { runs: "later" } }, passesOn: [0], passesOnInside: [0], returns: "new" },
    hydrateRoot: { effects: ["readsMutable", "sideEffect", "throws", "time", "timer", "unknown", { mutates: 0 }, { escapes: 0 }, { escapes: 1 }, { escapes: 2 }], params: { 0: { runs: "now" }, "*": { runs: "later" } }, passesOn: [0], passesOnInside: [0], returns: "new" },
  },
} satisfies LibraryEffects;
