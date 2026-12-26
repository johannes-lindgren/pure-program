# Operators and strings

These rules report operators and string conversions that give unexpected results.

## `no-base-to-string`

An object without its own `toString` becomes `[object Object]`.

```ts
// Incorrect
const label = String({ name: "Ada" });
```

```ts
// Correct
const label = JSON.stringify({ name: "Ada" });
```

See also [`no-base-to-string`](https://typescript-eslint.io/rules/no-base-to-string) in typescript-eslint.

## `no-unsafe-unary-minus`

`-value` converts other types to a number, and often gives `NaN`.

```ts
// Incorrect
const negate = (value: string) => -value;
```

```ts
// Correct
const negate = (value: number) => -value;
```

See also [`no-unsafe-unary-minus`](https://typescript-eslint.io/rules/no-unsafe-unary-minus) in typescript-eslint.

## `restrict-plus-operands`

`+` with a number and a string concatenates them.

```ts
// Incorrect
const next = (page: string) => page + 1;
```

```ts
// Correct
const next = (page: number) => page + 1;
```

See also [`restrict-plus-operands`](https://typescript-eslint.io/rules/restrict-plus-operands) in typescript-eslint.

## `restrict-template-expressions`

Objects, `null`, and `undefined` give strings such as `undefined`. Numbers are accepted.

```ts
// Incorrect
const greet = (name: string | undefined) => `Hello ${name}`;
```

```ts
// Correct
const greet = (name: string | undefined) => `Hello ${name ?? "guest"}`;
```

See also [`restrict-template-expressions`](https://typescript-eslint.io/rules/restrict-template-expressions) in typescript-eslint.
