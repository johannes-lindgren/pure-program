import type { FunctionList, PuritySettings } from "@pure-program/analysis";

/** These do nothing during a render, other than reading values that React keeps track of. */
const HOOKS: FunctionList = {
  react: [
    "use",
    "useActionState",
    "useCallback",
    "useContext",
    "useDebugValue",
    "useDeferredValue",
    "useEffect",
    "useEffectEvent",
    "useId",
    "useImperativeHandle",
    "useInsertionEffect",
    "useLayoutEffect",
    "useMemo",
    "useOptimistic",
    "useReducer",
    "useRef",
    "useState",
    "useSyncExternalStore",
    "useTransition",
  ],
};

/** What the checker has to know about React, and what to take on trust. */
export const react: PuritySettings = {
  // Importing these changes things, but nothing that matters to an app.
  effects: {
    react: {
      import: "pure",
      // For `pure-modules`: a module can create these when it is imported.
      functions: { createContext: "pure", createElement: "pure", forwardRef: "pure", lazy: "pure", memo: "pure" },
    },
    "react/*": { import: "pure" },
    "react-dom": { import: "pure" },
    "react-dom/*": { import: "pure" },
  },
  react: true,
  reactive: { functions: HOOKS },
  later: {
    react: [
      "createElement", // Like JSX, this only passes the props on.
      "forwardRef",
      "lazy",
      "memo",
      "useActionState",
      "useCallback",
      "useEffect",
      "useEffectEvent",
      "useImperativeHandle",
      "useInsertionEffect",
      "useLayoutEffect",
      "useSyncExternalStore",
    ],
  },
  mutable: { react: ["MutableRefObject", "RefObject"] },
};
