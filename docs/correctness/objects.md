# Arrays, objects, and methods

These rules report operations on arrays, objects, and methods that behave differently from what they suggest. See also [Wider types](./wider-types.md), [Invalidated checks](./undone-checks.md), [Method parameters](./methods.md), and [Computed properties](./property-values.md).

## `no-array-delete`

`delete` leaves an empty slot and does not change the length.

```ts
// Incorrect
const removeFirst = () => {
  const names = ["Ada", "Grace"];
  delete names[0];
  return names;
};
```

```ts
// Correct
const removeFirst = () => {
  const names = ["Ada", "Grace"];
  names.splice(0, 1);
  return names;
};
```

See also [`no-array-delete`](https://typescript-eslint.io/rules/no-array-delete) in typescript-eslint.

## `no-deprecated`

The author of the code has marked it with `@deprecated`, usually because it is unsafe or will be removed. The error includes the reason, if there is one. Imports are not reported, only uses.

```ts
// Incorrect
const query = escape("a b");
```

```ts
// Correct
const query = encodeURIComponent("a b");
```

See also [`no-deprecated`](https://typescript-eslint.io/rules/no-deprecated) in typescript-eslint.

## `no-for-in-array`

`for...in` gives the indices as strings, and includes inherited properties. Use `for...of`.

```ts
// Incorrect
const print = (names: string[]) => {
  for (const name in names) console.log(name);
};
```

```ts
// Correct
const print = (names: string[]) => {
  for (const name of names) console.log(name);
};
```

See also [`no-for-in-array`](https://typescript-eslint.io/rules/no-for-in-array) in typescript-eslint.

## `no-implied-eval`

`setTimeout`, `setInterval`, and `new Function` run a string as code, which is a security risk.

```ts
// Incorrect
setTimeout("location.reload()", 1000);
```

```ts
// Correct
setTimeout(() => { location.reload(); }, 1000);
```

See also [`no-implied-eval`](https://typescript-eslint.io/rules/no-implied-eval) in typescript-eslint.

## `no-misused-spread`

Spreading a `Map`, a function, or a class instance into an object omits its contents or methods.

```ts
// Incorrect
const copy = { ...new Map([["a", 1]]) };
```

```ts
// Correct
const copy = Object.fromEntries(new Map([["a", 1]]));
```

See also [`no-misused-spread`](https://typescript-eslint.io/rules/no-misused-spread) in typescript-eslint.

## `no-var`

A `var` can be read before it is assigned, and is visible outside its block. TypeScript does not report either.

```ts
// Incorrect
var count = 1;
```

```ts
// Correct
const count = 1;
```

## `require-array-sort-compare`

Without a comparison function, `sort` and `toSorted` compare values as strings, so `10` comes before `2`. Arrays of strings are accepted.

```ts
// Incorrect
const sorted = [1, 10, 2].toSorted();
```

```ts
// Correct
const sorted = [1, 10, 2].toSorted((a, b) => a - b);
```

See also [`require-array-sort-compare`](https://typescript-eslint.io/rules/require-array-sort-compare) in typescript-eslint.

## `unbound-method`

A method that is detached from its object loses `this`.

```ts
// Incorrect
class Counter {
  count = 0;
  increment() { this.count += 1; }
}
const { increment } = new Counter();
```

```ts
// Correct
class Counter {
  count = 0;
  increment() { this.count += 1; }
}
const counter = new Counter();
const increment = () => { counter.increment(); };
```

See also [`unbound-method`](https://typescript-eslint.io/rules/unbound-method) in typescript-eslint.
