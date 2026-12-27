# Overlooked values

These rules report code that handles some values of a type, and treats the others in a way that is easy to miss.

## `prefer-nullish-coalescing`

`||` replaces every value that counts as false, including `0`, `""`, and `false`. `??` replaces only `null` and `undefined`. The rule applies to values that can be missing, and only where the two operators give different results.

```ts
// Incorrect
const pageSize = (size?: number) => size || 10;
```

```ts
// Correct
const pageSize = (size?: number) => size ?? 10;
```

See also [`prefer-nullish-coalescing`](https://typescript-eslint.io/rules/prefer-nullish-coalescing) in typescript-eslint.

## `strict-boolean-expressions`

A condition such as `if (count)` is false for `0` as well as for a missing value. The rule accepts booleans, and objects that can be missing. It is off by default, because much code relies on such conditions deliberately. To enable it, set `"strict-boolean-expressions": true`.

```ts
// Incorrect
const describe = (count?: number) => (count ? `${count} items` : "Unknown");
```

```ts
// Correct
const describe = (count?: number) => (count === undefined ? "Unknown" : `${count} items`);
```

See also [`strict-boolean-expressions`](https://typescript-eslint.io/rules/strict-boolean-expressions) in typescript-eslint.

## `switch-exhaustiveness-check`

A `switch` without a `case` for some member of a union does nothing for that member. This often happens when the union gains a member later. A `default` handles all remaining members.

```ts
// Incorrect
const log = (state: "open" | "closed") => {
  switch (state) {
    case "open":
      console.log("Open");
  }
};
```

```ts
// Correct
const log = (state: "open" | "closed") => {
  switch (state) {
    case "open":
      console.log("Open");
      break;
    case "closed":
      console.log("Closed");
  }
};
```

See also [`switch-exhaustiveness-check`](https://typescript-eslint.io/rules/switch-exhaustiveness-check) in typescript-eslint.
