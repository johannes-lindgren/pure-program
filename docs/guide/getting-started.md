# Getting started

`pure-program` checks TypeScript projects. It reports type errors, code that TypeScript accepts although it can fail, and side effects where you do not want any.

::: warning
**Status: early.** Nothing is published to npm yet, so the commands that install it do not work yet. To try it now, see [Run it from the repository](#run-it-from-the-repository).
:::

## Install

You need Node.js 22.13 or later, and a project with a `tsconfig.json`.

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

## Your first check

Here is a small project. The tag `@pure` in the comment asks for a check: this function may not have side effects, throw an error, or depend on something that changes.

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

`tsc` finds nothing wrong with it. Now run this:

```sh
pnpm pure-program check
```

```
src/cart.ts:9:22 This function must be `@pure`, but it calls `discount` → `Date` (src/discount.ts:1). [require-pure]
src/cart.ts:14:10 Nothing checks that this has the type `Item[]`. Check it in code, or give the value the right type where it is made. [no-assertion]
src/cart.ts:14:11 `await response.json()` has the type `any`, so nothing checks that it is a `Item[]`. [no-unsafe-any]
tsconfig.json:1:1 Add this to `compilerOptions`, because TypeScript accepts code that can fail without it: `"noUncheckedIndexedAccess": true`, `"exactOptionalPropertyTypes": true`, `"noImplicitReturns": true`, `"noImplicitOverride": true`, `"noFallthroughCasesInSwitch": true`, `"allowUnreachableCode": false`, `"allowUnusedLabels": false`. [typescript-options]

4 problems in 2 files (0.2 s)
```

## Fix the errors

**A hidden dependency.** `total` gives another result on Fridays, and its type does not tell. Pass the day as an argument instead.

**A type that nothing checks.** The server can send anything. Look at the data before you use it.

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

`load` cannot be pure, because it uses the network. Its tag `@effects` says what it does, so that nothing else gets in unnoticed.

**Options of TypeScript.** Add those from the error to your `tsconfig.json`. [Here is why](../correctness/typescript-options.md).

Now the command says `0 problems`.

## Use modules without side effects

Importing a file should not do anything yet, except for the file that starts your program. The rule `pure-modules` checks that. Turn it on in a file next to your `tsconfig.json`:

```ts
// pure-program.config.ts
import { defineConfig } from "pure-program";

export default defineConfig({
  check: [
    { rules: { "pure-modules": true } },
    { files: "src/main.ts", rules: { "pure-modules": false } },
  ],
});
```

This gives your program a pure core, with the effects at the edge, in `main.ts`:

```ts
// src/main.ts
import { load, total } from "./cart";

const items = await load();
document.title = `Total: ${total(items, new Date())}`;
```

## Where to go next

- [Check a project](./checking.md): choose rules, and accept an error in one place.
- [Adopt it step by step](./adopting.md), if your project gets too many errors at once.
- [Tags](./tags.md) and [What counts as pure](./pure-functions.md).
- [Correctness](../correctness/index.md): the mistakes that TypeScript does not find.
- [React](../frameworks/react.md), and [Vue, Svelte and others](../frameworks/vue.md).

## Run it from the repository

Until it is on npm, you can build the command yourself, with [Rust](https://rustup.rs), Node.js and pnpm:

```sh
git clone https://github.com/johannes-lindgren/pure-program.git
cd pure-program
pnpm install
pnpm build
```

Then run it in the folder of your own project:

```sh
node ../pure-program/packages/pure-program/bin/pure-program.js check
```

A `pure-program.config.ts` imports the package, so for that, link it first: `pnpm link ../pure-program/packages/pure-program`.
