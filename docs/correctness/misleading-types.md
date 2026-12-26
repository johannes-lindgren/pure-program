# Misleading types

These rules report types that permit more, or less, than they appear to.

## `no-empty-object-type`

`{}` accepts every value except `null` and `undefined`, including strings and numbers. Use `object`, or `Record<string, never>` for an empty object.

```ts
// Incorrect
const settings: {} = "dark";
```

```ts
// Correct
const settings: object = { theme: "dark" };
```

See also [`no-empty-object-type`](https://typescript-eslint.io/rules/no-empty-object-type) in typescript-eslint.

## `no-generated-empty-object-type`

A type operation can produce `{}` without showing it.

```ts
// Incorrect
interface Point { x: number }
const rest: Omit<Point, "x"> = "any value";
```

```ts
// Correct
interface Point { x: number; y: number }
const rest: Omit<Point, "x"> = { y: 1 };
```

See also [`no-generated-empty-object-type`](https://typescript-eslint.io/rules/no-generated-empty-object-type) in typescript-eslint.

## `no-invalid-void-type`

`void` means that a return value should be ignored. For a missing value, use `undefined`.

```ts
// Incorrect
const show = (message: string | void) => message ?? "";
```

```ts
// Correct
const show = (message: string | undefined) => message ?? "";
const log = (message: string): void => console.log(message);
```

See also [`no-invalid-void-type`](https://typescript-eslint.io/rules/no-invalid-void-type) in typescript-eslint.

## `no-misused-new`

In an interface, `constructor` declares a method with that name. In a class, so does `new`. Neither creates an instance.

```ts
// Incorrect
interface Clock {
  constructor(hour: number): Clock;
}
```

```ts
// Correct
class Clock {
  constructor(readonly hour: number) {}
}
```

See also [`no-misused-new`](https://typescript-eslint.io/rules/no-misused-new) in typescript-eslint.

## `no-unsafe-class-instance-assignment`

TypeScript compares classes by structure, so an object with the same properties is accepted as an instance. `instanceof` then returns `false`.

```ts
// Incorrect
class Money { amount = 0; }
const price: Money = { amount: 5 };
```

```ts
// Correct
class Money { constructor(readonly amount: number) {} }
const price: Money = new Money(5);
```

See also [`no-unsafe-class-instance-assignment`](https://typescript-eslint.io/rules/no-unsafe-class-instance-assignment) in typescript-eslint.

## `no-unsafe-declaration-merging`

An interface with the name of a class adds members to the class that nothing initializes.

```ts
// Incorrect
interface Account { owner: string }
class Account { balance = 0; }
```

```ts
// Correct
class Account {
  balance = 0;
  constructor(readonly owner: string) {}
}
```

See also [`no-unsafe-declaration-merging`](https://typescript-eslint.io/rules/no-unsafe-declaration-merging) in typescript-eslint.

## `no-unsafe-function-type`

`Function` accepts any function, and calling it returns `any`.

```ts
// Incorrect
const tasks: Function[] = [];
```

```ts
// Correct
const tasks: (() => void)[] = [];
```

See also [`no-unsafe-function-type`](https://typescript-eslint.io/rules/no-unsafe-function-type) in typescript-eslint.

## `no-wrapper-object-types`

`String`, `Number`, and `Boolean` are the types of wrapper objects. Use the primitive types.

```ts
// Incorrect
const title: String = "Report";
```

```ts
// Correct
const title: string = "Report";
```

See also [`no-wrapper-object-types`](https://typescript-eslint.io/rules/no-wrapper-object-types) in typescript-eslint.

## `related-getter-setter-pairs`

A setter must accept the type that its getter returns, or `box.value = box.value` fails.

```ts
// Incorrect
interface Box {
  get value(): string;
  set value(value: number);
}
```

```ts
// Correct
interface Box {
  get value(): string;
  set value(value: string | number);
}
```

See also [`related-getter-setter-pairs`](https://typescript-eslint.io/rules/related-getter-setter-pairs) in typescript-eslint.
