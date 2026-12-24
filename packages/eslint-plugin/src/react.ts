import { react as settings } from "@pure-program/presets";

/** Checks the functions that React requires to be pure. The settings are what `pure-components` needs to know. */
export const react = {
  settings: { "pure-program": settings },
  rules: {
    "pure-program/pure-arguments": [
      "error",
      {
        // React can call these functions more than once, or skip them.
        react: {
          useMemo: [0],
          useReducer: [0, 2], // The reducer and the initializer.
          useState: [0],
          Dispatch: [0], // State setters: `setCount((count) => count + 1)`.
        },
      },
    ],
  },
} as const;
