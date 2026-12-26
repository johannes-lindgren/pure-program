# Write your own ESLint rules

```ts
import { createPurityRule } from "@pure-program/eslint-utils";

export const pureReducers = createPurityRule({
  meta: {
    type: "problem",
    messages: { notPure: "A reducer must be pure, but this {{reason}}." },
    schema: [],
  },
  create: (context, purity) => ({
    "CallExpression[callee.name='createReducer'] > :function": (node) => {
      const reason = purity.reason(node);
      if (reason) context.report({ node, messageId: "notPure", data: { reason } });
    },
  }),
});
```

This is an ordinary ESLint rule with one more argument, which has:

| Method | Answer |
| --- | --- |
| `purityOf(node)` | `"pure"`, `"impure"` or `"unknown"`, for a function or a reference to one |
| `purityOfCall(node)` | The same for a call, including the functions that are passed to it |
| `effectsOf(node)` | Everything that a function does, see [Effects](../guide/effects.md) |
| `effectsBesides(node, allowed)` | The effects that are not in this list, each with its reason |
| `namedEffects` | The names that effects have by default or in the settings, such as `react:hook` |
| `restrictedIn(call)` | The functions that a call, or JSX, passes to where only some effects are [allowed](../libraries/callbacks.md) |
| `promiseProblem(node)` | How a [promise](../guide/errors.md#promises) can be rejected. Undefined if it never is |
| `reason(node, effect?)` | Why a function is not pure, or has this effect, as text for a message. Undefined if it is pure, or does not have it |
| `explain(node, effect?)` | The same as data |
| `importReason(statement)` | Why a statement at the top level of a module is not pure, as text for a message |
| `isFunction(node)` | Whether an expression is a function |
| `refersTo(node, functions)` | Whether an expression is one of these functions, by package: `{ react: ["useMemo"] }` |
| `tagProblem(node, tag)` | Why a function is not what a [tag](../guide/tags.md#the-four-tags-and-effects) says. Undefined if it is |

In an existing rule, `getPurityServices(context)` returns the same object. See [`packages/example-rules`](https://github.com/johannes-lindgren/pure-program/tree/main/packages/example-rules/src) for four complete rules.

## Rules about effects

If `allowed-effects` is not enough, a rule of your own can allow some [effects](../guide/effects.md) and report the others with `effectsBesides`. That is better than a list of effects to forbid, because the settings can add new names.

The example rule [`pure-computed`](https://github.com/johannes-lindgren/pure-program/blob/main/packages/example-rules/src/pure-computed.ts) uses this for Vue. A computed property may read reactive values, but nothing else that changes, because Vue would not update it:

```ts
const total = computed(() => items.value.length); // Fine
const label = computed(() => `${clicks} clicks`); // Reads `clicks`, which can change
```

