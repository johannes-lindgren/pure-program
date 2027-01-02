# Getting started

`pure-program` checks TypeScript projects for type errors, unsafe code, and unwanted side effects.

::: warning
The package is not yet published to npm. Until then, [build it from source](#build-from-source).
:::

## Install

Requires Node.js 22.13 or later, and a project with a `tsconfig.json`.

::: code-group

```sh [pnpm]
pnpm add -D pure-program
```

```sh [npm]
npm install -D pure-program
```

```sh [Yarn]
yarn add -D pure-program
```

:::

## Create a config file

Add `pure-program.config.ts` next to `tsconfig.json`, and name what your code runs on: `browser`, `node`, `cloudflare`, or [a platform of your own](./platforms.md).

```ts
// pure-program.config.ts
import { browser, defineConfig } from "pure-program";

export default defineConfig({ effects: { platform: browser } });
```

## Tag your functions

A pure function depends only on its arguments, and does nothing except return a result. To require that a function is pure, add the `@pure` tag:

```ts
/** @pure */
const subtotal = (prices: number[]) => prices.reduce((sum, price) => sum + price, 0);
```

If a function needs side effects, list them with `@effects`. All others are errors:

```ts
/** @effects network, throws */
const loadCart = () => fetch("/cart");
```

`@pure` means the same as `@effects` with nothing listed. These two [tags](./tags.md) are the only syntax that pure-program adds to your code. They are in JSDoc comments, so your code is still ordinary TypeScript. A function without a tag may have any effect.

[Why pure-program](./why.md#hidden-effects) explains the benefits of pure functions.

## Run a check

This code is invalid. `total` must be pure, but it calls a function that reads the clock, and `load` returns data that nothing has checked:

::: code-group

```ts [src/cart.ts]
import { discount } from "./discount";

export interface Item {
  name: string;
  price: number;
}

/** @pure */
export const total = (items: Item[]): number =>
  items.reduce((sum, item) => sum + item.price, 0) * discount();

export const load = async (): Promise<Item[]> => {
  const response = await fetch("/cart");
  return (await response.json()) as Item[];
};
```

```ts [src/discount.ts]
export const discount = (): number => (new Date().getDay() === 5 ? 0.9 : 1);
```

:::

TypeScript reports no errors here. Check it with pure-program:

```sh
pnpm pure-program check
```

It reports four problems. In a terminal, it also shows the code of each one. The messages are:

```
src/cart.ts:9:22 This function must be `@pure`, but it calls `discount` → `Date` (src/discount.ts:1). [require-pure]
src/cart.ts:14:10 Nothing checks that this has the type `Item[]`. Check it in code, or give the value the right type where it is made. [no-assertion]
src/cart.ts:14:11 `await response.json()` has the type `any`, so nothing checks that it is a `Item[]`. [no-unsafe-any]
tsconfig.json:1:1 Add this to `compilerOptions`, because TypeScript accepts code that can fail without it: `"noUncheckedIndexedAccess": true`, `"exactOptionalPropertyTypes": true`, `"noImplicitReturns": true`, `"noImplicitOverride": true`, `"noFallthroughCasesInSwitch": true`, `"allowUnreachableCode": false`, `"allowUnusedLabels": false`. [typescript-options]

4 problems in 2 files (0.2 s)
```

## Fix the errors

**`require-pure`**: `total` returns a different result on Fridays, which its signature does not show. Pass the date as an argument.

**`no-assertion`** and **`no-unsafe-any`**: the response is never validated. Check its shape with a type guard.

::: code-group

```ts [src/cart.ts]
import { discount } from "./discount";

export interface Item {
  name: string;
  price: number;
}

/** @pure */
export const total = (items: Item[], today: Date): number =>
  items.reduce((sum, item) => sum + item.price, 0) * discount(today);

const isItem = (value: unknown): value is Item =>
  typeof value === "object" && value !== null &&
  "name" in value && typeof value.name === "string" &&
  "price" in value && typeof value.price === "number";

/** @effects network, throws */
export const load = async (): Promise<Item[]> => {
  const response = await fetch("/cart");
  const items: unknown = await response.json();
  if (!Array.isArray(items) || !items.every(isItem)) throw new Error("This is not a cart");
  return items;
};
```

```ts [src/discount.ts]
/** @pure */
export const discount = (today: Date): number => (today.getDay() === 5 ? 0.9 : 1);
```

:::

`load` uses the network and throws if the data is invalid, so its tag lists both effects.

**`typescript-options`**: add the options to `tsconfig.json`. [Compiler options](../correctness/typescript-options.md) explains each of them.

The check now reports `0 problems`.

## Keep modules free of side effects

The `pure-modules` rule reports modules that have side effects when they are imported. Enable it, and list the entry point as a script:

```ts
// pure-program.config.ts
import { browser, defineConfig } from "pure-program";

export default defineConfig({
  effects: { platform: browser },
  check: [{ rules: { "pure-modules": { scripts: [{ path: "src/main.ts" }] } } }],
});
```

Effects then belong in the entry point:

```ts
// src/main.ts
import { load, total } from "./cart";

const items = await load();
document.title = `Total: ${total(items, new Date())}`;
```

## Next steps

These pages describe the main features:

- [Check a project](./checking.md): configure rules and suppress errors.
- [Gradual adoption](./adopting.md): introduce the tool in an existing project.
- [Purity](./pure-functions.md): what counts as a side effect.
- [Rules](../correctness/index.md): unsafe code that TypeScript accepts.
- [Effect files](../libraries/index.md): commit the effects of libraries, and check them in CI.
- [React](../frameworks/react.md), and [Vue](../frameworks/vue.md).

## Build from source

Requires [Rust](https://rustup.rs), Node.js, and pnpm.

```sh
git clone https://github.com/johannes-lindgren/pure-program.git
cd pure-program
pnpm install
pnpm build
```

Run the command in your own project:

```sh
node ../pure-program/packages/pure-program/bin/pure-program.js check
```

The config file imports the package, so link it first:

```sh
pnpm link ../pure-program/packages/pure-program
```
