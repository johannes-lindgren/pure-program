# pure-program

**Correctness for TypeScript.** `pure-program` closes the holes in the type system, so that your types are true at run time, and shows which functions have side effects.

> **Status: early.** Nothing is published to npm yet, so the commands that install it do not work yet. You can [build it yourself](https://github.com/johannes-lindgren/pure-program/blob/main/docs/guide/getting-started.md#run-it-from-the-repository).

```sh
pnpm add -D pure-program
pnpm pure-program check
```

For example, both of these look fine to `tsc`:

```ts
/** @pure */
export const total = (items: Item[]) => items.reduce((sum, item) => sum + item.price, 0) * discount();

export const nameOf = (stored: unknown) => (stored as User).name.trim();
```

```
src/cart.ts:5:22 This function must be `@pure`, but it calls `discount` → `Date` (src/discount.ts:1). [require-pure]
src/cart.ts:7:45 Nothing checks that this has the type `User`. Check it in code, or give the value the right type where it is made. [no-assertion]
```

- **Correctness.** What TypeScript only believes is an error, such as a type assertion or a type guard that does not check what it says.
- **Side effects.** A function with the tag `@pure`, and everything that it calls, has no side effects, does not throw, and does not depend on something that changes.
- **One command.** It finds type errors, unsafe code and side effects in one run, in about a thirtieth of the time of `tsc` and ESLint together.
- **Ordinary TypeScript.** Tags are comments. There is nothing to import, and nothing is added to the compiled code.

The name says what this helps you write: a program with a pure core, and its effects at the edge, such as in `main.ts`.

## Documentation

<https://johannes-lindgren.github.io/pure-program/>

- [Getting started](https://github.com/johannes-lindgren/pure-program/blob/main/docs/guide/getting-started.md): install it, and fix your first errors
- [Adopt it step by step](https://github.com/johannes-lindgren/pure-program/blob/main/docs/guide/adopting.md): for a project that exists already
- [Tags](https://github.com/johannes-lindgren/pure-program/blob/main/docs/guide/tags.md) and [what counts as pure](https://github.com/johannes-lindgren/pure-program/blob/main/docs/guide/pure-functions.md)
- [Correctness](https://github.com/johannes-lindgren/pure-program/blob/main/docs/correctness/index.md): the mistakes that TypeScript does not find
- [React](https://github.com/johannes-lindgren/pure-program/blob/main/docs/frameworks/react.md) and [Vue, Svelte and others](https://github.com/johannes-lindgren/pure-program/blob/main/docs/frameworks/vue.md)
- [Libraries](https://github.com/johannes-lindgren/pure-program/blob/main/docs/libraries/index.md): how the effects of packages are known
- [Configuration](https://github.com/johannes-lindgren/pure-program/blob/main/docs/reference/config.md), [commands](https://github.com/johannes-lindgren/pure-program/blob/main/docs/reference/commands.md) and [all errors](https://github.com/johannes-lindgren/pure-program/blob/main/docs/reference/errors.md)
- [What it cannot promise](https://github.com/johannes-lindgren/pure-program/blob/main/docs/guide/limits.md): and the [known exceptions](https://github.com/johannes-lindgren/pure-program/blob/main/docs/correctness/known-exceptions.md)

To work on `pure-program` itself, see [Contributing](https://github.com/johannes-lindgren/pure-program/blob/main/CONTRIBUTING.md).

## Thanks to

The rules about [correctness](https://github.com/johannes-lindgren/pure-program/blob/main/docs/correctness/index.md) follow those of [typescript-eslint](https://github.com/typescript-eslint/typescript-eslint), and were compared with them on the examples in its tests. Copyright (c) 2019 typescript-eslint and other contributors, [MIT license](https://github.com/typescript-eslint/typescript-eslint/blob/main/LICENSE).
