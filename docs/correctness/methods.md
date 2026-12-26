# Methods that accept too little

TypeScript checks that a function in a property accepts everything that its type says. For a method, it does not. `no-unsafe-method` does:

```ts
interface Handler { handle(animal: Animal): void }

const handler: Handler = {
  handle(dog: Dog) { dog.bark(); }, // Error: `handle` of `Handler` can get a value of the type `Animal`, but this only accepts `Dog`.
};
handler.handle(cat); // This would crash
```

The same goes for a class that `implements` or `extends` another type, for an interface that `extends` one, and for a value that gets the type later, as in `const handler: Handler = dogHandler` or `use(dogHandler)`. Values inside of other objects, lists, `Map`, `Set` and promises count too, and so do optional parameters: `set(name: string)` is an error where the type says `set(name?: string)`.

TypeScript leaves this out so that a `Dog[]` can be an `Animal[]`, although its `push` only accepts dogs. That is still fine here, because [`no-unsafe-mutation`](./wider-types.md) reports the code that puts a cat in it. For your own types, such as a `Cage<Dog>` that is used as a `Cage<Animal>`, it is an error if they have a method such as `set(value: T)`. If the code only reads, give it a type without that method.

It does not find everything:

- Methods with a parameter of the type `this`, or of a type parameter of the method itself.
- A type of a library that does not fit to another type of a library, since you cannot change those. `Box<Dog>` as `Box<Animal>` is still checked.
- Constructors, and what a function passes to a callback.
- What is more than four steps inside of a value. Of what its functions return, only the first 100 properties are compared.
