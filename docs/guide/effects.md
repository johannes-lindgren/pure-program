# Effects

An effect is anything that a function does besides returning a value. The checker infers the effects of each function and refers to them by name. The names are used in [tags](./tags.md#list-effects), in the [`allowed-effects`](#restrict-effects-by-name) rule, and in [descriptions of library functions](../libraries/callbacks.md).

## General effects

These effects do not depend on a specific function:

| Effect | Meaning |
| --- | --- |
| `sideEffect` | Mutates outer state, or has another side effect without a name of its own |
| `readsMutable` | Reads [mutable state](./pure-functions.md#mutable-state) |
| `readsReactive` | Reads a [reactive value](../frameworks/vue.md#reactive-values) |
| `throws` | Can [throw](./errors.md), or return a promise that rejects |
| `unknown` | Calls code that cannot be followed |

## Built-in functions

Calls to these functions of browsers, Node.js, and Cloudflare Workers have effects with names of their own:

| Effect | Functions |
| --- | --- |
| `random` | `Math.random` |
| `time` | `Date.now`, `new Date()`, `performance.now` |
| `log` | `console.log` and the other methods of `console` |
| `network` | `fetch`, and reading a response with `text`, `json`, and similar methods |
| `storage` | `getItem`, `setItem`, `removeItem`, and `clear` of `localStorage` and `sessionStorage` |
| `timer` | `setTimeout`, `setInterval`, `requestAnimationFrame`, `queueMicrotask`, and the functions that cancel them |
| `dom` | `addEventListener`, `removeEventListener`, `dispatchEvent`, `alert`, `confirm`, `prompt` |

These names apply only to calls. Assigning to `document.title` is a `sideEffect`, and reading `window.innerWidth` is `readsMutable`. Functions that the checker does not recognize are `unknown`, and so are functions of an [environment](./environments.md) that the config does not name.

Effects are bound to the declaration of a function, not to its name. If you define your own `fetch`, the checker analyses your implementation.

## Custom effects

You can define names for the effects of library functions, such as `react:hook`. To rename the effects of a built-in function, use `globals`. An entry replaces the default list:

```ts
effects: {
  ...effects,
  globals: {
    "Math.random": { effects: ["math:random"] },
    "console.debug": { effects: [] }, // Allowed everywhere
    fetch: { effects: ["api", "throws"] },
  },
},
```

A name may contain any characters except spaces, commas, and parentheses. `mutates` and `escapes` always need an argument.

Every named effect is an error for `@pure`, so naming an effect never makes a function pure.

## Restrict effects by name

A [tag](./tags.md) applies to one function. The `allowed-effects` rule applies to all functions whose names match a pattern:

```ts
export default defineConfig({
  environment: browser,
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

- `functions` is a regular expression. Without it, the entry applies to all functions.
- `allow` lists the permitted effects, including those of called functions, in the format of [`effects`](../libraries/callbacks.md). An unknown effect name is an error.
- `message` replaces the list of permitted effects in the error message.

In ESLint, functions are matched [with a selector](./eslint.md#restrict-effects).
