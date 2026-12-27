# Promises and thrown errors

These rules report rejections and errors that are lost or hard to handle.

## `await-thenable`

The `await` has no effect, which often means that a call is missing.

```ts
// Incorrect
const load = async () => {
  await save;
};
```

```ts
// Correct
const load = async () => {
  await save();
};
```

See also [`await-thenable`](https://typescript-eslint.io/rules/await-thenable) in typescript-eslint.

## `no-floating-promises`

An unhandled rejection can terminate a Node.js process. Await the promise, return it, or handle the rejection.

```ts
// Incorrect
const submit = () => {
  save();
};
```

```ts
// Correct
const submit = async () => {
  await save();
};
```

See also [`no-floating-promises`](https://typescript-eslint.io/rules/no-floating-promises) in typescript-eslint.

## `no-misused-promises`

If an `async` function is passed where a function returning `void` is expected, nothing awaits its result or handles its rejection. The rule also reports promises used as conditions, which are always truthy.

```ts
// Incorrect
["Ada", "Grace"].forEach(async () => {
  await save();
});
```

```ts
// Correct
for (const _ of ["Ada", "Grace"]) {
  await save();
}
```

See also [`no-misused-promises`](https://typescript-eslint.io/rules/no-misused-promises) in typescript-eslint.

## `return-await`

Without `await`, a promise returned inside `try` rejects after the function has left the block, so `catch` does not run.

```ts
// Incorrect
const load = async () => {
  try {
    return fetchName();
  } catch {
    return "unknown";
  }
};
```

```ts
// Correct
const load = async () => {
  try {
    return await fetchName();
  } catch {
    return "unknown";
  }
};
```

See also [`return-await`](https://typescript-eslint.io/rules/return-await) in typescript-eslint.

## `only-throw-error`

Only an `Error` has a stack trace, and most handlers expect one. Rethrowing a caught value is accepted.

```ts
// Incorrect
const fail = () => {
  throw "Not found";
};
```

```ts
// Correct
const fail = () => {
  throw new Error("Not found");
};
```

See also [`only-throw-error`](https://typescript-eslint.io/rules/only-throw-error) in typescript-eslint.

## `prefer-promise-reject-errors`

The same applies to rejected promises.

```ts
// Incorrect
const fail = () => Promise.reject("Not found");
```

```ts
// Correct
const fail = () => Promise.reject(new Error("Not found"));
```

See also [`prefer-promise-reject-errors`](https://typescript-eslint.io/rules/prefer-promise-reject-errors) in typescript-eslint.

## `use-unknown-in-catch-callback-variable`

The parameter of a `.catch()` callback is `any` by default. Declare it as `unknown`.

```ts
// Incorrect
const result = fetchName().catch((error) => "unknown");
```

```ts
// Correct
const result = fetchName().catch((error: unknown) => (error instanceof Error ? error.message : "Unknown"));
```

See also [`use-unknown-in-catch-callback-variable`](https://typescript-eslint.io/rules/use-unknown-in-catch-callback-variable) in typescript-eslint.
