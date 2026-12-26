# What counts as pure

A function is **impure** if it, or anything it calls:

- calls a function that is listed as impure, such as `console.log`, `Math.random` or `fetch`,
- assigns to a variable outside the function,
- changes an object, array, `Map` or the like that it did not create itself,
- [throws an error](./errors.md), or returns a promise that is rejected,
- [reads something from outside that can change](#values-that-change).

The error shows the calls that lead to the side effect:

```
This function must be `@pure`, but it calls `discountedTotal` → `discountFactor` → `console.log` (src/pricing.ts:17)
```

It is **unknown** if it calls something that cannot be traced, or a library function of which nothing is known. You can [say what it does](../libraries/trust.md). This is an error too where purity is required. Otherwise it is **pure**. What the functions of JavaScript itself do is in [a catalog](https://github.com/johannes-lindgren/pure-program/blob/main/packages/builtins/README.md) of all of them: their effects, and what they change, keep, return and call.

## Changing objects

There is one rule for functions, blocks and the top level of modules: **code may change what was created during the same run, and nothing else.** A run is one call of the function, with everything it calls, or one import of the module.

```ts
const total = (items: Item[]) => {
  const names: string[] = [];
  for (const item of items) names.push(item.name); // Fine: `names` was created in this call
  items.sort(); // Error: `items` was not
};
```

If it cannot be shown where an object comes from, changing it is an error. For example, `groups[key].push(item)` is one for a plain object, because `groups["__proto__"]` is an object that everything shares. With `new Map()` or `Object.create(null)`, it is fine.

For each function, the checker also works out which of its arguments it changes, and whether it changes `this`. That is passed on through calls: with `const add = (list: Item[]) => { list.push(item); }`, `add([])` is fine, and `add(items)` is an error for whoever does not own `items`.

Methods of a regular expression with the flag `g` or `y`, such as `test`, change the position where it goes on. So a function may use them on a regular expression that it created, but not on one it shares.

## Values that change

What a function reads from outside is not in its type either. That is fine for something that stays the same. It is an error for a variable that some code assigns to later, for an object, list or class that some code changes, in any file of the project, and for values of the browser such as `window.innerWidth`. Pass the value as an argument instead.

Reactive values, such as refs in Vue, are errors for `@pure` too. Only rules made for it, such as [`pure-computed`](../reference/eslint-rules.md#rules-about-effects), allow reading them.

These are missed:

- an object that is only changed through another variable,
- a variable that is only changed in the template of a Vue component,
- `process.env`, which counts as something that does not change.

## Functions that return functions

In `const isTexts = arrayOf(isText)`, the function in `isTexts` is the one that was written in `arrayOf`, and it keeps `isText`. So calling `isTexts` is pure if both are. A callback only counts where it can be called: `memo(isText)` does not call `isText`, but calling its result can.
