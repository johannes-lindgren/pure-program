---
description: Edit TypeScript code in the browser, and see what pure-program reports
sidebar: false
---

<script setup>
import Playground from "./.vitepress/playground/Playground.vue";
</script>

# Playground

You can edit all examples on this page. pure-program checks the code again after each change. It runs in your browser, compiled to [WebAssembly](./guide/webassembly.md), and your code is not sent to a server.

## A library that throws

`toByteArray` throws if the length of the text is not a multiple of four. A [pure](./guide/pure-functions.md) function must not throw, but `@effects throws` allows it.

<Playground example="A library that throws" />

## A hidden effect

The result of `total` depends on the day, although nothing in `cart.ts` shows that. The checker follows the calls into the other file.

<Playground example="A hidden effect" />

## A mutation

`sort` changes the array of the caller. With `toSorted`, the function is pure.

<Playground example="A mutation" />

## A side effect on import

Every file that imports `formatPrice` also starts a timer. The rule [`pure-modules`](./guide/pure-modules.md) reports both the timer and the import.

<Playground example="A side effect on import" />

## Incorrect types

TypeScript accepts both functions, but neither proves that the value is a `User`.

<Playground example="Incorrect types" />

## A library with an incorrect declaration

The library declares `numbers(): number[]`, but returns strings such as `"978"`. `isKnown` therefore always returns `false`.

<Playground example="A library with an incorrect declaration" />

## Validated data

This example has no errors, because [PureParse](https://pureparse.dev) validates the data, and the tag names the effects. Remove `throws` from the tag to get one.

<Playground example="Validated data" />

## A Vue component

The checker also reads `.vue` files, with the [content mapper of Vue](./frameworks/vue.md). It reports incorrect types in the template, and `reduce` is not pure, because it reads a reactive value.

<Playground example="A Vue component" />

## Settings

All [rules](./correctness/index.md) are enabled, including [`pure-modules`](./guide/pure-modules.md), and the [platform](./guide/platforms.md) is a browser. The code can import [base64-js](https://www.npmjs.com/package/base64-js), [currency-codes](https://www.npmjs.com/package/currency-codes), [PureParse](https://www.npmjs.com/package/pure-parse), and, in `.vue` files, Vue. The checker reads the code of these libraries, as it does in a project.
