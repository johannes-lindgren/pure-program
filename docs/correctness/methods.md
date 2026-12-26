# Method parameters

If a type declares a function as a property, TypeScript verifies that an implementation accepts every declared argument. For methods, it does not. `no-unsafe-method` performs this check:

```ts
interface Handler { handle(animal: Animal): void }

const handler: Handler = {
  handle(dog: Dog) { dog.bark(); }, // Error: `handle` of `Handler` can get a value of the type `Animal`, but this only accepts `Dog`
};
handler.handle(cat); // Crashes
```

The rule covers classes that implement or extend a type, interfaces that extend one, and values that are assigned or passed as the type, as in `const handler: Handler = dogHandler`. It includes values nested in objects, arrays, `Map`, `Set`, and promises, and optional parameters: `set(name: string)` is an error where the type declares `set(name?: string)`.

TypeScript omits this check so that a `Dog[]` can be used as an `Animal[]`, although its `push` accepts only dogs. This remains allowed for built-in collections, because [`no-unsafe-mutation`](./wider-types.md) reports the code that adds a cat. For your own types, using a `Cage<Dog>` as a `Cage<Animal>` is an error if they have a method such as `set(value: T)`. If the code only reads, use a type without that method.

## Limitations

The rule does not check:

- parameters of the type `this`, or of a type parameter of the method itself
- two incompatible types of a library, since you cannot change them. `Box<Dog>` as `Box<Animal>` is checked
- constructors, and arguments that a function passes to a callback
- values nested more than four levels deep
- more than the first 100 properties of a function's return type
