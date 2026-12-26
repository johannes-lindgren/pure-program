# Known exceptions

Some mistakes are not reported on purpose, because they are rare, or because a rule would also report much correct code.

**Fields that are used before they are set.** Fields get their values from top to bottom, and those of a parent class come first. TypeScript reports `total = this.names.length` here, but not when a method reads the field:

```ts
class Shop {
  total = this.count(); // This would crash: `names` is not set yet
  names = ["a"];
  count() { return this.names.length; }
}
```

The same happens if the constructor of a parent class calls a method that reads a field of the child class. Set the fields first, or do not call methods while the object is being created.

**Lists that are kept, and changed later.** [`no-unsafe-mutation`](./wider-types.md) looks at one call at a time. Here, the call that gets `dogs` changes nothing, and the call that changes something does not get `dogs`:

```ts
class Kennel {
  constructor(private animals: Animal[]) {}
  add(animal: Animal) { this.animals.push(animal); }
}

const kennel = new Kennel(dogs);
kennel.add(cat); // Now `dogs` has a cat
```

If the class should share the list, let it remember the type:

```ts
class Kennel<T extends Animal> {
  constructor(private animals: T[]) {}
  add(animal: T) { this.animals.push(animal); }
}

const kennel = new Kennel(dogs); // A `Kennel<Dog>`
kennel.add(cat); // Error: a cat is not a `Dog`
```

`new Kennel<Animal>(dogs)` still gets around that. If the class should have a list of its own, copy it: `this.animals = [...animals]`. If it only reads the list, take a `readonly Animal[]`.

**A key and a value that do not belong together.** With the `update` that [ties the value to the key](./property-values.md), TypeScript reports `update(form, "age", "old")`, but not a call where the key can be one of several names:

```ts
const onChange = (key: keyof Form, value: string | number) =>
  update(form, key, value); // `key` can be `age` while `value` is a text
```

If that can happen, pass the two as one pair, which TypeScript checks together:

```ts
type Change = { key: "name"; value: string } | { key: "age"; value: number };

const update = (form: Form, change: Change): Form =>
  ({ ...form, [change.key]: change.value });

update(form, { key, value }); // TypeScript reports this
```

**Rare ones.** Each of these can crash too:

```ts
// The order or the length of a tuple changes
const pair: [string, number] = ["a", 1];
pair.reverse();
pair[0].toUpperCase();

// A list with empty places
for (const name of new Array<string>(3)) name.toUpperCase();

// A `.d.ts` file is wrong: `globals.d.ts` has `declare const VERSION: string`, but nothing sets it
VERSION.toUpperCase();

// A hidden property is read: `stored` is `{ ann: 41, note: "guess" }`
const ages: { ann: number } = stored;
const all: Record<string, number> = ages;
Object.values(all).map((age) => age.toFixed());

// A getter returns something else the second time
class Queue {
  #items = ["a"];
  get next() { return this.#items.shift(); }
}
const queue = new Queue();
if (queue.next !== undefined) queue.next.toUpperCase();
```
