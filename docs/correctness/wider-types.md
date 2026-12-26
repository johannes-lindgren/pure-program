# Wider types

TypeScript accepts a `Dog[]` where an `Animal[]` is expected. This is safe if the function only reads the array, but not if it adds a cat. Two rules report the unsafe calls by analysing what the called function does.

## Mutation

`no-unsafe-mutation` reports a value that is passed as a wider type to code that mutates it:

```ts
const count = (animals: Animal[]) => animals.length;
const addCat = (animals: Animal[]) => { animals.push(cat) };

count(dogs); // OK
addCat(dogs); // Error: `animals.push(cat)` can put something in `dogs[…]` that its own type does not allow
addCat([...dogs]); // OK: a new array
```

The rule also covers objects, `Map`, `Set`, `delete`, changes to the length or order of a tuple, component props, and variables with a declared type, such as `const animals: Animal[] = dogs`.

If a function cannot be followed, such as one from a library without [effects](../libraries/index.md), passing an array, `Map`, or `Set` as a wider type is an error, unless the parameter is `readonly`. For a function passed as an argument, the tag `@pure`, or [`@effects`](../guide/tags.md#list-effects) without `mutates`, `escapes`, and `sideEffect`, also works. Passing an object with a wider property type is accepted, because most such functions only read it: reporting these calls produced over 900 additional errors in 19 popular packages.

## Spreads

`no-unsafe-spread` reports a call that hides a property which a spread then copies over another:

```ts
const configure = (options: { name?: string }) => ({ retries: 3, ...options });

const input = { name: "Ann", retries: "many" };
configure(input); // Error: `input` also has `retries`, which the type `{ name?: string }` does not show
configure({ name: input.name }); // OK
```

The rule covers `Object.assign` and JSX spreads. A hidden property that overwrites nothing is accepted.

## Limitations

The rules do not detect:

- an array that a function [stores](./known-exceptions.md#stored-arrays) or returns, and that is mutated afterwards
- a wider type that comes from a return type, an assignment to a property, or a type assertion
- properties that no type shows, such as those in parsed JSON
- spreads in functions that cannot be followed
- values that a template passes to a component, as in Vue
- values nested more than four levels deep
