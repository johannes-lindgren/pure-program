# Type guards

TypeScript believes a type guard without looking at its code. `no-unsafe-type-guard` reports a guard whose code does not prove the type:

```ts
interface User { name: string; age?: number }

// Error: this can return `true` without a check that `value.name` has the type `string`.
const isUser = (value: unknown): value is User => typeof value === "object" && value !== null && "name" in value;

// Fine
const isUser = (value: unknown): value is User =>
  typeof value === "object" && value !== null &&
  "name" in value && typeof value.name === "string" &&
  (!("age" in value) || typeof value.age === "number");
```

It looks at both results, because TypeScript believes both:

- Where the guard returns `true`, each property has to be checked, also the optional ones.
- Where it returns `false`, the value may not have the type. `(value: unknown): value is string => typeof value === "string" && value !== ""` is an error: for `string | number`, TypeScript takes `""` for a number in the `else`. Return a `boolean` in such a case. In `list.filter(...)`, `find` and `findLast`, this does not matter, so it is not checked for a guard that is written there.

`asserts value is User`, `asserts value` and `this is User` are checked too, and so are overloads. Guards that are only declared, such as those of a library, are not.

The proof comes from TypeScript itself, so what works in an `if` works here: `typeof`, `instanceof`, `in`, comparisons, `switch`, and calls of other guards. These work too:

- reading properties after an assertion, as in `const user = value as Partial<User>`: the asserted type does not count, only the checks do
- `["a", "b"].includes(value)` and `names.has(value)`, `Object.hasOwn(value, "name")`, and `Boolean(value)`
- `Array.isArray(value) && value.every(isUser)`

It cannot follow loops over a list, a schema such as `schema.safeParse(value).success`, a regular expression, or a function that returns a `boolean`. For a list, use `every`. With a schema, use the value that it returns instead of a guard. For a type such as `string & { __brand: "email" }`, which no code can prove, accept the error with a comment (`// pure-program-ignore no-unsafe-type-guard: ...`) in the one place that makes such values.
