import type { FunctionEffects, PuritySettings } from "@pure-program/analysis";

const PURE: FunctionEffects = { effects: [] };

/** Calling these does nothing during a render, other than reading or keeping what React keeps track of. */
const HOOK: FunctionEffects = { effects: ["react:hook"] };

/** It keeps what it gets, or calls it after the render. */
const LATER: FunctionEffects["params"] = { "*": { runs: "later" } };

/** React can call these more than once, or skip them. */
const PURE_CALLBACK = { runs: "now", allow: [] } as const;

/** What the checker has to know about React, and what to take on trust. */
export const react: PuritySettings = {
  // Importing these changes things, but nothing that matters to an app.
  effects: {
    react: {
      import: PURE,
      functions: {
        use: HOOK,
        useActionState: { ...HOOK, params: LATER },
        // Calling what it returns is the same as calling what it got.
        useCallback: { ...HOOK, params: LATER, returns: { param: 0 } },
        useContext: HOOK,
        useDebugValue: HOOK,
        useDeferredValue: HOOK,
        useEffect: { ...HOOK, params: LATER },
        useEffectEvent: { ...HOOK, params: LATER },
        useId: HOOK,
        useImperativeHandle: { ...HOOK, params: LATER },
        useInsertionEffect: { ...HOOK, params: LATER },
        useLayoutEffect: { ...HOOK, params: LATER },
        useMemo: { ...HOOK, params: { 0: PURE_CALLBACK } },
        useOptimistic: HOOK,
        useReducer: { ...HOOK, params: { 0: PURE_CALLBACK, 2: PURE_CALLBACK } }, // The reducer and the initializer.
        useRef: HOOK,
        useState: { ...HOOK, params: { 0: PURE_CALLBACK } },
        useSyncExternalStore: { ...HOOK, params: LATER },
        useTransition: HOOK,
        // The type of a state setter: `setCount((count) => count + 1)`. These are not exported, so they go by that.
        Dispatch: { effects: ["sideEffect"], params: { 0: { runs: "later", allow: [] } } },
        // For `pure-modules`: a module can create these when it is imported.
        createContext: PURE,
        createElement: { ...PURE, params: LATER }, // Like JSX, this only passes the props on.
        forwardRef: { ...PURE, params: LATER },
        lazy: { ...PURE, params: LATER },
        memo: { ...PURE, params: LATER },
      },
    },
    "react/*": { import: PURE },
    "react-dom": { import: PURE },
    "react-dom/*": { import: PURE },
  },
  react: true,
  mutable: { react: ["MutableRefObject", "RefObject"] },
};
