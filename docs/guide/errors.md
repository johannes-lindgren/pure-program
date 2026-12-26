# Errors and promises

A type does not tell that a function can throw. So an error that can leave the function makes it impure, also if another function throws it, or a promise is rejected with it. An error that is caught inside does not count:

```ts
const parse = (text: string) => JSON.parse(text); // Impure: throws if `text` is not JSON

const parse = (text: string) => { // Pure: the return type has all results
  try {
    return { value: JSON.parse(text) };
  } catch {
    return { error: "This is not JSON" };
  }
};
```

An error that is thrown in `catch` or `finally` does leave the function. In an `async` function, `try` only catches errors of promises that it waits for with `await`. That also goes for promises that a called function starts: if `save` starts one and drops it, `try { save(); } catch {}` does not make up for that.

A function that you pass is followed too. If `attempt` only calls it inside `try`, `attempt(parse)` cannot throw. If it also calls it elsewhere, or keeps it for later, it can.

## Promises

A function can throw right away, or return a promise that is rejected later. Those are two things, because `try` around a call only catches the first. Inside a function, both are followed:

```ts
/** @effects network */
const loadName = async (id: string) => {
  const user = loadUser(id); // Fine: nothing can go wrong before the `await`
  try {
    return (await user).name;
  } catch {
    return "Unknown";
  }
};
```

The first thing that happens with such a promise has to handle it, or nothing may wait for it when it is rejected. So after `const a = load(); const b = load();`, use `await Promise.all([a, b])` instead of `await a; await b`.

In a tag, `throws` stands for both. A function with `@effects network` does not throw, and its promise is never rejected.

A promise that comes from elsewhere, such as an argument or a property, can be rejected as far as anyone knows. A function that waits for it can throw, unless it catches that. To ask your callers for a promise that is never rejected, put a tag in front of the parameter:

```ts
const show = async (/** @pure */ user: Promise<User>) => { output.textContent = (await user).name; };

show(loadUser("1")); // Error: it can be rejected
show(loadUser("1").catch(() => nobody)); // Fine
```

For [functions of others](../libraries/callbacks.md), a promise has `effects` of its own. That list can only have `"throws"`:

```ts
// Does not throw, but the promise can be rejected
loadUser: { effects: ["network"], returns: { promise: { effects: ["throws"] } } },
// Needs a promise that is never rejected
show: { effects: ["dom"], params: { 0: { promise: { effects: [] } } } },
```

Without `promise`, `"throws"` in the list of the function stands for both, and a list without it for neither.

## Errors that cannot happen

Throwing is allowed where TypeScript has proven that the code never runs, because a value there has the type `never`:

```ts
const assertNever = (value: never): never => { throw new Error(`Not expected: ${value}`); };

switch (shape.kind) {
  case "circle": return shape.radius;
  case "square": return shape.side;
  default: return assertNever(shape); // Fine. An error as soon as there is another kind
}
```

A cast to `never` does not count as proof.

## Functions of JavaScript

Many functions of JavaScript itself only throw for some values. Whether such a call counts depends on what the arguments show:

| Call | Counts as throwing |
| --- | --- |
| `JSON.parse(text)`, `new RegExp(text)`, `decodeURIComponent(text)` | Yes, unless the text is in the code, and is valid |
| `encodeURIComponent(text)` | The same. It throws for half of an emoji |
| `JSON.stringify(value)` | Only if the type allows a `bigint`, `any`, or an object that can contain itself |
| `price.toFixed(digits)`, `text.repeat(count)` | Unless the number is in the code, and in range |
| `new Array(length)` | The same, but `list.length` is fine too |
| `new Intl.NumberFormat(locale)`, `date.toLocaleString(locale)` | Unless there is no locale, or it is in the code and valid |
| `list.reduce(f)` | Yes, without a first value: the list can be empty |
| `date.toISOString()` | Yes, for an invalid date |
| `a / b`, `a % b` | Only for a `bigint`, unless `b` is in the code and not zero |
| `fetch(url)` | Yes, besides its side effect |

These do not count: arguments of the wrong type, writing to a frozen object, reading a property of `null`, and running out of memory. TypeScript finds the first and the third.
