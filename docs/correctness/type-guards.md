# Type guards

TypeScript trusts a type guard without checking its body. `no-unsafe-type-guard` reports guards that do not prove their type:

```ts
interface User { name: string; age?: number }

// Error: returns `true` without checking that `value.name` is a string
const isUser = (value: unknown): value is User => typeof value === "object" && value !== null && "name" in value;

// OK
const isUser = (value: unknown): value is User =>
  typeof value === "object" && value !== null &&
  "name" in value && typeof value.name === "string" &&
  (!("age" in value) || typeof value.age === "number");
```

Both results are checked:

- If the guard returns `true`, every property must have been checked, including optional ones.
- If it returns `false`, the value must not have the type. `(value: unknown): value is string => typeof value === "string" && value !== ""` is an error: for `string | number`, TypeScript narrows `""` to `number` in the `else` branch. Return `boolean` instead. This does not apply to a guard written directly in `filter`, `find`, or `findLast`.

The rule also covers `asserts value is User`, `asserts value`, `this is User`, and overloads. It does not cover guards that are only declared, such as those of libraries.

## Supported checks

Everything that narrows a type in an `if` statement works: `typeof`, `instanceof`, `in`, comparisons, `switch`, and calls to other guards. The rule also supports:

- reading properties after an assertion, as in `const user = value as Partial<User>`. The assertion itself proves nothing
- `["a", "b"].includes(value)`, `names.has(value)`, `Object.hasOwn(value, "name")`, and `Boolean(value)`
- `Array.isArray(value) && value.every(isUser)`

It does not support loops, schemas (`schema.safeParse(value).success`), regular expressions, or functions that return `boolean`. For arrays, use `every`. With a schema, use the parsed value instead of a guard.

No code can prove a branded type, such as `string & { __brand: "email" }`. Create such values in one function, and [suppress the error](../guide/checking.md#suppress-an-error) there.
