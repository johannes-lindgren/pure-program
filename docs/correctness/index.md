# Correctness

These are the rules of typescript-eslint's config `strict-type-checked` that are about what the code does, and some that only `pure-program` has. Each is a rule of its own, and all of them are on. The command and the [ESLint plugin](../guide/eslint.md#rules-about-correctness) have the same ones.

In `pure-program.config.ts`, turn one off with its name, or all of them with `correctness`. A name counts more than `correctness` in the same entry:

```ts
{ files: "src/old", rules: { "no-any": false } },
{ files: "scripts", rules: { correctness: false, "no-floating-promises": true } },
```

Those with a page of their own need the most explanation:

| Mistake | Error |
| --- | --- |
| [`declare`](./declare.md) in ordinary files, which nothing checks | `no-declare` |
| [Type guards](./type-guards.md) that do not check what they say | `no-unsafe-type-guard` |
| [Types that you claim](./claimed-types.md) for what a library returns | `no-unsafe-type-argument` |
| Values that get a [wider type](./wider-types.md), and are then changed | `no-unsafe-mutation`, `no-unsafe-spread` |
| Checks that [a function or an `await` undoes](./undone-checks.md) | `no-unsafe-narrowing` |
| Methods that [accept too little](./methods.md) | `no-unsafe-method` |
| Values that [do not fit their property](./property-values.md) | `no-unsafe-property-value` |
| [Options of TypeScript](./typescript-options.md) that are missing | `typescript-options` |

[All errors](../reference/errors.md) has the others, such as:

- **`no-any`**: `any` in a type. **`no-unsafe-any`**: using a value of that type, such as what `JSON.parse` or `await response.json()` returns.
- **`no-assertion`**: `value as User`, but not `as const` or what TypeScript accepts without it.
- **`no-non-null`**: `value!`, also in `let name!: string`.
- **`no-ts-comment`**: `@ts-ignore`, `@ts-expect-error` and `@ts-nocheck`.
- **`no-floating-promises`**: a promise of which nobody handles the errors.

What is not reported on purpose is under [Known exceptions](./known-exceptions.md).

## What is left out

Most rules have the names that they have in typescript-eslint, and find the same. They leave out what is only a matter of style:

- `no-confusing-void-expression` accepts `() => console.log(value)`, and `return log(value)` in a function that returns nothing.
- `no-empty-object-type` accepts an empty interface that extends another.
- `no-unnecessary-condition` accepts `while (true)`.
- `no-unused-expressions` accepts `isOpen && close()`.
- `only-throw-error` accepts to throw what a `catch` got, and `restrict-template-expressions` accepts numbers.
- `return-await` is only about places where it changes which errors are handled.

Rules that are only about style are not here, such as `no-deprecated`, `no-namespace`, `no-unnecessary-type-arguments` and `require-await`.
