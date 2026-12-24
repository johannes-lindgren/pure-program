import { react as settings } from "@pure-program/presets";

/** A capital letter means a component, and `use` a hook. React's own plugin for ESLint goes by these names too. */
const NAMED = "[id.name=/^(?:[A-Z]|use(?:[A-Z0-9]|$))/]";

/** What can be around the function in `const Todo = memo(forwardRef(() => ...)) as Component`. */
const WRAPPERS = "/^(?:forwardRef|memo|observer)$/";
const AROUND = `:matches(CallExpression[callee.name=${WRAPPERS}], CallExpression[callee.property.name=${WRAPPERS}], TSAsExpression, TSNonNullExpression, TSSatisfiesExpression)`;

const COMPONENTS_AND_HOOKS = [
  `FunctionDeclaration${NAMED}`,
  `FunctionExpression${NAMED}`,
  ...[0, 1, 2, 3, 4, 5].map((depth) => `VariableDeclarator${NAMED} > ${`${AROUND} > `.repeat(depth)}:function`),
].join(", ");

/**
 * Checks the functions that React requires to be pure. The settings say what the
 * functions of React do, and which of them need a pure function, such as `useMemo`.
 */
export const react = {
  settings: { "pure-program": settings },
  rules: {
    "pure-program/allowed-effects": [
      "error",
      {
        selector: COMPONENTS_AND_HOOKS,
        // `readsReactive` is what hooks of other packages have, because of `react: true` in the settings.
        allow: ["react:hook", "readsReactive"],
        message: "Components and hooks may use other hooks, but have no other effects while they render.",
      },
    ],
  },
} as const;
