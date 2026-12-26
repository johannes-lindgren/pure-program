# Tags

A tag in a JSDoc comment states which effects a function may have. The `require-pure` rule checks it.

```ts
/** @pure */
const total = (items: Item[]) => items.reduce((sum, item) => sum + item.price, 0);
```

Tags need no import, do not change the compiled code, and also work in JavaScript.

| Tag | Meaning, including all calls |
| --- | --- |
| `@pure` | The function is [pure](./pure-functions.md). Equivalent to the next three tags together |
| `@noThrow` | It does not [throw](./errors.md), or return a promise that can reject |
| `@noMutation` | It does not mutate its arguments, or anything inside them |
| `@noEffect` | It has no other side effect: it does not mutate `this` or outer state, or read [mutable state](./pure-functions.md#mutable-state), the time, or a random number |
| `@effects log, throws` | It has [no effects other than those listed](#list-effects) |

Use the narrower tags for functions that cannot be fully pure:

```ts
/** @noThrow @noMutation */
const report = (items: Item[]) => console.log(items);
```

A tag is an assertion to be checked, never a declaration to be trusted. Code that cannot be followed is an error:

- For `@noMutation`, this includes mutating an object that may have come from an argument.
- For `@noEffect`, it includes calling a function that mutates something inside its arguments, such as `item.tags`, because that object may not belong to an argument of the tagged function.

`require-pure` also reports misspelt tags, tags outside a `/** */` comment, tags that are not attached to anything, and invalid effect lists.

## Tag a parameter

A tag before a parameter applies to the function that callers pass:

```ts
const computed = <T>(/** @pure */ getter: () => T) => { /* ... */ };

computed(() => total(items)); // OK
computed(() => Date.now()); // Error
```

If the parameter takes a [promise](./errors.md#promises), `@pure` and `@noThrow` require one that never rejects.

A tag has no effect on a function type or on a property of a type, so it must be repeated for each parameter.

TypeScript retains these comments in `.d.ts` files unless `removeComments` is set, so tags also work across packages.

Passing the tagged function where its type lacks the tag is an error, as in `[log].map(computed)` or `computed.call`, because its argument would not be checked. This is not detected if `computed` is inside an object that is assigned to another type.

## List effects

`@effects` lists the effects that a function may have. Any other effect is an error.

```ts
/** @effects network, throws */
const loadUser = async (id: string) => { /* ... */ };

/** @effects mutates(lines) */
const sortLines = (lines: Line[]) => { lines.sort(byPrice); };

class Cart {
  /** @effects mutates(this), escapes(line) */
  add(line: Line) { this.lines = [...this.lines, line]; }
}
```

| Entry | The function may |
| --- | --- |
| [An effect](./effects.md), such as `network` or `throws` | have this effect |
| `mutates(lines)` | mutate this argument, or anything inside it |
| `mutates(window.fetch)` | mutate this property of `window`. For `document.title`, write `mutates(window.document.title)` |
| `escapes(line)` | retain this argument after the call: in an outer variable, in `this`, or in another argument |

The argument of `mutates` and `escapes` is a parameter name, a position starting at 0, or `this`. `mutates` also accepts a property of `window`. Entries are separated by commas. A line that ends with a comma continues on the next line.

- The list is an upper bound. Callers get the effects found in the code, not those in the list.
- An empty list is an error: use `@pure`. An unknown effect name is also an error.
- `sideEffect` covers every mutation of outer state, including `mutates` and `escapes`. It does not cover effects with a name of their own.
- Retaining an argument in an outer variable also mutates that variable, which is a [mutation](./effects.md#mutations) that `sideEffect` permits. `escapes` is therefore mainly useful together with `mutates`, or in [descriptions of library functions](../libraries/callbacks.md).
- The contents of an argument count as part of it: `save(item.tags)` retains `item`.
- A callback that runs later, such as a timer, can use the arguments for as long as it exists. This alone does not count as `escapes`.

The list can also apply to a parameter:

```ts
const withRetry = <T>(/** @effects network, throws */ request: () => Promise<T>) => { /* ... */ };
```

`apps/shop-example` in the repository uses all of these.
