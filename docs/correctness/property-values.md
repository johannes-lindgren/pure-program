# Values that do not fit their property

TypeScript does not check a value whose key is only known when the code runs. `no-unsafe-property-value` does:

```ts
type Form = { name: string; age: number };

const update = (form: Form, key: keyof Form, value: string): Form =>
  ({ ...form, [key]: value }); // Error: `key` can be `age`, which has the type `number`, but this value has the type `string`.

update(form, "age", "old").age.toFixed(); // This would crash
```

Tie the type of the value to the key instead:

```ts
const update = <K extends keyof Form>(form: Form, key: K, value: Form[K]): Form =>
  ({ ...form, [key]: value });

update(form, "age", "old"); // TypeScript reports this
```

There is no error if the value fits every property that the key can name, if it comes from the same place as the key (`[key]: other[key]`, or `[change.key]: change.value` where each part of the type of `change` has both), or if a later property always replaces it. A key of the type `string` can name every property, unless the type has an index signature such as `[name: string]: Style`: then it is taken to be another name.

The same rule checks `Object.assign`, where TypeScript does not compare the types at all:

```ts
Object.assign(form, { age: "old" }); // Error: This gives `age` a value of the type `string`, but it has the type `number`.
```

It does not find everything:

- A call that passes a key and a value that do not belong together, see [Known exceptions](./known-exceptions.md).
- An object such as `{ [key]: value }` that is first kept in a variable, and gets its type later.
- Keys with a template type, such as `` `on${string}` ``.
- `Object.assign` with a list of arguments (`...sources`), or with a value of a type such as `Record<string, string>` for an object with other properties.
