# Ineffective code

These rules report code that has no effect, which usually indicates a mistake.

## `no-confusing-void-expression`

A function that returns `void` has no meaningful result. `() => console.log(value)` is accepted.

```ts
// Incorrect
const result = console.log("Saved");
```

```ts
// Correct
console.log("Saved");
```

See also [`no-confusing-void-expression`](https://typescript-eslint.io/rules/no-confusing-void-expression) in typescript-eslint.

## `no-unnecessary-condition`

According to the types, one branch can never run. `while (true)` is accepted.

```ts
// Incorrect
const greet = (name: string | number) => (name === undefined ? "Hello" : `Hello ${name}`);
```

```ts
// Correct
const greet = (name?: string) => (name === undefined ? "Hello" : `Hello ${name}`);
```

See also [`no-unnecessary-condition`](https://typescript-eslint.io/rules/no-unnecessary-condition) in typescript-eslint.

## `no-unused-expressions`

The statement computes a value and discards it. `isOpen && close()` is accepted.

```ts
// Incorrect
let total = 0;
total + 1;
```

```ts
// Correct
let total = 0;
total += 1;
```

See also [`no-unused-expressions`](https://typescript-eslint.io/rules/no-unused-expressions) in typescript-eslint.

## `no-useless-default-assignment`

A default applies only to `undefined`. If the type excludes `undefined`, the default never applies.

```ts
// Incorrect
const names = ["Ada"].map((name = "unknown") => name.trim());
```

```ts
// Correct
const format = (name = "unknown") => name.trim();
```

See also [`no-useless-default-assignment`](https://typescript-eslint.io/rules/no-useless-default-assignment) in typescript-eslint.
