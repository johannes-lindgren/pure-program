---
layout: home
hero:
  name: pure-program
  text: Correctness for TypeScript
  tagline: Finds incorrect types and unwanted side effects in the TypeScript code that you already have.
  actions:
    - theme: brand
      text: Getting started
      link: /guide/getting-started
    - theme: alt
      text: Why pure-program
      link: /guide/why
    - theme: alt
      text: Rules
      link: /correctness/
features:
  - title: Your existing stack
    details: Works with your source files, framework, and bundler as they are. Tags are comments, and there is nothing to import.
    link: /guide/why#no-change-to-your-stack
  - title: Imports without side effects
    details: Finds modules that start timers, send requests, or change global objects when they are imported, even indirectly.
    link: /guide/pure-modules
  - title: Correct types
    details: Reports type assertions, incorrect type guards, and other code that TypeScript accepts without checking.
    link: /correctness/
  - title: Visible side effects
    details: Follows every call to find out what a function does, and compares it with the tag of the function.
    link: /guide/pure-functions
  - title: Libraries included
    details: Reads the JavaScript of your dependencies to find out what they do. Nothing has to be declared by hand first.
    link: /libraries/
  - title: Fast checks
    details: Written in Rust. Checks a project of 1,000 files in about two seconds on four cores.
    link: /reference/performance
---

## Example

TypeScript accepts this code:

```ts
/** @pure */
export const total = (items: Item[]) => items.reduce((sum, item) => sum + item.price, 0) * discount();

export const nameOf = (stored: unknown) => (stored as User).name.trim();
```

`pure-program check` reports two errors:

```
src/cart.ts:5:22 This function must be `@pure`, but it calls `discount` → `Date` (src/discount.ts:1). [require-pure]
src/cart.ts:7:45 Nothing checks that this has the type `User`. Check it in code, or give the value the right type where it is made. [no-assertion]
```

[Getting started](./guide/getting-started.md) explains how to fix such errors.
