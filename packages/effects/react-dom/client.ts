// Made by `pure-program generate`. An entry that you change needs `reviewed`, or it is written over.
import type { LibraryEffects } from "pure-program";

export default {
  package: "react-dom",
  version: "19.3.1",
  checker: "0.0.0",
  format: 5,
  productionOnly: true,
  platform: "browser",
  dependencies: {
    react: "19.3.1",
    scheduler: "0.28.0",
  },
  import: { effects: ["dom", "log", "random", "readsMutable", "sideEffect", "time", "unknown"], throws: true },
  commonJs: true,
  functions: {
    createRoot: { effects: ["readsMutable", "sideEffect", "unknown"], throws: true, callbacks: { 0: { runs: "now" }, "*": { runs: "later" } }, mutates: [0], passesOn: [0], passesOnInside: [0], returns: "new" },
    hydrateRoot: { effects: ["readsMutable", "sideEffect", "time", "timer", "unknown"], throws: true, callbacks: { 0: { runs: "now" }, "*": { runs: "later" } }, mutates: [0, 1], passesOn: [0], passesOnInside: [0], returns: "new" },
  },
} satisfies LibraryEffects;
