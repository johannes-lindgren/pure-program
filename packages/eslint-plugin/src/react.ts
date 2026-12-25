import { componentsAndHooks, react as settings } from "@pure-program/presets";
import { correctness } from "./correctness.js";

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
    ...correctness.rules,
    "pure-program/allowed-effects": [
      "error",
      {
        selector: COMPONENTS_AND_HOOKS,
        allow: componentsAndHooks.allow,
        message: componentsAndHooks.message,
      },
    ],
  },
} as const;
