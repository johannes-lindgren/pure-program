---
layout: home
hero:
  name: pure-program
  text: Correct TypeScript. No syntax, no runtime.
  tagline: pure-program fills gaps in TypeScript. It analyses your code to find incorrect types, and infers the side effects that types do not show. You add it to your existing stack, without new syntax or dependencies at run time. If you remove it, your program works as before.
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
  - title: No syntax, no runtime
    details: Tags are comments, and there is nothing to import. Your source files, framework, and bundler stay as they are.
    link: /guide/why#no-syntax-no-runtime
  - title: Errors that functions throw
    details: Finds out which functions can throw, or return a promise that rejects, including those of libraries.
    link: /guide/errors
  - title: Visible side effects
    details: Follows every call to find out what a function does, and compares it with the tag of the function.
    link: /guide/pure-functions
  - title: Correct types
    details: Reports type assertions, incorrect type guards, and other code that TypeScript accepts without checking.
    link: /correctness/
  - title: Imports without side effects
    details: Finds modules that do something when they are imported, even indirectly. Bundlers can remove unused modules that do nothing.
    link: /guide/pure-modules
  - title: Dependencies included
    details: Reads the JavaScript of your dependencies. An unexpected effect, such as a request, can be a sign of a security problem.
    link: /libraries/
  - title: Vue and React
    details: Checks Vue components, including their templates, and has settings for the functions of Vue and React.
    link: /frameworks/vue
  - title: Gradual adoption
    details: Enable one rule or one directory at a time in an existing project.
    link: /guide/adopting
  - title: Fast checks
    details: Written in Rust. Checks a project of 1,000 files in a few seconds on four cores.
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
