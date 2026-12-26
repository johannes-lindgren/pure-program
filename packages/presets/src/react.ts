import type { PuritySettings, WrittenEffects } from "@pure-program/analysis";

/** Not every version of React has all of these. */
const PURE: WrittenEffects = { effects: [], optional: true };

/** In production, importing these does nothing. */
const IMPORT = { effects: [] } as const;

/** Calling these does nothing during a render, other than reading or keeping what React keeps track of. */
const HOOK: WrittenEffects = { ...PURE, effects: ["react:hook"] };

/** It keeps what it gets, or calls it after the render. */
const LATER: WrittenEffects["params"] = { "*": { runs: "later" } };

/**
 * What a component may do while it renders. `readsReactive` is what hooks of other
 * packages have, because of `react` in the settings.
 */
export const DURING_RENDER = ["react:hook", "readsReactive"] as const;

const RENDERED = { runs: "later", effects: DURING_RENDER } as const;

/** A component that is passed. React calls the function, or creates an object with the class and calls `render` on that. */
const RENDERS = { ...RENDERED, returns: { runs: "later", inside: { render: RENDERED, shouldComponentUpdate: { runs: "later", effects: [] } } } } as const;

/** What creates an element. That does not run the component yet, but says that React will. */
const ELEMENT: WrittenEffects = { ...PURE, params: { 0: RENDERS, "*": { runs: "later" } } };

/** Rendering what these return runs the component that was passed, and nothing else. */
const COMPONENT = { effects: [], keeps: [0], keepsInside: [] } as const;

/** React can call these more than once, or skip them. If they return a function, that is only kept. */
const PURE_CALLBACK = { runs: "now", effects: [], returns: { runs: "later" } } as const;

/**
 * For `allow` of the rule `pure-modules`: what importing React DOM does. It calls the
 * React DevTools if they are there, of which the checker cannot know what they do.
 * Importing React itself does nothing.
 */
export const reactImports = [
  { path: "react-dom", effects: ["log", "unknown"] },
  { path: "react-dom/client", effects: ["dom", "log", "random", "sideEffect", "time", "unknown"] },
  { path: "react-dom/server", effects: ["log", "sideEffect", "unknown"] },
] as const;

/** What the checker has to know about React, and what to take on trust. */
export const react: PuritySettings = {
  effects: {
    packages: {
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
          Dispatch: { ...PURE, effects: ["sideEffect"], params: { 0: { runs: "later", effects: [] } } },
          // For `pure-modules`: a module can create these when it is imported.
          createContext: { ...PURE, returns: { ...COMPONENT, keeps: [], optional: true, inside: { Provider: { ...COMPONENT, keeps: [] }, Consumer: { ...COMPONENT, keeps: [] } } } }, // Since version 19, the context itself is a component too.
          createElement: ELEMENT,
          forwardRef: { ...PURE, params: LATER, returns: COMPONENT },
          // The component is checked here, and not where it is rendered.
          lazy: { ...PURE, params: { 0: { runs: "later", returns: { runs: "later", inside: { default: RENDERS } } } }, returns: { ...COMPONENT, keeps: [] } },
          memo: { ...PURE, params: LATER, returns: COMPONENT },
          // The classes that components can extend.
          Component: PURE,
          PureComponent: PURE,
          // The components that React has.
          Activity: PURE,
          Fragment: PURE,
          Profiler: PURE,
          StrictMode: PURE,
          Suspense: PURE,
        },
      },
      "react/jsx-runtime": { import: IMPORT, functions: { jsx: ELEMENT, jsxs: ELEMENT } },
      "react/jsx-dev-runtime": { import: IMPORT, functions: { jsxDEV: ELEMENT } },
      "react/*": { import: IMPORT },
    },
  },
  react: true,
  jsx: "react/jsx-runtime",
  mutable: { react: ["MutableRefObject", "RefObject"] },
};

/**
 * For the rule `allowed-effects`: what React requires of components and hooks. It goes by
 * the name: a capital letter means a component, and `use` a hook. React's own plugin for ESLint does the same.
 */
export const componentsAndHooks = {
  functions: /^(?:[A-Z]|use(?:[A-Z0-9]|$))/,
  /** What can be around the function, as in `const Todo = memo(forwardRef(() => ...))`. */
  wrappers: ["forwardRef", "memo", "observer"],
  allow: DURING_RENDER,
  message: "Components and hooks may use other hooks, but have no other effects while they render.",
} as const;
