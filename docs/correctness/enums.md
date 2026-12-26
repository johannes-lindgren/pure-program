# Enums

These rules report enums whose values can be confused.

## `no-duplicate-enum-values`

The two members cannot be distinguished at run time.

```ts
// Incorrect
enum Status { Open = 1, Closed = 1 }
```

```ts
// Correct
enum Status { Open = 1, Closed = 2 }
```

See also [`no-duplicate-enum-values`](https://typescript-eslint.io/rules/no-duplicate-enum-values) in typescript-eslint.

## `no-mixed-enums`

Numeric members have a reverse mapping, and string members do not, so iterating over the enum gives inconsistent results.

```ts
// Incorrect
enum Status { Open, Closed = "closed" }
```

```ts
// Correct
enum Status { Open = "open", Closed = "closed" }
```

See also [`no-mixed-enums`](https://typescript-eslint.io/rules/no-mixed-enums) in typescript-eslint.

## `no-unsafe-enum-assignment`

TypeScript accepts a value of the type `number` for a numeric enum, even if no member has it.

```ts
// Incorrect
enum Status { Open, Closed }
const parse = (value: number): Status => value;
```

```ts
// Correct
enum Status { Open, Closed }
const parse = (value: number): Status => (value === 0 ? Status.Open : Status.Closed);
```

See also [`no-unsafe-enum-assignment`](https://typescript-eslint.io/rules/no-unsafe-enum-assignment) in typescript-eslint.

## `no-unsafe-enum-comparison`

The comparison breaks when the values of the enum change.

```ts
// Incorrect
enum Status { Open, Closed }
const isOpen = (status: Status) => status === 0;
```

```ts
// Correct
enum Status { Open, Closed }
const isOpen = (status: Status) => status === Status.Open;
```

See also [`no-unsafe-enum-comparison`](https://typescript-eslint.io/rules/no-unsafe-enum-comparison) in typescript-eslint.
