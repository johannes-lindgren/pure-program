# Unchecked types

These rules report code that disables or bypasses type checking. See also [`declare`](./declare.md), [Type guards](./type-guards.md), and [Unchecked type arguments](./claimed-types.md).

## `no-any`

`any` disables type checking for a value and for everything derived from it. Declare the actual type. If it is not known, use `unknown`, and narrow it.

```ts
// Incorrect
const names: any = ["Ada"];
```

```ts
// Correct
const names: string[] = ["Ada"];
```

Similar to [`no-explicit-any`](https://typescript-eslint.io/rules/no-explicit-any) in typescript-eslint.

## `no-unsafe-any`

Some built-in functions return `any`, such as `JSON.parse` and `response.json()`. Assign the result to `unknown`, and narrow it.

```ts
// Incorrect
const parseAge = (text: string): number => JSON.parse(text);
```

```ts
// Correct
const parseAge = (text: string): number | undefined => {
  const value: unknown = JSON.parse(text);
  return typeof value === "number" ? value : undefined;
};
```

Similar to [`no-unsafe-assignment`](https://typescript-eslint.io/rules/no-unsafe-assignment) in typescript-eslint.

## `no-assertion`

An assertion changes the type of a value without checking it. `as const` is accepted, and so are assertions that TypeScript would accept as an assignment.

```ts
// Incorrect
const lengthOf = (value: unknown) => (value as string).length;
```

```ts
// Correct
const lengthOf = (value: unknown) => (typeof value === "string" ? value.length : 0);
```

Similar to [`no-unsafe-type-assertion`](https://typescript-eslint.io/rules/no-unsafe-type-assertion) in typescript-eslint.

## `no-non-null`

`value!` removes `null` and `undefined` from a type without a check. The rule also reports `let name!: string`.

```ts
// Incorrect
const firstLetter = (names: string[]) => names[0]!.charAt(0);
```

```ts
// Correct
const firstLetter = (names: string[]) => names[0]?.charAt(0) ?? "";
```

Similar to [`no-non-null-assertion`](https://typescript-eslint.io/rules/no-non-null-assertion) in typescript-eslint.

## `no-ts-comment`

`@ts-ignore`, `@ts-expect-error`, and `@ts-nocheck` hide type errors.

```ts
// Incorrect
// @ts-expect-error: the parameter is a string
const age: number = "41";
```

```ts
// Correct
const age: number = 41;
```

Similar to [`ban-ts-comment`](https://typescript-eslint.io/rules/ban-ts-comment) in typescript-eslint.

## `no-unsafe-type-parameter`

If only the return type uses a type parameter, the caller chooses the result type, and nothing checks it.

```ts
// Incorrect
const read = <T>(key: string): T => JSON.parse(localStorage.getItem(key) ?? "null");
```

```ts
// Correct
const read = (key: string): unknown => JSON.parse(localStorage.getItem(key) ?? "null");
```

Similar to [`no-unnecessary-type-parameters`](https://typescript-eslint.io/rules/no-unnecessary-type-parameters) in typescript-eslint.
