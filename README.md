# pure-program

**Correct TypeScript. No syntax, no runtime.**

pure-program fills gaps in TypeScript. It analyses your code to find incorrect types, and infers the side effects that types do not show. You add it to your existing stack, without new syntax or dependencies at run time. If you remove it, your program works as before.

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

The command also reports incorrect type guards, unhandled promises, and other unsafe code. The documentation has an example for [every rule](https://johannes-lindgren.github.io/pure-program/correctness/).

The `pure-modules` rule finds [side effects on import](https://johannes-lindgren.github.io/pure-program/guide/pure-modules): modules that start timers, send requests, or change global objects when they are imported, even indirectly.

A function tagged `@pure` cannot have side effects, throw, or depend on mutable state. The check [follows every call](https://johannes-lindgren.github.io/pure-program/guide/pure-functions), including calls into libraries. Your source files, framework, and build stay [as they are](https://johannes-lindgren.github.io/pure-program/guide/why#no-syntax-no-runtime), because tags are comments.

The checker is written in Rust, and checks a project of 1,000 files in [a few seconds](https://johannes-lindgren.github.io/pure-program/reference/performance) on four cores.

There are settings for [React](https://johannes-lindgren.github.io/pure-program/frameworks/react) and [Vue](https://johannes-lindgren.github.io/pure-program/frameworks/vue), and an [ESLint plugin](https://johannes-lindgren.github.io/pure-program/guide/eslint) for editors.

To contribute, see [CONTRIBUTING.md](https://github.com/johannes-lindgren/pure-program/blob/main/CONTRIBUTING.md).

## Acknowledgements

The correctness rules follow those of [typescript-eslint](https://github.com/typescript-eslint/typescript-eslint), and were compared with them using the examples in its tests. Copyright (c) 2019 typescript-eslint and other contributors, [MIT License](https://github.com/typescript-eslint/typescript-eslint/blob/main/LICENSE).
