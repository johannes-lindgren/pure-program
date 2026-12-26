# Wider types

TypeScript accepts a `Dog[]` where a function takes an `Animal[]`. That is right for a function that only reads the list, and wrong for one that puts a cat in it. Two rules find the calls where it goes wrong, by looking at what the function does, and at the functions that it calls.

`no-unsafe-mutation` reports a value that gets a wider type in code that changes it:

```ts
const count = (animals: Animal[]) => animals.length;
const addCat = (animals: Animal[]) => { animals.push(cat) };

count(dogs); // Fine
addCat(dogs); // Error: `animals.push(cat)` can put something in `dogs[…]` that its own type does not allow.
addCat([...dogs]); // Fine, since nothing else has this list
```

The same goes for objects, `Map` and `Set`, for `delete`, for tuples that get more items or other places for them, for props of components, and for a variable with a type, as in `const animals: Animal[] = dogs`.

Some functions cannot be followed, such as those of a library without an [effect file](../libraries/index.md), or one that was passed as an argument. If such a function takes a list, `Map` or `Set` with a wider type, that is an error too, unless the type is `readonly`, as in `readonly Animal[]`. For a function that is passed as an argument, the [tag](../guide/tags.md#the-four-tags-and-effects) `@noMutation` works as well. If it takes an object of which only a property has a wider type, that is accepted: most such functions only read it. On the code of 19 popular packages, reporting those too gave more than 900 further errors.

`no-unsafe-spread` reports a call that hides a property which a spread then copies over another one:

```ts
const configure = (options: { name?: string }) => ({ retries: 3, ...options });

const input = { name: "Ann", retries: "many" };
configure(input); // Error: `input` also has `retries`, which the type `{ name?: string }` does not show.
configure({ name: input.name }); // Fine
```

`Object.assign` and spreads in JSX count too. A hidden property that replaces nothing is fine.

Neither rule finds everything:

- A function that [keeps the list](./known-exceptions.md), or returns it, and code that changes it after that.
- A wider type that comes from elsewhere: the type of what a function returns, a property that is assigned, or a type assertion.
- Properties that no type shows, such as those of what a library returns, or of parsed JSON.
- Spreads in functions that cannot be followed.
- What a template passes to a component, as in Vue.
- Places that are more than four steps inside of a value.
