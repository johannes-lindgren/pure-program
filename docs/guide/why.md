<script setup>
import { data } from "../reference/benchmark.data.mjs";
import BenchmarkTable from "../.vitepress/components/BenchmarkTable.vue";

const speed = [
  { tool: "`pure-program check`, same rules", label: "pure-program check" },
  { tool: "Oxlint, same rules (tsrs)", label: "Oxlint, with tsrs" },
  { tool: "ESLint, same rules", label: "ESLint, with typescript-eslint" },
];
</script>

# Why pure-program

TypeScript checks that types fit together. It does not show whether a function throws, what else it does besides returning a value, or whether its types are true at run time. pure-program does, in the code that you already have.

## Hidden effects

Does this function throw?

```ts
import { toByteArray } from "base64-js";

export const sizeOf = (file: string): number => toByteArray(file).length;
```

The types do not say. In fact, `toByteArray` throws if the length of the text is not a multiple of four, which you notice only when the program runs:

- The tests pass, because their data is valid.
- A user opens a link with a truncated file, and the page fails to render.
- The error appears far from its cause, in whichever function happens to catch it.

To find this earlier, state in a comment that your function must be [pure](./pure-functions.md):

```ts
/** @pure */
export const sizeOf = (file: string): number => toByteArray(file).length;
```

pure-program follows the calls, including those into the JavaScript of libraries, and reports the problem:

```
src/files.ts:4:23 - error require-pure: This function must be `@pure`, but it calls `toByteArray`, which can throw.
```

Either catch the error, or state that the function can throw: `@effects throws`. The checker also follows [promises that reject](./errors.md#promises).

Throwing is one of many [effects](./effects.md). Others are reading the clock, sending a request, and using `localStorage`, which fails in a unit test or on a server. A pure function has none of them. It depends only on its arguments, so you can test it without mocks, call it on any platform, and reuse its result.

The check runs again whenever the code changes. If a new version of a library starts to throw or to use the network, you see which of your functions are affected.

## Mutations

The types also do not show whether a function changes its arguments:

```ts
/** @pure */
export const cheapest = (items: Item[]) =>
  items.sort((a, b) => a.price - b.price)[0];
```

`sort` changes the array itself, so a list on the page is suddenly in another order. pure-program tracks what each function changes, and reports this one:

```
src/items.ts:4:25 - error require-pure: This function must be `@pure`, but it calls `items.sort`.
```

With `toSorted`, the function is pure. `@pure` also forbids changes to shared objects, such as an assignment to `window.fetch`.

## Pure modules

Code can have side effects even if you call nothing. This file formats prices, but it imports another one:

```ts
import { track } from "./analytics";

export const formatPrice = (price: number) => `€${price.toFixed(2)}`;
export const buy = () => track("buy");
```

If `./analytics` starts a timer at the top level, every file that imports `formatPrice` starts it too:

- A test of `formatPrice` does not exit, because the timer is still running.
- The program can depend on the order of its imports.
- In a library, the timer runs in every application that uses it.

The rule [`pure-modules`](./pure-modules.md) reports such imports, however far away the cause is:

```
src/price.ts:1:1 - error pure-modules: Importing this file also imports `./analytics`, which calls `setInterval`.
```

This applies to your dependencies too, and has two more uses:

- **Tree shaking.** A bundler can safely remove an unused module only if importing it does nothing. The rule also [verifies `"sideEffects": false`](./pure-modules.md#libraries) in `package.json`.
- **Security.** An unexpected effect, such as a request on import, can be a sign of a compromised package. This is an additional layer, [not a guarantee](./limits.md#untrusted-code).

## Declarations of libraries

TypeScript trusts the declaration files (`.d.ts`) of a library, and does not compare them with its code. The package `currency-codes` declares `numbers(): number[]`:

```ts
import { numbers } from "currency-codes";

export const isKnown = (code: number) => numbers().includes(code);
```

In version 2.2.0, `numbers()` returns strings such as `"978"`:

- `isKnown(978)` is `false`, although 978 is the code of the euro.
- Neither TypeScript nor the running program gives an error.

pure-program compares the declaration with the JavaScript of the library:

```
src/currency.ts:3:42 - error no-wrong-declaration: The declarations of currency-codes are wrong: `numbers()[number]` is declared as `number`, but the code gives a string.
```

It reports only mistakes that it can prove, so it does not find [every wrong declaration](../correctness/wrong-declarations.md#limitations).

## Correct types

Types can also be wrong in your own code. TypeScript accepts both of these functions:

```ts
interface User { name: string }

export const parseUser = (text: string) => JSON.parse(text) as User;

export const isUser = (value: unknown): value is User =>
  typeof value === "object" && value !== null && "name" in value;
```

The first returns whatever the text contains. The second accepts `{ name: 5 }`, because it never checks the type of `name`. In both cases, `user.name.trim()` can fail later, in other code.

typescript-eslint has a rule for the type assertion, but not for the type guard. pure-program reports both:

```
src/user.ts:3:44 - error no-assertion: Nothing checks that this has the type `User`. Check it in code, or give the value the right type where it is made.
src/user.ts:5:41 - error no-unsafe-type-guard: This can return `true` without a check that `value.name` has the type `string`.
```

[Rules](../correctness/index.md) lists all kinds of code that it reports, with examples.

## Speed

pure-program is written in Rust, and is fast enough to check a whole project before each commit. These are the times for {{ data.files.toLocaleString("en") }} files with the same {{ data.rules.same }} type-aware rules in each tool:

<BenchmarkTable :rows="speed" />

Oxlint is about as fast, because it uses tsrs here too, a Rust port of TypeScript 7. Effects and the other rules take additional time: see [Performance](../reference/performance.md).

## Vue

pure-program reads [`.vue` files](../frameworks/vue.md), including their templates. It reports type errors and unsafe code there, such as a misspelt method in `{{ name.toUppercase() }}`.

Imported components are checked too. A wrong or missing prop is an error, and `pure-modules` reports a component that has side effects when it is imported.

## No syntax, no runtime

pure-program is only a development dependency. It reads your code and reports errors, and does not compile anything.

- **No syntax.** The only addition to your code is [`@pure` and `@effects`](./tags.md) in JSDoc comments. Your files remain ordinary TypeScript.
- **No runtime.** There is nothing to import, and nothing is added to your bundle.

Your framework, bundler, and editor stay as they are. You can [adopt the rules gradually](./adopting.md), and [remove pure-program again](./how-it-works.md#removal) without changing your code.

To validate data at run time, you can combine it with [PureParse](https://pureparse.dev), a library by the same author with similar principles: your own types come first, and functions are pure.
