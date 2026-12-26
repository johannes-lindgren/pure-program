# Errors and promises

A function signature does not show that the function can throw. An error that can leave a function therefore makes it impure, whether the function throws it or something that it calls does. An error that is caught inside does not count:

```ts
const parse = (text: string) => JSON.parse(text); // Impure: throws if `text` is not JSON

const parse = (text: string) => { // Pure: the return type covers both results
  try {
    return { value: JSON.parse(text) };
  } catch {
    return { error: "This is not JSON" };
  }
};
```

Errors thrown in `catch` or `finally` do leave the function.

In an `async` function, `try` catches only the rejections of promises that are awaited inside it. If `save` starts a promise and drops it, `try { save(); } catch {}` does not handle its rejection.

Callbacks are followed too. If `attempt` calls its argument only inside `try`, then `attempt(parse)` cannot throw. If it also calls the argument elsewhere, or stores it, it can.

## Promises

A function can throw immediately, or return a promise that rejects later. The checker tracks these separately inside a function, because `try` around a call catches only the first:

```ts
/** @effects network */
const loadName = async (id: string) => {
  const user = loadUser(id); // OK: nothing can throw before the `await`
  try {
    return (await user).name;
  } catch {
    return "Unknown";
  }
};
```

A promise must be handled before anything else is awaited, or its rejection may go unhandled. After `const a = load(); const b = load();`, use `await Promise.all([a, b])` instead of `await a; await b`.

In a tag, `throws` covers both cases. A function tagged `@effects network` neither throws nor rejects.

A promise from elsewhere, such as an argument or a property, is assumed to be able to reject. To require one that never does, tag the parameter:

```ts
const show = async (/** @pure */ user: Promise<User>) => { output.textContent = (await user).name; };

show(loadUser("1")); // Error: it can reject
show(loadUser("1").catch(() => nobody)); // OK
```

In [descriptions of library functions](../libraries/callbacks.md), a promise has its own `effects`, which can contain only `"throws"`:

```ts
// Does not throw, but the promise can reject
loadUser: { effects: ["network"], returns: { promise: { effects: ["throws"] } } },
// Requires a promise that never rejects
show: { effects: ["dom"], params: { 0: { promise: { effects: [] } } } },
```

Without `promise`, the presence or absence of `"throws"` in the list of the function covers both cases.

## Exhaustiveness checks

Throwing is allowed where TypeScript has proved that the code is unreachable, because a value there has the type `never`:

```ts
const assertNever = (value: never): never => { throw new Error(`Not expected: ${value}`); };

switch (shape.kind) {
  case "circle": return shape.radius;
  case "square": return shape.side;
  default: return assertNever(shape); // OK, until another kind is added
}
```

A cast to `never` does not count as proof.

## Built-in functions

Many built-in functions throw only for some arguments:

| Call | Counts as throwing |
| --- | --- |
| `JSON.parse(text)`, `new RegExp(text)`, `decodeURIComponent(text)` | Unless the argument is a valid literal |
| `encodeURIComponent(text)` | Unless the argument is a valid literal. It throws for a lone surrogate |
| `JSON.stringify(value)` | Only if the type allows a `bigint`, `any`, or a circular structure |
| `price.toFixed(digits)`, `text.repeat(count)` | Unless the number is a literal in range |
| `new Array(length)` | Unless the number is a literal in range, or the `length` of an array |
| `new Intl.NumberFormat(locale)`, `date.toLocaleString(locale)` | Unless the locale is omitted or a valid literal |
| `list.reduce(f)` | Yes, without an initial value, because the array can be empty |
| `date.toISOString()` | Yes, because the date can be invalid |
| `a / b`, `a % b` | Only for `bigint`, unless `b` is a non-zero literal |
| `fetch(url)` | Yes, in addition to `network` |

The following do not count as throwing: arguments of the wrong type, writing to a frozen object, reading a property of `null`, and running out of memory. TypeScript reports the first and the third.
