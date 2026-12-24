import type { PuritySettings, WrittenEffects } from "@pure-program/analysis";

/** Not every version of React has all of these. */
const PURE: WrittenEffects = { effects: [], throws: false, mutates: [], optional: true };

/** Importing these changes things, but nothing that matters to an app. */
const IMPORT = { effects: [] } as const;

/** Calling these does nothing during a render, other than reading or keeping what React keeps track of. */
const HOOK: WrittenEffects = { ...PURE, effects: ["react:hook"] };

/** It keeps what it gets, or calls it after the render. */
const LATER: WrittenEffects["params"] = { "*": { runs: "later" } };

/** Rendering what these return runs the component that was passed, and nothing else. */
const COMPONENT = { effects: [], throws: false, mutates: [], keeps: [0], keepsInside: [] } as const;

/** React can call these more than once, or skip them. If they return a function, that is only kept. */
const PURE_CALLBACK = { runs: "now", allow: [], returns: { runs: "later" } } as const;

/** What the checker has to know about React, and what to take on trust. */
export const react: PuritySettings = {
  effects: {
    react: {
      import: IMPORT,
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
        Dispatch: { ...PURE, effects: ["sideEffect"], params: { 0: { runs: "later", allow: [] } } },
        // For `pure-modules`: a module can create these when it is imported.
        createContext: { ...PURE, returns: { ...COMPONENT, keeps: [], optional: true, inside: { Provider: { ...COMPONENT, keeps: [] }, Consumer: { ...COMPONENT, keeps: [] } } } }, // Since version 19, the context itself is a component too.
        createElement: { ...PURE, params: LATER }, // Like JSX, this only passes the props on.
        forwardRef: { ...PURE, params: LATER, returns: COMPONENT },
        lazy: { ...PURE, params: LATER, returns: COMPONENT },
        memo: { ...PURE, params: LATER, returns: COMPONENT },
      },
    },
    "react/*": { import: IMPORT },
    "react-dom": { import: IMPORT },
    "react-dom/*": { import: IMPORT },
  },
  react: true,
  mutable: { react: ["MutableRefObject", "RefObject"] },
};
