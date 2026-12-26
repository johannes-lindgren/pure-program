# Built-ins catalog

What every function, constructor and accessor in standard JavaScript does besides returning a value. The data is in [`catalog.json`](catalog.json).

- `functions` is keyed by the name TypeScript gives the declaration, exactly as `nameOf` in `typescript-host.ts` returns it: `Array.push`, `ObjectConstructor.assign`, `new PromiseConstructor`.
- `withoutTypeScriptName` is keyed by JavaScript name. TypeScript 6.0 gives these no usable name: it does not declare them (`JSON.rawJSON`), or declares them in a nameless type (`new Intl.Locale`), or as a plain property.

An entry with no `effects` and no `mutates` is pure. Positions count declared parameters from 0, and a rest parameter covers every argument after it.

| Field | Meaning |
| --- | --- |
| `effects` | `sideEffect` or `unknown` (it has the effects of whatever it runs) |
| `touches` | Why it is a side effect: `clock`, `random`, `garbageCollection`, `sharedMemory`, `globalState`, `code` |
| `mutates` | What it changes: `"this"` or positions |
| `stores` | Arguments that, or values out of which, end up inside the changed object |
| `returns` | `new`, `this`, a position, `inside` (a value out of an object, or a window on its memory), `callback` (what the callback returned) or `primitive` |
| `shares` | The result is new, but holds these, or values out of them |
| `calls`, `later` | Callbacks that run during the call, or only afterwards |
| `environment` | Settings of the machine it reads: `locale`, `timeZone`, `dateParsing` (the engine's own rules for text that is not ISO) |
| `engine` | What can differ between engines or their versions: `math` (last digits), `localeData`, `timeZoneData`, `output`. Counted as pure |
| `implicit` | Code hidden in the values passed in that it can run: `convert` (`toString`, `valueOf`), `getters` (setters too), `iterate`, `then`, `toJSON`, `species`, `symbols`, `traps` (the functions in the handler of a proxy) |
| `unless` | When a purer answer holds, such as `new Date` with arguments. The entry itself has the least pure answer |
| `throws` | When it throws, or returns a rejected promise, for arguments of the right type. The checker counts this as an effect |
| `throwsUnless` | What rules that out, if the checker can see it in the call. `the types are right` and `nothing is frozen` count as always true |
| `contract` | An interface that user code implements, such as `Iterator.next`. Always `unknown` |
| `cautious` | Debatable, so the less pure answer was chosen |
| `rest`, `js`, `spec`, `note` | Position of the rest parameter, JavaScript name, section of the standard, remark |

Proxies can run code for any use of an object. That is left out of `implicit`.

## For the checker

- `returns: "inside"` for `subarray`, `new DataView` and `new Uint8Array(buffer)` is deliberate: writing to the result changes the original, so it must not count as an object of the function's own.
- `Iterator.map` and the like have `mutates: ["this"]` with a callback in `later`: both happen as the result is read.
- Names such as `new DurationConstructor` (Temporal) lack their namespace, because `nameOf` returns them that way. Only trust them from TypeScript's own library.
- `structuredClone`, timers, `console` and `URL` are not in the standard, so they are in the lists for [platforms](#platforms).

## Platforms

Functions that are not part of JavaScript are in separate lists, in the same format. The exported platforms `browser`, `node`, and `cloudflare` contain the effects from these lists:

| File | Contents |
| --- | --- |
| `shared.json` | Functions that browsers, Node.js, and Cloudflare Workers all have, such as `fetch`. Part of every platform |
| `browser.json` | Functions that only browsers have |
| `node.json` | Functions that only Node.js has |
| `cloudflare.json` | Functions that only Cloudflare Workers have |

In these lists, `effects` names the effects, such as `network`. The key of a function in a module starts with the name of the module, without `node:`, as in `path.join`. Functions that are missing are unknown.

`node.d.ts` and `cloudflare.d.ts` declare these functions for the analysis of libraries, which cannot use the types that a project has installed.

## Tests

`npm install`, then `npm test`, with Node.js 26 or later.

- `names.test.js` fails when TypeScript declares a function that is not in the catalog.
- `platforms.test.js` fails when a list for a platform contains a name that `@types/node`, `@cloudflare/workers-types`, or the DOM types of TypeScript do not declare.
- `behaviour.test.js` runs the functions on the examples in `samples.js` and compares what they change, store, share, call and return. It passes in objects that log hidden code being run, and repeats everything in another time zone and language.

What the tests cannot show: `effects`, `touches`, `engine` and `throws` come from reading the standard. For `implicit`, the test finds kinds that are missing, not ones that are too many. Functions without an example, mostly generators, `eval` and the newest iterator methods, were not run.
