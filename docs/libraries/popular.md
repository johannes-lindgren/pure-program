# Package survey

The repository contains a test that analyses the import of 120 popular packages at fixed versions, without any overrides.

To permit the import of a package with side effects, use [`allow`](../guide/pure-modules.md#permit-effects).

## Pure (79)

`@babel/runtime/helpers/extends`, `@floating-ui/core`, `@floating-ui/dom`, `@mobily/ts-belt`, `@preact/signals-core`, `@standard-schema/spec`, `@tanstack/query-core`, `@tanstack/react-query`, `ansi-regex`, `big.js`, `clone`, `clsx`, `color-name`, `colord`, `cookie`, `css-what`, `d3-array`, `d3-color`, `date-fns`, `dayjs`, `deepmerge`, `dequal`, `entities`, `es-toolkit`, `escape-string-regexp`, `eventemitter3`, `fast-deep-equal`, `fast-json-stable-stringify`, `hash-wasm`, `hoist-non-react-statics`, `hono`, `immer`, `inherits`, `internmap`, `invariant`, `is-plain-object`, `jotai`, `json-stringify-safe`, `kleur`, `lodash.debounce`, `lru-cache`, `mitt`, `ms`, `nanoid`, `neverthrow`, `object-assign`, `optics-ts`, `p-limit`, `path-to-regexp`, `picocolors`, `picomatch`, `preact`, `prop-types`, `proxy-compare`, `pure-parse`, `purify-ts`, `radash`, `rambda`, `react`, `react-is`, `remeda`, `reselect`, `robust-predicates`, `rxjs`, `safe-buffer`, `strip-ansi`, `superstruct`, `supports-color`, `tiny-invariant`, `tiny-warning`, `true-myth`, `ts-pattern`, `tslib`, `use-sync-external-store/shim`, `uuid`, `valibot`, `xstate`, `yallist`, `zustand`

To verify the result, each of these packages was imported in Node.js while monitoring the clock, `Math.random`, the console, timers, `globalThis`, and the built-in objects. Only tslib had an effect, because [Node.js loads a different build](./index.md#builds-for-each-environment).

## Side effect (28)

Importing these packages has a side effect:

| Package | Reason |
| --- | --- |
| `@reduxjs/toolkit` | redux calls `Math.random` |
| `redux` | Calls `Math.random` to name its first action |
| `minimatch` | Calls `Math.random` |
| `axios` | Calls `Math.random` |
| `three` | Calls `Math.random` |
| `lodash` | Reads the clock |
| `lodash.merge` | Reads the clock |
| `lodash-es` | Reads the clock |
| `d3-scale` | d3-time reads the clock with `new Date` |
| `luxon` | Formats the current time to test whether a time zone exists |
| `scheduler` | Reads the clock, and opens a message channel |
| `express` | depd changes `Error.prepareStackTrace` |
| `vue` | Sets global variables |
| `pinia` | Imports vue, which sets global variables |
| `vue-router` | Imports vue, which sets global variables |
| `zod` | Keeps its registry in a global variable |
| `arktype` | Keeps its registry in a global variable |
| `nanostores` | Sets a global variable |
| `lit` | Sets global variables |
| `regenerator-runtime` | Sets a global variable |
| `react-router` | Sets `window.__reactRouterVersion` |
| `react-dom` | Calls React DevTools if installed |
| `semver` | Calls `console.error`, depending on the environment variable `NODE_DEBUG` |
| `color-convert` | Sets a property on functions of another module |
| `culori` | Fills an array in another module |
| `solid-js` | Sets variables of other modules |
| `debug` | Reads its configuration from browser storage or the environment |
| `lodash.isequal` | Calls `process.binding` |

## Not proven (13)

The checker could not determine the effects of importing these packages, so it reports them:

| Package | Reason |
| --- | --- |
| `yup` | property-expr uses a constructor function, for which TypeScript 7 has no types |
| `fp-ts` | Functions behave differently for each number of arguments |
| `ramda` | Looks up methods by name on untyped arguments |
| `effect` | Runs its own schemas and layers on import, through functions that it looks up by name |
| `io-ts` | The compiled form of `export *` could read a getter |
| `d3-interpolate` | Converts an argument to a number, which could call a custom `toString` |
| `decimal.js` | Creates its constructor dynamically |
| `@noble/hashes/sha2.js` | Writes to arrays shared between calls |
| `marked` | Builds regular expressions with an object that returns itself |
| `mutative` | Its iterators call functions that it looks up by name |
| `qs` | get-intrinsic looks up built-in functions by name, and can create one from a string |
| `ky` | Creates a request to detect browser features |
| `graphql` | Calls functions that it looks up by name |

## Repeat the survey

To run the analysis again, use these commands:

```sh
pnpm --filter libraries check          # All packages, or only those that you name
pnpm --filter libraries check-more     # 163 further packages, which are installed first
```

The results are in `apps/libraries/results.json`. A test fails if they change.
