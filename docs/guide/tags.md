# Tags

```ts
/** @pure */
const total = (items: Item[]) => items.reduce((sum, item) => sum + item.price, 0);

const computed = <T>(/** @pure */ getter: () => T) => { /* ... */ };

computed(() => total(items)); // This function is checked, and everything it calls.
```

`@pure` is a tag in an ordinary comment. There is nothing to import, and nothing is added to the compiled code. It also works in JavaScript.

The point is that the return type of a pure function tells everything: it has no side effects, it does not depend on something that changes, and it does not throw. See [What counts as pure](./pure-functions.md).

## The four tags and `@effects`

Use `@pure` for most functions. It stands for the three other tags together, so there is no need to write those next to it.

The others are for a function that cannot be fully pure, or not yet. They keep the part that does hold:

```ts
/** @noThrow @noMutation */
const report = (items: Item[]) => console.log(items); // Fine: this logs, so it cannot be `@pure`
```

| Tag | The function, with everything it calls |
| --- | --- |
| `@pure` | Is [pure](./pure-functions.md), which is the same as the three others together |
| `@noThrow` | Does not [throw an error](./errors.md), or return a promise that is rejected |
| `@noMutation` | Does not change its arguments, or anything inside them |
| `@effects log, throws` | Has [no other effects](#list-the-effects) than these |
| `@noEffect` | Has no other side effect: it does not change `this` or anything else outside, and does not read [something that can change](./pure-functions.md#values-that-change), the time or a random number |

A tag only asks for a check. It never makes the checker believe something, and what cannot be followed is an error. For `@noMutation`, that includes changing an object that may have come from an argument. For `@noEffect`, it includes calling a function that changes something inside its arguments, such as `item.tags`, because that may not be from an argument of the function with the tag.

In front of a parameter, a tag is about the function that is passed for it. Everyone who calls `computed` above has to pass a pure function, so `computed(() => Date.now())` is an error. A tag does nothing in front of a function type or a property of a type, so a type for pure functions cannot be shared: the tag has to be on each parameter.

A parameter can also take a [promise](./errors.md#promises). There, `@pure` and `@noThrow` say that it must never be rejected.

TypeScript keeps these comments in `.d.ts` files, so this also works between packages, unless `removeComments` is on. It is an error to give `computed` to something of which the type does not have the tag, such as `[log].map(computed)`, because the function that it gets would not be checked. The same goes for `computed.call`. It is not noticed if `computed` is inside an object that gets another type.

## List the effects

A function at the edge of a program does have effects. `@effects` says which, so that no others get in unnoticed:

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

The list has these, with a comma in between. It goes on after a line that ends with a comma:

| In the list | The function may |
| --- | --- |
| [A name](./effects.md), such as `network` or `throws` | have this effect |
| `mutates(lines)` | change this argument, and what is inside of it |
| `escapes(line)` | keep this argument after the call, in a variable outside, in `this` or in another argument. Then someone else can change it later, or notice that you do |

A place is the name of a parameter, its position, starting with 0, or `this`.

It is the most that a function may do: it may do less, and all else is an error. Like every tag, it is only a check. A function that calls `loadUser` has the effects that the checker finds in the code, and not those in the list. A list that is empty is an error, because `@pure` says that. So is a name that no function has.

- `sideEffect` stands for every change of something that the function did not create, so it covers `mutates` and `escapes` too. It does not cover effects with a name of their own.
- Keeping an argument in a variable outside also changes that variable, which is a `sideEffect`. So `escapes` is mostly of use next to `mutates`, or for functions [that you describe](../libraries/callbacks.md).
- What an argument holds counts as a part of it: `save(item.tags)` keeps `item`.
- A callback that runs later, such as that of a timer, can use the arguments for as long as it exists. That alone is not an `escapes`.

In front of a parameter, the list is about the function that is passed for it:

```ts
const withRetry = <T>(/** @effects network, throws */ request: () => Promise<T>) => { /* ... */ };
```

The app `apps/shop-example` uses all of these.

The rule `require-pure` checks the tags. It also reports a tag that is misspelled, that is not in a `/** */` comment, or that has nothing after it that it could be about, and mistakes in a list.
