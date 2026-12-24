// Made by `pure-program generate`. An entry that you change needs `reviewed`, or it is written over.
import type { LibraryEffects } from "pure-program";

export default {
  package: "react-dom",
  version: "19.3.1",
  checker: "0.0.0",
  format: 4,
  productionOnly: true,
  platform: "browser",
  dependencies: {
    react: "19.3.1",
    scheduler: "0.28.0",
  },
  import: { effects: ["readsMutable", "sideEffect", "throws", "unknown"] },
  commonJs: true,
  functions: {
    createRoot: { effects: ["readsMutable", "sideEffect", "throws", "unknown"], mutates: [0], calls: [0], passesOn: [0], passesOnInside: [0], returns: "new" },
    hydrateRoot: { effects: ["readsMutable", "sideEffect", "throws", "unknown"], mutates: [0, 1], calls: [0], passesOn: [0], passesOnInside: [0], returns: "new" },
  },
} satisfies LibraryEffects;
