# `declare`

`declare` states that something exists, and TypeScript does not verify it. `no-declare` allows it only in `.d.ts` files, which keeps these unverified statements in one place:

```ts
declare const VERSION: string; // Error: if the build does not define it, this crashes
console.log(VERSION.length);
```

Import the value, or move the declaration to a `.d.ts` file. The rule also covers functions, classes, enums, `declare global`, and `declare module "..."`, without exceptions:

- **Fields.** Nothing initializes `declare name: string` in a class. Assign a value instead.
- **Types.** `declare` has no effect on `declare type`, or on a namespace that contains only types. Remove it.
- **Branded types.** Replace `declare const brand: unique symbol` with a property: `type UserId = string & { readonly __brand: "UserId" }`.

A check does not verify the contents of `.d.ts` files. For libraries, [`pure-program validate`](../libraries/validate.md) compares them with the code.
