# Effects

An effect is what a function does besides returning a value. The checker finds out which effects each function has, and gives them names. You use these names to say what a function may do: in [a tag](./tags.md#list-the-effects), in the rule [`allowed-effects`](#allow-some-effects), and when you [describe a library](../libraries/callbacks.md).

## The names

| Effect | The function, or anything it calls |
| --- | --- |
| `sideEffect` | changes something outside, or does something else without a name of its own |
| `unknown` | does something that cannot be traced |
| `readsReactive` | reads a [reactive value](../frameworks/vue.md#reactive-values) |
| `readsMutable` | reads another value from outside that [changes](./pure-functions.md#values-that-change) |
| `throws` | can [throw an error](./errors.md), or give a promise that is rejected |

These have a name of their own by default:

| Effect | Functions |
| --- | --- |
| `random` | `Math.random` |
| `time` | `Date.now`, `new Date()`, `performance.now` |
| `log` | `console.log` and the other methods of `console` |
| `network` | `fetch`, and reading the response: `text`, `json` and the like |
| `storage` | `getItem`, `setItem`, `removeItem` and `clear` of `localStorage` and `sessionStorage` |
| `timer` | `setTimeout`, `setInterval`, `requestAnimationFrame`, `queueMicrotask`, and what clears them |
| `dom` | `addEventListener`, `removeEventListener`, `dispatchEvent`, `alert`, `confirm`, `prompt` |

This is only about calling these functions. `document.title = "a"` is a `sideEffect`, and `window.innerWidth` is `readsMutable`. Functions of the browser that the checker does not know are `unknown`.

## Names of your own

You can make up a name for functions of a library, such as `react:hook`. For functions of JavaScript and the browser, use `globals`. The list of an entry there replaces the default as a whole:

```ts
effects: {
  ...effects,
  globals: {
    "Math.random": { effects: ["math:random"] },
    "console.debug": { effects: [] }, // This is allowed everywhere
    fetch: { effects: ["api", "throws"] },
  },
},
```

A name can be any text without spaces, commas and parentheses. `mutates` and `escapes` always need to say which argument.

An effect belongs to where a function is declared, not to its name. If you write your own `fetch` or `useState`, the checker looks at what yours does. For `@pure` and for `pure-modules`, every named effect is an error, so giving something a name never makes it pass.

## Allow some effects

A [tag](./tags.md) is about one function. The rule `allowed-effects` is about all functions with a certain name. In [`pure-program.config.ts`](../reference/config.md):

```ts
export default defineConfig({
  check: [
    {
      files: "src/**",
      rules: {
        "allowed-effects": [
          { functions: /^load/, allow: ["network", "throws"] },
          { functions: /Reducer$/, allow: [], message: "Reducers run more than once." },
        ],
      },
    },
  ],
});
```

- `functions` is a regular expression for the names. Without it, the entry is about all functions.
- `allow` has everything that these functions may do, also through other functions, in the same format as [`effects`](../libraries/callbacks.md). All else is an error, and so is a name that no function has.
- `message` is what the error says after the reason. Without it, it lists what is allowed.

In ESLint, functions are picked [with a selector](./eslint.md#allow-some-effects).
