# Effects

An effect is anything that a function does besides returning a value. The checker infers the effects of each function and refers to them by name. The names are used in [tags](./tags.md#list-effects), in the [`allowed-effects`](#restrict-effects-by-name) rule, and in [descriptions of library functions](../libraries/callbacks.md).

## General effects

These effects do not depend on a specific function:

| Effect | Meaning |
| --- | --- |
| `sideEffect` | Has a side effect without a name of its own, or mutates outer state that the checker cannot name |
| `readsMutable` | Reads [mutable state](./pure-functions.md#mutable-state) |
| `readsReactive` | Reads a [reactive value](../frameworks/vue.md#reactive-values) |
| `throws` | Can [throw](./errors.md), or return a promise that rejects |
| `unknown` | Calls code that cannot be followed |

## Mutations

A mutation states what the function changes. Functions exported by `pure-program` create these effects:

| Effect | The function mutates |
| --- | --- |
| `mutates(param(0))` | The argument at this position, starting at 0, or anything inside it |
| `mutates(thisObject)` | The object of a method |
| `mutates(global("fetch"))` | `window.fetch`. For a property of another global object, include the path, as in `document.title` |
| `mutates(variable("cache", "src/api.ts"))` | A variable outside the function, or anything inside its value, with the file relative to the config |

`escapes(param(0))` and `escapes(thisObject)` state that the function [retains](./tags.md#list-effects) an argument after the call.

A caller that created the argument has no effect itself, because no other code can observe the mutation. A mutation of a global object or a variable is an effect of every caller.

Each function returns a plain object with a `kind`, which is also the format of [effect files](../libraries/index.md):

```json
{ "kind": "mutates", "target": { "kind": "global", "name": "fetch" } }
```

In a list of permitted effects:

- `sideEffect` permits every mutation of a global object or a variable.
- `*` in the name of a global stands for one property: `mutates(global("document.*"))` permits `document.title = "Cart"`.

To forbid mutations in all code, use [`forbidden-effects`](./globals.md).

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

These names apply only to calls. Assigning to `document.title` is a [mutation](#mutations), and reading `window.innerWidth` is `readsMutable`. Functions that the checker does not recognize are `unknown`, and so are functions of a [platform](./platforms.md) that the config does not name.

Effects are bound to the declaration of a function, not to its name. If you define your own `fetch`, the checker analyses your implementation.

## Custom effects

You can define names for the effects of library functions, such as `react:hook`. To rename the effects of a built-in function, use `effects.globals`. An entry replaces the default list:

```ts
effects: {
  platform: browser,
  globals: {
    "Math.random": { effects: ["math:random"] },
    "console.debug": { effects: [] }, // Allowed everywhere
    fetch: { effects: ["api", "throws"] },
    "analytics.track": { effects: ["network"], params: { "*": { runs: "later" } } }, // Not built in
  },
},
```

`globals` also describes global functions that are not built in, such as those of a script on the page. The function must be declared as a global in TypeScript, for example with `declare const analytics: { track(event: string): void }`. A method is named after its variable or its class. Its entry has [the same fields](../libraries/trust.md#fields) as that of a library function. A misspelt name of a built-in object, such as `Math.randon`, is an error. A misspelt name of another function has no effect, so the function stays `unknown`.

A name may contain any characters except spaces, commas, and parentheses. `mutates` and `escapes` always need an argument.

Every named effect is an error for `@pure`, so naming an effect never makes a function pure.

## Restrict effects by name

A [tag](./tags.md) applies to one function. The `allowed-effects` rule applies to all functions whose names match a pattern:

```ts
export default defineConfig({
  effects: { platform: browser },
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
