# `declare`

`declare` tells TypeScript that something exists, and nothing checks that. `no-declare` only allows it in `.d.ts` files, so that all such claims are in one place:

```ts
declare const VERSION: string; // Error: if the build does not set it, this crashes
console.log(VERSION.length);
```

Import the real thing, or move the line to a `.d.ts` file. That also goes for functions, classes, enums, `declare global` and `declare module "..."`. There are no exceptions, so these are errors too:

- **Fields.** Nothing sets `declare name: string` in a class. Give the field a value instead.
- **Types.** In `declare namespace Options { ... }` with only types, and in `declare type`, the word does nothing. Remove it.
- **Keys of branded types**, as in `declare const brand: unique symbol`. A type can do without: `type UserId = string & { readonly __brand: "UserId" }`.

What a `.d.ts` file says is still not checked.
