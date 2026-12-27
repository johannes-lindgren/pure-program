# pure-program

<!-- The start page of the documentation, docs/index.md, has the same slogan, description, and list. Change both: docs/check-docs.mjs compares them. -->

**Correct TypeScript. No syntax, no runtime.**

pure-program fills gaps in TypeScript. It analyses your code to find incorrect types, and infers the side effects that types do not show. You add it to your existing stack, without new syntax or dependencies at run time. If you remove it, your program works as before.

- **[Infers side effects](https://johannes-lindgren.github.io/pure-program/guide/why#hidden-effects)** Shows which functions can throw, change their arguments, or access the network. It reads the code of libraries too, so you do not have to declare their effects.
- **[Scans npm packages](https://johannes-lindgren.github.io/pure-program/guide/pure-modules)** Finds what the packages in your project do when you import them, for security and tree shaking.
- **[Reports incorrect types](https://johannes-lindgren.github.io/pure-program/correctness/)** Finds type assertions, type guards that do not prove their type, and other unchecked code.
- **[Reports incorrect declarations](https://johannes-lindgren.github.io/pure-program/correctness/wrong-declarations)** Compares the `.d.ts` files of libraries with their JavaScript.
- **[Checks Vue components](https://johannes-lindgren.github.io/pure-program/frameworks/vue)** Reads `.vue` files, including the types in their templates.
- **[Supports gradual adoption](https://johannes-lindgren.github.io/pure-program/guide/adopting)** Lets you enable one rule or one directory at a time in an existing project.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://johannes-lindgren.github.io/pure-program/speed-dark.svg">
  <img alt="Bar chart of the time that pure-program, Oxlint, and ESLint take to check a React app" src="https://johannes-lindgren.github.io/pure-program/speed-light.svg">
</picture>

The chart shows the time to check a React app with about 1,000 files on four cores. Oxlint uses tsrs, its faster option. An app with more libraries takes longer: see [Performance](https://johannes-lindgren.github.io/pure-program/reference/performance).

[Documentation](https://johannes-lindgren.github.io/pure-program/)

> The package is not yet published to npm. To try it, [build it from source](https://johannes-lindgren.github.io/pure-program/guide/getting-started#build-from-source).

```sh
pnpm add -D pure-program
```

Name what your code runs on in `pure-program.config.ts`: `browser`, `node`, `cloudflare`, or [a platform of your own](https://johannes-lindgren.github.io/pure-program/guide/platforms).

```ts
import { browser, defineConfig } from "pure-program";

export default defineConfig({ effects: { platform: browser } });
```

Then run the check:

```sh
pnpm pure-program check
```

For example, `tsc` accepts this code:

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

There are settings for [React](https://johannes-lindgren.github.io/pure-program/frameworks/react) and [Vue](https://johannes-lindgren.github.io/pure-program/frameworks/vue). To show errors in editors, there are a [language server](https://johannes-lindgren.github.io/pure-program/guide/editors) and plugins for [Oxlint](https://johannes-lindgren.github.io/pure-program/guide/oxlint) and [ESLint](https://johannes-lindgren.github.io/pure-program/guide/eslint).

The documentation has an example for [every rule](https://johannes-lindgren.github.io/pure-program/correctness/).

To contribute, see [CONTRIBUTING.md](https://github.com/johannes-lindgren/pure-program/blob/main/CONTRIBUTING.md).

## Acknowledgements

The correctness rules follow those of [typescript-eslint](https://github.com/typescript-eslint/typescript-eslint), and were compared with them using the examples in its tests. Copyright (c) 2019 typescript-eslint and other contributors, [MIT License](https://github.com/typescript-eslint/typescript-eslint/blob/main/LICENSE).
