# Popular packages

`apps/libraries` has 120 popular packages with fixed versions, and `results.json` there says what importing each of them does, with nothing trusted. A test compares that with what the checker finds, so a package that stops passing is noticed, and so is one that starts to. `pnpm --filter libraries check-more` does the same for 163 more, which it installs in a folder of their own first.

If you accept what importing a package does, add it to [`allow`](../guide/pure-modules.md#accept-effects) of the rule.

## Pure (79)

`@babel/runtime/helpers/extends`, `@floating-ui/core`, `@floating-ui/dom`, `@mobily/ts-belt`, `@preact/signals-core`, `@standard-schema/spec`, `@tanstack/query-core`, `@tanstack/react-query`, `ansi-regex`, `big.js`, `clone`, `clsx`, `color-name`, `colord`, `cookie`, `css-what`, `d3-array`, `d3-color`, `date-fns`, `dayjs`, `deepmerge`, `dequal`, `entities`, `es-toolkit`, `escape-string-regexp`, `eventemitter3`, `fast-deep-equal`, `fast-json-stable-stringify`, `hash-wasm`, `hoist-non-react-statics`, `hono`, `immer`, `inherits`, `internmap`, `invariant`, `is-plain-object`, `jotai`, `json-stringify-safe`, `kleur`, `lodash.debounce`, `lru-cache`, `mitt`, `ms`, `nanoid`, `neverthrow`, `object-assign`, `optics-ts`, `p-limit`, `path-to-regexp`, `picocolors`, `picomatch`, `preact`, `prop-types`, `proxy-compare`, `pure-parse`, `purify-ts`, `radash`, `rambda`, `react`, `react-is`, `remeda`, `reselect`, `robust-predicates`, `rxjs`, `safe-buffer`, `strip-ansi`, `superstruct`, `supports-color`, `tiny-invariant`, `tiny-warning`, `true-myth`, `ts-pattern`, `tslib`, `use-sync-external-store/shim`, `uuid`, `valibot`, `xstate`, `yallist`, `zustand`

Each package that passes was also imported in Node.js, while watching the clock, `Math.random`, the console, timers, `globalThis` and the built-in objects. Only tslib did something, because Node.js loads another file than the one that is checked. See [Which file is checked](./index.md#which-file-is-checked).

## With a real effect (28)

| Package | Why |
| --- | --- |
| `@reduxjs/toolkit` | redux calls Math.random |
| `redux` | calls Math.random to name its first action |
| `minimatch` | calls Math.random |
| `axios` | calls Math.random |
| `three` | calls Math.random |
| `lodash` | reads the clock |
| `lodash.merge` | reads the clock |
| `lodash-es` | reads the clock |
| `d3-scale` | d3-time reads the clock with `new Date` |
| `luxon` | formats the current time to find out whether a time zone exists |
| `scheduler` | reads the clock, and opens a message channel |
| `express` | depd changes Error.prepareStackTrace |
| `vue` | sets global variables |
| `pinia` | imports vue, which sets global variables |
| `vue-router` | imports vue, which sets global variables |
| `zod` | keeps its registry in a global variable |
| `arktype` | keeps its registry in a global variable |
| `nanostores` | sets a global variable |
| `lit` | sets global variables |
| `regenerator-runtime` | sets a global variable |
| `react-router` | sets window.__reactRouterVersion |
| `react-dom` | calls the React DevTools if they are there |
| `semver` | calls console.error, depending on the environment variable NODE_DEBUG |
| `color-convert` | sets a property on functions of another module |
| `culori` | fills a list in another module |
| `solid-js` | sets variables of other modules |
| `debug` | reads which names to log from the browser's storage or the environment |
| `lodash.isequal` | calls process.binding |

## Not proven (13)

| Package | Why |
| --- | --- |
| `yup` | property-expr has a class in the old style of JavaScript, for which TypeScript 7 has no types |
| `fp-ts` | functions that behave differently for each number of arguments, with functions inside of what they get |
| `ramda` | calls methods that it looks up by name, on arguments without a type |
| `effect` | runs its own schemas and layers on import, through functions that are looked up by name |
| `io-ts` | what TypeScript writes for `export *` could read a getter |
| `d3-interpolate` | turns an argument into a number, which could be a color with a `toString` |
| `decimal.js` | creates numbers through a constructor that it makes with a function |
| `@noble/hashes/sha2.js` | writes to lists that it shares between calls |
| `marked` | builds regular expressions with an object that returns itself |
| `mutative` | its iterators call functions that it looks up by name |
| `qs` | get-intrinsic looks up functions of JavaScript by name, and can create one from text |
| `ky` | creates a request to see what the browser supports |
| `graphql` | runs functions that it looks up by name in a list |

## Run it again

`pnpm --filter libraries check` does this for all of them. You can add the names of some packages.
