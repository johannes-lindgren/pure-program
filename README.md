# pure-program

A command that checks TypeScript projects for type errors, unsafe code, and side effects.

[Documentation](https://johannes-lindgren.github.io/pure-program/)

> The package is not yet published to npm. To try it, [build it from source](https://johannes-lindgren.github.io/pure-program/guide/getting-started#build-from-source).

```sh
pnpm add -D pure-program
pnpm pure-program check
```

For example, `tsc` accepts this code:

```ts
/** @pure */
export const total = (items: Item[]) => items.reduce((sum, item) => sum + item.price, 0) * discount();

export const nameOf = (stored: unknown) => (stored as User).name.trim();
```

```
src/cart.ts:5:22 This function must be `@pure`, but it calls `discount` → `Date` (src/discount.ts:1). [require-pure]
src/cart.ts:7:45 Nothing checks that this has the type `User`. Check it in code, or give the value the right type where it is made. [no-assertion]
```

- **Correctness.** The command reports type assertions, incorrect type guards, and other code that TypeScript accepts without checking. See the [rules](https://johannes-lindgren.github.io/pure-program/correctness/).
- **Side effects.** A function tagged `@pure` cannot have side effects, throw, or depend on mutable state. The check [follows every call](https://johannes-lindgren.github.io/pure-program/guide/pure-functions).
- **Speed.** It checks a project of 1,000 files in about two seconds on four cores. See the [comparison with other tools](https://johannes-lindgren.github.io/pure-program/reference/performance).
- **Standard TypeScript.** Tags are comments. There is no runtime library and no change to the build.

There are settings for [React](https://johannes-lindgren.github.io/pure-program/frameworks/react) and [Vue](https://johannes-lindgren.github.io/pure-program/frameworks/vue), and an [ESLint plugin](https://johannes-lindgren.github.io/pure-program/guide/eslint) for editors.

To contribute, see [CONTRIBUTING.md](https://github.com/johannes-lindgren/pure-program/blob/main/CONTRIBUTING.md).

## Acknowledgements

The correctness rules follow those of [typescript-eslint](https://github.com/typescript-eslint/typescript-eslint), and were compared with them using the examples in its tests. Copyright (c) 2019 typescript-eslint and other contributors, [MIT License](https://github.com/typescript-eslint/typescript-eslint/blob/main/LICENSE).
