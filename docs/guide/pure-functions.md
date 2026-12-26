# Purity

A function is **impure** if it, or any function that it calls:

- calls a function with a known effect, such as `console.log`, `Math.random`, or `fetch`,
- assigns to a variable outside the function,
- mutates an object that it did not create,
- [throws an error](./errors.md), or returns a promise that can reject,
- [reads mutable state](#mutable-state) from outside the function.

The error message shows the path to the effect:

```
This function must be `@pure`, but it calls `discountedTotal` → `discountFactor` → `console.log` (src/pricing.ts:17)
```

A function is **unknown** if it calls code that cannot be followed, or a library function whose effects are not known. Where purity is required, this is also an error. You can [declare the effects](../libraries/trust.md) of such a function.

All other functions are **pure**. A [catalogue](https://github.com/johannes-lindgren/pure-program/blob/main/packages/builtins/README.md) describes every built-in function of JavaScript: its effects, and what it mutates, retains, returns, and calls.

## Mutation

Code may mutate only what was created during the same run. A run is one call of a function, including everything that it calls, or one import of a module.

```ts
const total = (items: Item[]) => {
  const names: string[] = [];
  for (const item of items) names.push(item.name); // OK: `names` was created in this call
  items.sort(); // Error: `items` was not
};
```

Mutating an object of unknown origin is an error. For example, `groups[key].push(item)` is an error if `groups` is a plain object, because `groups["__proto__"]` is shared by all objects. Use a `Map` or `Object.create(null)` instead.

The checker determines which arguments each function mutates, and whether it mutates `this`. Given `const add = (list: Item[]) => { list.push(item); }`, the call `add([])` is pure, and `add(items)` is an error unless the caller created `items`.

A regular expression with the flag `g` or `y` stores its position. Methods such as `test` therefore mutate it.

## Mutable state

Reading a value from outside the function is allowed if the value never changes. It is an error to read:

- a variable that is reassigned anywhere,
- an object, array, or class that any file in the project mutates,
- a browser value that can change, such as `window.innerWidth`,
- a [reactive value](../frameworks/vue.md#reactive-values), such as a Vue ref.

Pass such values as arguments instead.

The checker does not detect:

- an object that is mutated only through another variable,
- a variable that is mutated only in a Vue template,
- changes to `process.env`, which it treats as constant.

## Higher-order functions

A callback counts only where it can be called. `memo(isString)` does not call `isString`, but calling the function that it returns can.

A function that returns a function keeps track of the arguments that the returned function uses. After `const isStrings = arrayOf(isString)`, calling `isStrings` is pure if both the function returned by `arrayOf` and `isString` are pure.
