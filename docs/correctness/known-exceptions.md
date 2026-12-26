# Known exceptions

These errors are not reported, because they are rare, or because a rule would also report much correct code.

## Uninitialized fields

Fields are initialized from top to bottom, starting with those of the parent class. TypeScript reports `total = this.names.length` below, but not a method that reads the field:

```ts
class Shop {
  total = this.count(); // Crashes: `names` is not initialized yet
  names = ["a"];
  count() { return this.names.length; }
}
```

The same happens if the constructor of a parent class calls a method that reads a field of the child class. Initialize fields first, or do not call methods during construction.

## Stored arrays

[`no-unsafe-mutation`](./wider-types.md) examines one call at a time. Here, the call that receives `dogs` mutates nothing, and the call that mutates the array does not receive `dogs`:

```ts
class Kennel {
  constructor(private animals: Animal[]) {}
  add(animal: Animal) { this.animals.push(animal); }
}

const kennel = new Kennel(dogs);
kennel.add(cat); // `dogs` now contains a cat
```

If the class should share the array, make it generic:

```ts
class Kennel<T extends Animal> {
  constructor(private animals: T[]) {}
  add(animal: T) { this.animals.push(animal); }
}

const kennel = new Kennel(dogs); // A `Kennel<Dog>`
kennel.add(cat); // Error: a cat is not a `Dog`
```

`new Kennel<Animal>(dogs)` still circumvents this. If the class needs its own array, copy it: `this.animals = [...animals]`. If it only reads the array, accept a `readonly Animal[]`.

## Unrelated key and value

With the generic `update` from [Computed properties](./property-values.md), TypeScript reports `update(form, "age", "old")`, but not a call where the key can be one of several names:

```ts
const onChange = (key: keyof Form, value: string | number) =>
  update(form, key, value); // `key` can be `age` while `value` is a string
```

Pass the key and the value as a pair, which TypeScript checks together:

```ts
type Change = { key: "name"; value: string } | { key: "age"; value: number };

const update = (form: Form, change: Change): Form =>
  ({ ...form, [change.key]: change.value });

update(form, { key, value }); // Reported by TypeScript
```

## Rare cases

Each of these can crash:

```ts
// The order or length of a tuple changes
const pair: [string, number] = ["a", 1];
pair.reverse();
pair[0].toUpperCase();

// An array with empty slots
for (const name of new Array<string>(3)) name.toUpperCase();

// An incorrect `.d.ts` file in the project: `declare const VERSION: string`, but nothing defines it
VERSION.toUpperCase();

// A hidden property is read: `stored` is `{ ann: 41, note: "guess" }`
const ages: { ann: number } = stored;
const all: Record<string, number> = ages;
Object.values(all).map((age) => age.toFixed());

// A getter returns a different value the second time
class Queue {
  #items = ["a"];
  get next() { return this.#items.shift(); }
}
const queue = new Queue();
if (queue.next !== undefined) queue.next.toUpperCase();
```
