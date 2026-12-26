# Custom ESLint rules

`@pure-program/eslint-utils` provides the effect analysis to your own rules:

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

`createPurityRule` creates an ordinary ESLint rule whose `create` function receives a second argument:

| Member | Result |
| --- | --- |
| `purityOf(node)` | `"pure"`, `"impure"`, or `"unknown"`, for a function or a reference to one |
| `purityOfCall(node)` | The same for a call, including the callbacks passed to it |
| `effectsOf(node)` | All [effects](../guide/effects.md) of a function |
| `effectsBesides(node, allowed)` | The effects that are not in the list, each with its reason |
| `namedEffects` | All names of effects, both built-in and from the settings |
| `restrictedIn(call)` | The callbacks in a call or JSX element whose [effects are restricted](../libraries/callbacks.md#parameters) |
| `promiseProblem(node)` | How a [promise](../guide/errors.md#promises) can reject, or `undefined` |
| `reason(node, effect?)` | Why a function is not pure, or has this effect, as text for a message, or `undefined` |
| `explain(node, effect?)` | The same as structured data |
| `importReason(statement)` | Why a top-level statement is not pure, as text for a message |
| `isFunction(node)` | Whether an expression is a function |
| `refersTo(node, functions)` | Whether an expression is one of these functions, by package: `{ react: ["useMemo"] }` |
| `tagProblem(node, tag)` | Why a function does not match a [tag](../guide/tags.md), or `undefined` |

In an existing rule, `getPurityServices(context)` returns the same object. The repository contains [four example rules](https://github.com/johannes-lindgren/pure-program/tree/main/packages/example-rules/src).

To permit some effects and report all others, use `effectsBesides` instead of a list of forbidden effects, because settings can add new names.
